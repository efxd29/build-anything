//! State bersama backend: satu activity, satu surface, satu window GPUI
//! utama. Semua akses dari thread `android_main` kecuali dispatcher.
//!
//! Disiplin borrow: callback GPUI tidak pernah dipanggil sambil memegang
//! borrow `Shared`/`WindowInner` — callback diambil keluar (take), borrow
//! dilepas, callback dipanggil, lalu dipasang kembali. GPUI boleh memanggil
//! balik method platform/window dari dalam callback itu.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use android_activity::AndroidApp;
use gpui::{
    px, size, AnyWindowHandle, AppLifecyclePhase, BackgroundExecutor, Bounds, Capslock,
    ClipboardItem, DevicePixels, DispatchEventResult, ForegroundExecutor, Modifiers, Pixels,
    PlatformInput, PlatformInputHandler, PlatformTextSystem, Point, RequestFrameOptions, Size,
    WindowAppearance, WindowBackgroundAppearance, WindowControlArea, WindowInsets,
    WindowVisibility,
};
use gpui_wgpu::{CosmicTextSystem, GpuContext, WgpuRenderer, WgpuSurfaceConfig};
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, WindowHandle,
};

use crate::dispatcher::AndroidDispatcher;

/// Handle mentah ANativeWindow untuk `WgpuRenderer::new`/`replace_surface`
/// (syaratnya: Clone + Debug + Send + Sync + HasWindowHandle +
/// HasDisplayHandle). Pointer hanya valid selama `NativeWindow` di `Shared`
/// hidup dan surface belum di-unconfigure; urutan itu dijaga event loop.
#[derive(Clone, Debug)]
pub struct RawAndroidWindow {
    ptr: usize,
}

// SAFETY: pointer ANativeWindow dipakai wgpu dari thread render (thread
// android_main di backend ini); kepemilikan ref-count dipegang Shared.
unsafe impl Send for RawAndroidWindow {}
unsafe impl Sync for RawAndroidWindow {}

impl RawAndroidWindow {
    pub fn from_native_window(window: &NativeWindow) -> Self {
        Self {
            ptr: window.ptr().as_ptr() as usize,
        }
    }
}

impl HasWindowHandle for RawAndroidWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let ptr = std::ptr::NonNull::new(self.ptr as *mut std::ffi::c_void)
            .ok_or(HandleError::Unavailable)?;
        Ok(unsafe { WindowHandle::borrow_raw(AndroidNdkWindowHandle::new(ptr).into()) })
    }
}

impl HasDisplayHandle for RawAndroidWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe { DisplayHandle::borrow_raw(AndroidDisplayHandle::new().into()) })
    }
}

/// Callback + state per window GPUI. Window utama menerima input/frame dari
/// Android; window tambahan (dialog desktop) untuk sementara hanya dicatat
/// (satu surface fisik) — lihat catatan di `platform.rs::open_window`.
#[allow(clippy::type_complexity)]
pub struct WindowInner {
    pub is_primary: bool,
    pub handle: AnyWindowHandle,
    pub title: String,
    pub background_appearance: WindowBackgroundAppearance,
    pub input_handler: Option<PlatformInputHandler>,
    pub back_handler: Option<Box<dyn FnMut()>>,
    pub back_enabled: bool,
    pub input_callback: Option<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>,
    pub request_frame_callback: Option<Box<dyn FnMut(RequestFrameOptions)>>,
    pub resize_callback: Option<Box<dyn FnMut(Size<Pixels>, f32)>>,
    pub active_status_callback: Option<Box<dyn FnMut(bool)>>,
    pub visibility_callback: Option<Box<dyn FnMut(WindowVisibility)>>,
    pub hover_callback: Option<Box<dyn FnMut(bool)>>,
    pub moved_callback: Option<Box<dyn FnMut()>>,
    pub display_changed_callback: Option<Box<dyn FnMut()>>,
    pub should_close_callback: Option<Box<dyn FnMut() -> bool>>,
    pub close_callback: Option<Box<dyn FnOnce()>>,
    pub appearance_callback: Option<Box<dyn FnMut()>>,
    pub hit_test_callback: Option<Box<dyn FnMut() -> Option<WindowControlArea>>>,
    pub insets_callback: Option<Box<dyn FnMut(WindowInsets)>>,
    pub visual_viewport_callback: Option<Box<dyn FnMut()>>,
}

impl WindowInner {
    pub fn new(handle: AnyWindowHandle, is_primary: bool) -> Self {
        Self {
            is_primary,
            handle,
            title: String::new(),
            background_appearance: WindowBackgroundAppearance::Opaque,
            input_handler: None,
            back_handler: None,
            back_enabled: false,
            input_callback: None,
            request_frame_callback: None,
            resize_callback: None,
            active_status_callback: None,
            visibility_callback: None,
            hover_callback: None,
            moved_callback: None,
            display_changed_callback: None,
            should_close_callback: None,
            close_callback: None,
            appearance_callback: None,
            hit_test_callback: None,
            insets_callback: None,
            visual_viewport_callback: None,
        }
    }
}

