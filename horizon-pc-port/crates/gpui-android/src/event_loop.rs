//! Event loop `android_main`: poll event Android, pompa tugas foreground
//! GPUI, jalankan launching saat surface pertama siap, dan pacu frame.
//!
//! Urutan lifecycle yang dijaga:
//! - `InitWindow`: simpan NativeWindow -> buat/pasang surface wgpu ->
//!   launching GPUI (sekali) -> resize + frame.
//! - `TerminateWindow`: unconfigure surface wgpu SEBELUM NativeWindow
//!   dilepas; renderer/atlas tetap hidup untuk resume.
//! - `WindowResized`/`ConfigChanged`: ukuran drawable + scale/appearance
//!   diperbarui, GPUI diberi tahu lewat callback resize/appearance.

use std::time::{Duration, Instant};

use android_activity::{MainEvent, PollEvent};
use gpui::{AppLifecyclePhase, DevicePixels, RequestFrameOptions, WindowVisibility};

use crate::input;
use crate::jni_bridge;
use crate::state::{
    fire_active, fire_appearance_changed, fire_lifecycle, fire_resize, fire_visibility,
    request_frame, RawAndroidWindow, SharedRef,
};

/// Sinkronkan ukuran surface dari NativeWindow saat ini. Mengembalikan true
/// bila ukuran device berubah.
fn sync_surface_size(shared: &SharedRef) -> bool {
    let mut state = shared.borrow_mut();
    let Some(native_window) = state.native_window.clone() else {
        return false;
    };
    let width = native_window.width().max(1);
    let height = native_window.height().max(1);
    let size = gpui::size(DevicePixels(width), DevicePixels(height));
    if state.surface_size == size {
        return false;
    }
    state.surface_size = size;
    if let Some(renderer) = state.renderer.as_mut() {
        renderer.update_drawable_size(size);
    }
    true
}

fn handle_init_window(shared: &SharedRef) {
    let app = shared.borrow().app.clone();
    let Some(native_window) = app.native_window() else {
        log::warn!("gpui-android: InitWindow tanpa NativeWindow");
        return;
    };
    {
        let mut state = shared.borrow_mut();
        state.native_window = Some(native_window);
        state.refresh_config();
        if let Some(hz) = jni_bridge::display_refresh_rate_hz(&app) {
            state.refresh_interval = gpui::refresh_interval_from_hz(hz as f64);
        }
    }
    sync_surface_size(shared);
    let attach_result = shared.borrow_mut().attach_surface();
    match attach_result {
        Ok(()) => {
            fire_visibility(shared, WindowVisibility::Visible);
            if shared.borrow().launched {
                fire_resize(shared);
            }
            request_frame(shared);
        }
        Err(error) => {
            // Jangan launching tanpa renderer: atlas fallback akan
            // mengotori cache tile GPUI. Coba lagi pada RedrawNeeded /
            // InitWindow berikutnya.
            log::error!("gpui-android: gagal membuat surface wgpu: {error:#}");
        }
    }
}

fn handle_terminate_window(shared: &SharedRef) {
    {
        let mut state = shared.borrow_mut();
        state.detach_surface();
        state.native_window = None;
        state.active_touches.clear();
        state.frame_requested = false;
    }
    fire_visibility(shared, WindowVisibility::Hidden);
}

fn handle_config_changed(shared: &SharedRef) {
    let changed = shared.borrow_mut().refresh_config();
    let size_changed = sync_surface_size(shared);
    if changed {
        fire_appearance_changed(shared);
        let callback = shared.borrow_mut().displays_changed_callback.take();
        if let Some(mut callback) = callback {
            callback();
            shared.borrow_mut().displays_changed_callback = Some(callback);
        }
    }
    if changed || size_changed {
        fire_resize(shared);
    }
}

