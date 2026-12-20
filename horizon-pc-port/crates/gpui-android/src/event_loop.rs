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
    // Immersive fullscreen sebelum surface dibuat agar ukuran surface
    // langsung layar penuh termasuk area notch (permintaan Ben:
    // navigation bar masih kelihatan, notch belum full).
    if let Err(error) = jni_bridge::immersive_fullscreen(&app) {
        log::warn!("gpui-android: immersive fullscreen gagal: {error:#}");
    }
    let Some(native_window) = app.native_window() else {
        log::warn!("gpui-android: InitWindow tanpa NativeWindow");
        return;
    };
    {
        let mut state = shared.borrow_mut();
        state.native_window = Some(native_window);
        if let Some(hz) = jni_bridge::display_refresh_rate_hz(&app) {
            state.refresh_interval = gpui::refresh_interval_from_hz(hz as f64);
        }
    }
    // Ukuran surface dulu, baru density: scale factor dibatasi berdasarkan
    // tinggi surface (lihat refresh_config), jadi urutannya penting.
    sync_surface_size(shared);
    shared.borrow_mut().refresh_config();
    crate::crash_log::milestone("InitWindow: surface diketahui, membuat renderer wgpu");
    let attach_result = shared.borrow_mut().attach_surface();
    match attach_result {
        Ok(()) => {
            crate::crash_log::milestone("renderer wgpu siap");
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
        state.dispatcher.clear_frame_request();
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
        MainEvent::InputAvailable => {
            guard(shared, "input", || input::process_input(shared));
        }
        MainEvent::InitWindow { .. } => handle_init_window(shared),
        MainEvent::TerminateWindow { .. } => handle_terminate_window(shared),
        MainEvent::WindowResized { .. } | MainEvent::ContentRectChanged { .. } => {
            let size_changed = sync_surface_size(shared);
            // Scale factor bergantung tinggi surface; hitung ulang tiap
            // ukuran berubah (rotate ke landscape termasuk).
            let config_changed = shared.borrow_mut().refresh_config();
            if (size_changed || config_changed) && shared.borrow().launched {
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
            // Bar sistem bisa muncul lagi sesudah swipe/izin/dialog;
            // terapkan ulang immersive tiap fokus kembali.
            let app = shared.borrow().app.clone();
            if let Err(error) = jni_bridge::immersive_fullscreen(&app) {
                log::warn!("gpui-android: immersive fullscreen gagal: {error:#}");
            }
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
            let app = shared.borrow().app.clone();
            if let Err(error) = jni_bridge::immersive_fullscreen(&app) {
                log::warn!("gpui-android: immersive fullscreen gagal: {error:#}");
            }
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

/// Jalankan callback GPUI dengan catch_unwind: panic sudah dicatat panic
/// hook ke file log; di sini proses tidak langsung mati tanpa jejak.
/// Panic beruntun (>= 3) di callback yang SAMA dianggap fatal: aplikasi
/// quit rapi lewat jalur finish activity, bukan force close misterius
/// dan bukan menggantung diam di splash.
///
/// Hitungan per nama callback, bukan global: versi sebelumnya mereset
/// hitungan pada keberhasilan callback mana pun, jadi frame yang panic
/// tiap kali tidak pernah mencapai 3 karena drain foreground yang sukses
/// di antaranya selalu mereset — aplikasi menggantung di splash selamanya
/// (tes M1 kedua Ben, 20 Des 2026).
fn guard(shared: &SharedRef, name: &'static str, f: impl FnOnce()) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CONSECUTIVE_PANICS: Mutex<Option<HashMap<&'static str, usize>>> = Mutex::new(None);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(()) => {
            if let Ok(mut counts) = CONSECUTIVE_PANICS.lock() {
                counts.get_or_insert_with(HashMap::new).insert(name, 0);
            }
        }
        Err(_) => {
            let count = {
                let mut counts = CONSECUTIVE_PANICS
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let entry = counts.get_or_insert_with(HashMap::new).entry(name).or_insert(0);
                *entry += 1;
                *entry
            };
            crate::crash_log::write_line(&format!(
                "panic tertangkap di {name} (beruntun ke-{count}); detail di baris PANIC di atas"
            ));
            if count >= 3 {
                crate::crash_log::write_line(
                    "panic beruntun mencapai 3: aplikasi berhenti rapi, lihat log ini",
                );
                shared.borrow_mut().quit_requested = true;
            }
        }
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
        crate::crash_log::milestone("launching GPUI (membuka window + Launcher::new)");
        guard(shared, "launching", callback);
        crate::crash_log::milestone("launching selesai, meminta frame pertama");
        request_frame(shared);
    }
}

/// Jalankan satu frame GPUI bila diminta dan surface terlihat.
fn maybe_frame(shared: &SharedRef) {
    // Pemulihan device hilang sebelum frame (recover bisa tidur 350ms).
    let needs_recovery = {
        let state = shared.borrow();
        state.dispatcher.frame_requested()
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
        if !state.dispatcher.frame_requested()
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
        state.dispatcher.clear_frame_request();
        state.last_frame_at = Some(Instant::now());
        state.primary_window_inner()
    };
    let Some(inner) = inner else {
        return;
    };
    let callback = inner.borrow_mut().request_frame_callback.take();
    if let Some(mut callback) = callback {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static FRAME_COUNT: AtomicUsize = AtomicUsize::new(0);
        let frame_no = FRAME_COUNT.fetch_add(1, Ordering::SeqCst) + 1;
        let first = frame_no == 1;
        if first {
            crate::crash_log::milestone("frame pertama mulai digambar");
        } else if matches!(frame_no, 60 | 180 | 600) {
            // Penanda hidup: membedakan "render jalan tapi splash tidak
            // maju" dari "frame berhenti total" pada log tes berikutnya.
            crate::crash_log::milestone(&format!("frame ke-{frame_no} digambar"));
        }
        guard(shared, "frame", || {
            callback(RequestFrameOptions {
                require_presentation: true,
                force_render: false,
                signal_at: None,
                signal_source: gpui::FrameRequestSource::NativeCallback,
            });
        });
        if first {
            crate::crash_log::milestone("frame pertama selesai digambar");
        }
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
    if state.dispatcher.frame_requested()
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
        // Clone Arc dispatcher DULU, borrow dilepas sebelum runnable
        // jalan. Bentuk lama `shared.borrow().dispatcher.drain...`
        // menahan borrow sementara selama seluruh drain (temporary
        // extension), jadi runnable yang memanggil request_frame
        // panic "RefCell already borrowed" di tengah update entity
        // GPUI dan entity-nya rusak permanen — akar stuck splash
        // log HP Ben 20 Des 2026.
        let dispatcher = shared.borrow().dispatcher.clone();
        for _ in 0..64 {
            let mut drained = 0;
            guard(shared, "tugas foreground", || {
                drained = dispatcher.drain_main_queue();
            });
            if drained == 0 {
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