pub type WindowInnerRef = Rc<RefCell<WindowInner>>;

/// Panggil callback sederhana milik window tanpa memegang borrow.
pub fn fire_window_callback(
    inner: &WindowInnerRef,
    take: impl FnOnce(&mut WindowInner) -> Option<Box<dyn FnMut()>>,
    restore: impl FnOnce(&mut WindowInner, Box<dyn FnMut()>),
) {
    let callback = take(&mut inner.borrow_mut());
    if let Some(mut callback) = callback {
        callback();
        restore(&mut inner.borrow_mut(), callback);
    }
}

pub struct Shared {
    pub app: AndroidApp,
    pub dispatcher: std::sync::Arc<AndroidDispatcher>,
    pub background_executor: BackgroundExecutor,
    pub foreground_executor: ForegroundExecutor,
    pub text_system: std::sync::Arc<dyn PlatformTextSystem>,

    pub gpu_context: GpuContext,
    pub renderer: Option<WgpuRenderer>,
    pub native_window: Option<NativeWindow>,
    pub surface_size: Size<DevicePixels>,
    pub scale_factor: f32,
    pub scale_override: Option<f32>,
    pub appearance: WindowAppearance,
    pub refresh_interval: Option<Duration>,

    pub primary_window: Option<Weak<RefCell<WindowInner>>>,
    pub active_window_handle: Option<AnyWindowHandle>,
    pub focused: bool,
    pub visibility: WindowVisibility,
    pub mouse_position: Point<Pixels>,
    pub modifiers: Modifiers,
    pub capslock: Capslock,

    pub last_frame_at: Option<Instant>,
    pub on_finish_launching: Option<Box<dyn FnOnce()>>,
    pub launched: bool,
    pub quit_requested: bool,
    pub destroy_requested: bool,

    // Callback tingkat platform.
    pub displays_changed_callback: Option<Box<dyn FnMut()>>,
    pub open_urls_callback: Option<Box<dyn FnMut(Vec<String>)>>,
    pub quit_callback: Option<Box<dyn FnMut() -> bool>>,
    pub reopen_callback: Option<Box<dyn FnMut()>>,
    pub system_sleep_callback: Option<Box<dyn FnMut()>>,
    pub system_wake_callback: Option<Box<dyn FnMut()>>,
    pub lifecycle_callback: Option<Box<dyn FnMut(AppLifecyclePhase)>>,
    pub memory_warning_callback: Option<Box<dyn FnMut()>>,
    pub keyboard_layout_callback: Option<Box<dyn FnMut()>>,
    pub thermal_callback: Option<Box<dyn FnMut()>>,

    /// Clipboard cadangan dalam-proses bila JNI clipboard gagal (mis. app
    /// belum foreground). Clipboard sistem tetap jalur utama.
    pub clipboard_fallback: Option<ClipboardItem>,

    /// Pemetaan pointer_id Android (dipakai ulang antar sentuhan) ke TouchId
    /// GPUI yang tidak boleh dipakai ulang.
    pub active_touches: HashMap<i32, u64>,
    pub next_touch_id: u64,
    /// Untuk click_count mouse/sentuh yang disintesis GPUI tidak perlu;
    /// ini khusus mouse fisik.
    pub last_mouse_click: Option<(Instant, Point<Pixels>, usize)>,
}

pub type SharedRef = Rc<RefCell<Shared>>;

/// Dispatcher tunggal proses ini (satu activity). Dipegang global agar
/// `request_frame` tidak perlu meminjam `Shared` sama sekali: jalur itu
/// dipanggil GPUI dari dalam update/render, saat borrow bisa sedang
/// dipegang (akar panic log HP Ben 20 Des 2026).
static DISPATCHER: std::sync::OnceLock<std::sync::Arc<AndroidDispatcher>> =
    std::sync::OnceLock::new();