fn handle_main_event(shared: &SharedRef, event: MainEvent) {
    match event {
        MainEvent::InputAvailable => input::process_input(shared),
        MainEvent::InitWindow { .. } => handle_init_window(shared),
        MainEvent::TerminateWindow { .. } => handle_terminate_window(shared),
        MainEvent::WindowResized { .. } | MainEvent::ContentRectChanged { .. } => {
            if sync_surface_size(shared) && shared.borrow().launched {
                fire_resize(shared);
            }
            request_frame(shared);
        }
        MainEvent::RedrawNeeded { .. } => {
            // Kesempatan retry bila pembuatan surface sebelumnya gagal.
            let needs_attach = {
                let state = shared.borrow();
                state.native_window.is_some() && state.renderer.is_none()
            };
            if needs_attach {
                handle_init_window(shared);
            } else {
                request_frame(shared);
            }
        }
        MainEvent::GainedFocus => {
            fire_active(shared, true);
            fire_lifecycle(shared, AppLifecyclePhase::Active);
        }
        MainEvent::LostFocus => {
            fire_active(shared, false);
            fire_lifecycle(shared, AppLifecyclePhase::Inactive);
        }
        MainEvent::ConfigChanged { .. } => handle_config_changed(shared),
        MainEvent::LowMemory => {
            let callback = shared.borrow_mut().memory_warning_callback.take();
            if let Some(mut callback) = callback {
                callback();
                shared.borrow_mut().memory_warning_callback = Some(callback);
            }
        }
        MainEvent::Start => {
            fire_lifecycle(shared, AppLifecyclePhase::Foreground);
            let callback = shared.borrow_mut().system_wake_callback.take();
            if let Some(mut callback) = callback {
                callback();
                shared.borrow_mut().system_wake_callback = Some(callback);
            }
        }
        MainEvent::Resume { .. } => {
            fire_lifecycle(shared, AppLifecyclePhase::Active);
            request_frame(shared);
        }
        MainEvent::Pause => {
            fire_lifecycle(shared, AppLifecyclePhase::Inactive);
        }
        MainEvent::Stop => {
            fire_lifecycle(shared, AppLifecyclePhase::Background);
            let callback = shared.borrow_mut().system_sleep_callback.take();
            if let Some(mut callback) = callback {
                callback();
                shared.borrow_mut().system_sleep_callback = Some(callback);
            }
        }
        MainEvent::Destroy => {
            fire_lifecycle(shared, AppLifecyclePhase::Disconnected);
            shared.borrow_mut().destroy_requested = true;
        }
        MainEvent::InsetsChanged { .. } => {
            // NativeActivity tidak memberi insets; callback tetap dipanggil
            // dengan nilai default agar GPUI membaca ulang insets().
            let inner = shared.borrow().primary_window_inner();
            if let Some(inner) = inner {
                let callback = inner.borrow_mut().insets_callback.take();
                if let Some(mut callback) = callback {
                    callback(gpui::WindowInsets::default());
                    inner.borrow_mut().insets_callback = Some(callback);
                }
            }
        }
        MainEvent::SaveState { .. } => {}
        _ => {}
    }
}

/// Launching GPUI sekali, setelah surface + renderer siap.
fn maybe_launch(shared: &SharedRef) {
    let callback = {
        let mut state = shared.borrow_mut();
        if state.launched
            || state.renderer.is_none()
            || state.native_window.is_none()
            || state.on_finish_launching.is_none()
        {
            return;
        }
        state.launched = true;
        state.on_finish_launching.take()
    };
    if let Some(callback) = callback {
        callback();
        request_frame(shared);
    }
}