impl Shared {
    pub fn new(app: AndroidApp, scale_override: Option<f32>) -> SharedRef {
        let dispatcher = AndroidDispatcher::new();
        dispatcher.set_waker(app.create_waker());
        let _ = DISPATCHER.set(dispatcher.clone());
        let background_executor = BackgroundExecutor::new(
            dispatcher.clone() as std::sync::Arc<dyn gpui::PlatformDispatcher>
        );
        let foreground_executor = ForegroundExecutor::new(
            dispatcher.clone() as std::sync::Arc<dyn gpui::PlatformDispatcher>
        );
        // CosmicTextSystem::new memuat font sistem (fontdb membaca
        // /system/fonts di Android); fallback "Roboto" adalah font sistem
        // Android. Font launcher sendiri ditambahkan GPUI lewat add_fonts.
        // Pemindaian font sistem ini salah satu tersangka layar hitam
        // ±5 detik di tes M1 pertama; milestone mengukurnya di log.
        crate::crash_log::milestone("memuat font sistem (CosmicTextSystem)");
        let text_system: std::sync::Arc<dyn PlatformTextSystem> =
            std::sync::Arc::new(CosmicTextSystem::new("Roboto"));
        crate::crash_log::milestone("font sistem selesai dimuat");
        Rc::new(RefCell::new(Self {
            app,
            dispatcher,
            background_executor,
            foreground_executor,
            text_system,
            gpu_context: Rc::new(RefCell::new(None)),
            renderer: None,
            native_window: None,
            surface_size: size(DevicePixels(0), DevicePixels(0)),
            scale_factor: 1.0,
            scale_override,
            appearance: WindowAppearance::Light,
            refresh_interval: None,
            primary_window: None,
            active_window_handle: None,
            focused: false,
            visibility: WindowVisibility::Hidden,
            mouse_position: Point::default(),
            modifiers: Modifiers::default(),
            capslock: Capslock::default(),
            last_frame_at: None,
            on_finish_launching: None,
            launched: false,
            quit_requested: false,
            destroy_requested: false,
            displays_changed_callback: None,
            open_urls_callback: None,
            quit_callback: None,
            reopen_callback: None,
            system_sleep_callback: None,
            system_wake_callback: None,
            lifecycle_callback: None,
            memory_warning_callback: None,
            keyboard_layout_callback: None,
            thermal_callback: None,
            clipboard_fallback: None,
            active_touches: HashMap::new(),
            next_touch_id: 1,
            last_mouse_click: None,
        }))
    }

    pub fn logical_size(&self) -> Size<Pixels> {
        let scale = self.scale_factor.max(0.1);
        size(
            px(self.surface_size.width.0 as f32 / scale),
            px(self.surface_size.height.0 as f32 / scale),
        )
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(Point::default(), self.logical_size())
    }

    pub fn primary_window_inner(&self) -> Option<WindowInnerRef> {
        self.primary_window.as_ref().and_then(|weak| weak.upgrade())
    }

    /// Baca density + night mode dari konfigurasi Android saat ini.
    /// Mengembalikan true bila scale/appearance berubah.
    pub fn refresh_config(&mut self) -> bool {
        let config = self.app.config();
        let mut changed = false;
        if let Some(override_scale) = self.scale_override {
            if (self.scale_factor - override_scale).abs() > f32::EPSILON {
                self.scale_factor = override_scale;
                changed = true;
            }
        } else if let Some(dpi) = config.density() {
            // 160 dpi = mdpi = scale 1.0 (definisi dp Android).
            let density_scale = (dpi as f32 / 160.0).clamp(0.5, 4.0);
            // UI launcher PC dirancang untuk jendela minimum 960x600
            // piksel logis. Di HP landscape 2400x1080 dengan density
            // ~440dpi, scale dp murni (2,75) memberi tinggi logis hanya
            // ~393 — jauh di bawah minimum PC, layout-nya sesak/terpotong
            // walau density-nya sendiri benar (terbukti di tes M1 pertama:
            // wordmark splash terpotong di portrait, bukan karena density
            // salah). Jadi scale dibatasi agar tinggi logis landscape
            // tidak di bawah 600, seperti jendela PC minimum; lebar logis
            // ikut membesar. Di layar yang memang cukup tinggi, scale dp
            // murni tetap dipakai.
            let height_px = self.surface_size.height.0 as f32;
            let width_px = self.surface_size.width.0 as f32;
            let scale = if height_px > 0.0 && width_px >= height_px {
                density_scale.min(height_px / 600.0).max(0.5)
            } else {
                density_scale
            };
            if (self.scale_factor - scale).abs() > 0.001 {
                self.scale_factor = scale;
                changed = true;
            }
            log::info!(
                "gpui-android: density {dpi}dpi, surface {}x{}, scale_factor {:.3}, logis {:.0}x{:.0}",
                self.surface_size.width.0,
                self.surface_size.height.0,
                self.scale_factor,
                f32::from(self.logical_size().width),
                f32::from(self.logical_size().height),
            );
        }
        let appearance = match config.ui_mode_night() {
            ndk::configuration::UiModeNight::Yes => WindowAppearance::Dark,
            _ => WindowAppearance::Light,
        };
        if self.appearance != appearance {
            self.appearance = appearance;
            changed = true;
        }
        changed
    }

    pub fn surface_config(&self) -> WgpuSurfaceConfig {
        WgpuSurfaceConfig {
            size: self.surface_size,
            transparent: false,
            // Mailbox: hindari blokir get_current_texture saat transisi
            // lifecycle (rekomendasi dokumentasi WgpuSurfaceConfig untuk
            // mobile). Pacing frame dijaga event loop.
            preferred_present_mode: Some(gpui_wgpu::wgpu::PresentMode::Mailbox),
        }
    }

    /// Buat renderer pertama kali, atau pasang surface baru ke renderer lama
    /// (resume/rotate) tanpa membuang atlas/pipeline.
    pub fn attach_surface(&mut self) -> anyhow::Result<()> {
        let native_window = self
            .native_window
            .clone()
            .ok_or_else(|| anyhow::anyhow!("attach_surface tanpa NativeWindow"))?;
        let raw = RawAndroidWindow::from_native_window(&native_window);
        let config = self.surface_config();
        match self.renderer.as_mut() {
            None => {
                let renderer = WgpuRenderer::new(self.gpu_context.clone(), &raw, config, None)?;
                self.renderer = Some(renderer);
            }
            Some(renderer) => {
                let instance = self
                    .gpu_context
                    .borrow()
                    .as_ref()
                    .map(|context| context.instance.clone())
                    .ok_or_else(|| anyhow::anyhow!("GpuContext kosong saat replace_surface"))?;
                renderer.replace_surface(&raw, config, &instance)?;
            }
        }
        Ok(())
    }

    /// Lepas surface wgpu sebelum ANativeWindow dihancurkan Android.
    /// Renderer (device/atlas/pipeline) tetap hidup untuk resume.
    pub fn detach_surface(&mut self) {
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.unconfigure_surface();
        }
    }
}

/// Minta frame berikutnya dan bangunkan event loop. TIDAK meminjam
/// `Shared`: aman dipanggil reentrant dari dalam update/render GPUI
/// (frame_waker/schedule_frame), titik yang dulu panic
/// "RefCell already borrowed" di state.rs:379 pada log HP Ben.
pub fn request_frame(_shared: &SharedRef) {
    if let Some(dispatcher) = DISPATCHER.get() {
        dispatcher.request_frame();
    }
}

/// Kirim input ke window utama; mengembalikan hasil dispatch GPUI.
pub fn dispatch_input(shared: &SharedRef, event: PlatformInput) -> Option<DispatchEventResult> {
    let inner = shared.borrow().primary_window_inner()?;
    let callback = inner.borrow_mut().input_callback.take();
    let mut callback = callback?;
    let result = callback(event);
    inner.borrow_mut().input_callback = Some(callback);
    Some(result)
}

pub fn fire_lifecycle(shared: &SharedRef, phase: AppLifecyclePhase) {
    let callback = shared.borrow_mut().lifecycle_callback.take();
    if let Some(mut callback) = callback {
        callback(phase);
        shared.borrow_mut().lifecycle_callback = Some(callback);
    }
}

pub fn fire_visibility(shared: &SharedRef, visibility: WindowVisibility) {
    let inner = {
        let mut state = shared.borrow_mut();
        if state.visibility == visibility {
            return;
        }
        state.visibility = visibility;
        state.primary_window_inner()
    };
    if let Some(inner) = inner {
        let callback = inner.borrow_mut().visibility_callback.take();
        if let Some(mut callback) = callback {
            callback(visibility);
            inner.borrow_mut().visibility_callback = Some(callback);
        }
    }
}

pub fn fire_active(shared: &SharedRef, active: bool) {
    let inner = {
        let mut state = shared.borrow_mut();
        state.focused = active;
        state.primary_window_inner()
    };
    if let Some(inner) = inner {
        let callback = inner.borrow_mut().active_status_callback.take();
        if let Some(mut callback) = callback {
            callback(active);
            inner.borrow_mut().active_status_callback = Some(callback);
        }
    }
}

/// Beri tahu GPUI ukuran logis/scale berubah (resize, rotate, density).
pub fn fire_resize(shared: &SharedRef) {
    let (inner, logical, scale) = {
        let state = shared.borrow();
        (
            state.primary_window_inner(),
            state.logical_size(),
            state.scale_factor,
        )
    };
    if let Some(inner) = inner {
        let callback = inner.borrow_mut().resize_callback.take();
        if let Some(mut callback) = callback {
            callback(logical, scale);
            inner.borrow_mut().resize_callback = Some(callback);
        }
        fire_window_callback(
            &inner,
            |window| window.visual_viewport_callback.take(),
            |window, callback| window.visual_viewport_callback = Some(callback),
        );
    }
    request_frame(shared);
}

pub fn fire_appearance_changed(shared: &SharedRef) {
    let inner = shared.borrow().primary_window_inner();
    if let Some(inner) = inner {
        fire_window_callback(
            &inner,
            |window| window.appearance_callback.take(),
            |window, callback| window.appearance_callback = Some(callback),
        );
    }
}