/// Jalankan satu frame GPUI bila diminta dan surface terlihat.
fn maybe_frame(shared: &SharedRef) {
    // Pemulihan device hilang sebelum frame (recover bisa tidur 350ms).
    let needs_recovery = {
        let state = shared.borrow();
        state.frame_requested
            && state.native_window.is_some()
            && state
                .renderer
                .as_ref()
                .is_some_and(|renderer| renderer.device_lost())
    };
    if needs_recovery {
        let mut state = shared.borrow_mut();
        let native_window = state.native_window.clone();
        if let (Some(renderer), Some(native_window)) = (state.renderer.as_mut(), native_window) {
            let raw = RawAndroidWindow::from_native_window(&native_window);
            if let Err(error) = renderer.recover(&raw) {
                log::error!("gpui-android: pemulihan GPU gagal: {error:#}");
            }
        }
    }

    let inner = {
        let mut state = shared.borrow_mut();
        if !state.frame_requested
            || state.native_window.is_none()
            || state.visibility != WindowVisibility::Visible
            || !state.launched
        {
            return;
        }
        // Pacing: present Mailbox tidak memblokir, jadi batasi ke refresh
        // interval display (default 60 Hz).
        let interval = state
            .refresh_interval
            .unwrap_or(Duration::from_micros(16_667));
        if let Some(last) = state.last_frame_at {
            if last.elapsed() < interval {
                return;
            }
        }
        state.frame_requested = false;
        state.last_frame_at = Some(Instant::now());
        state.primary_window_inner()
    };
    let Some(inner) = inner else {
        return;
    };
    let callback = inner.borrow_mut().request_frame_callback.take();
    if let Some(mut callback) = callback {
        callback(RequestFrameOptions {
            require_presentation: true,
            force_render: false,
            signal_at: None,
            signal_source: gpui::FrameRequestSource::NativeCallback,
        });
        inner.borrow_mut().request_frame_callback = Some(callback);
    }
}

/// Timeout poll berikutnya: blokir tanpa batas saat idle (dibangunkan
/// waker), 0 saat ada tugas foreground, atau sisa interval frame.
fn poll_timeout(shared: &SharedRef) -> Option<Duration> {
    let state = shared.borrow();
    if state.dispatcher.has_main_work() {
        return Some(Duration::ZERO);
    }
    if state.frame_requested
        && state.native_window.is_some()
        && state.visibility == WindowVisibility::Visible
        && state.launched
    {
        let interval = state
            .refresh_interval
            .unwrap_or(Duration::from_micros(16_667));
        return Some(match state.last_frame_at {
            Some(last) => interval.saturating_sub(last.elapsed()),
            None => Duration::ZERO,
        });
    }
    None
}

/// Loop utama. Blokir sampai quit/destroy; dipanggil dari `Platform::run`
/// di thread `android_main`.
pub fn run_event_loop(shared: &SharedRef) {
    let app = shared.borrow().app.clone();
    // Sumbu scroll mouse perlu diaktifkan eksplisit (default hanya X/Y).
    app.enable_motion_axis(android_activity::input::Axis::Vscroll);
    app.enable_motion_axis(android_activity::input::Axis::Hscroll);
    loop {
        {
            let state = shared.borrow();
            if state.destroy_requested {
                break;
            }
            if state.quit_requested {
                break;
            }
        }
        let timeout = poll_timeout(shared);
        let shared_for_poll = shared.clone();
        app.poll_events(timeout, |event| match event {
            PollEvent::Main(main_event) => handle_main_event(&shared_for_poll, main_event),
            PollEvent::Wake | PollEvent::Timeout => {}
            _ => {}
        });

        // Pompa tugas foreground sampai habis (dengan batas agar input
        // Android tidak kelaparan bila tugas terus dispatch tugas baru).
        for _ in 0..64 {
            if shared.borrow().dispatcher.drain_main_queue() == 0 {
                break;
            }
        }
        maybe_launch(shared);
        maybe_frame(shared);
    }

    // Keluar karena quit aplikasi (bukan destroy sistem): akhiri activity.
    let (quit, destroy) = {
        let state = shared.borrow();
        (state.quit_requested, state.destroy_requested)
    };
    if quit && !destroy {
        if let Err(error) = jni_bridge::finish_activity(&app) {
            log::warn!("gpui-android: finish activity gagal: {error:#}");
        }
    }
    // Lepas surface sebelum android_main kembali.
    shared.borrow_mut().detach_surface();
}
