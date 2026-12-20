//! `PlatformWindow` + `PlatformDisplay` untuk satu window fullscreen
//! NativeActivity. Method desktop yang tidak punya padanan Android
//! (tab, traffic light, drag eksternal, layer shell) memakai default trait.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Bounds, Capslock, DevicePixels, DispatchEventResult, DisplayId, GpuSpecs, Modifiers, Pixels,
    PlatformAtlas, PlatformDisplay, PlatformInput, PlatformInputHandler, PlatformWindow, Point,
    PromptButton, PromptLevel, RequestFrameOptions, Scene, Size, TextInputConfiguration,
    TextInputStateChange, WindowAppearance, WindowBackgroundAppearance, WindowBounds,
    WindowControlArea, WindowInsets, WindowVisibility,
};
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, WindowHandle,
};

use crate::state::{request_frame, SharedRef, WindowInner, WindowInnerRef};

/// Atlas cadangan sebelum renderer ada / untuk window sekunder. Mengembalikan
/// `None` untuk semua tile: GPUI menggambar tanpa sprite itu. Window utama
/// selalu punya atlas wgpu asli karena launching ditunda sampai surface siap.
struct FallbackAtlas;

impl PlatformAtlas for FallbackAtlas {
    fn get_or_insert_with<'a>(
        &self,
        _key: gpui::AtlasKey,
        _build: &mut dyn FnMut() -> anyhow::Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> anyhow::Result<Option<gpui::AtlasTile>> {
        Ok(None)
    }

    fn remove(&self, _key: &gpui::AtlasKey) {}
}

#[derive(Debug, Clone)]
pub struct AndroidDisplay {
    pub bounds: Bounds<Pixels>,
    pub refresh_interval: Option<Duration>,
}

impl PlatformDisplay for AndroidDisplay {
    fn id(&self) -> DisplayId {
        DisplayId::new(1)
    }

    fn uuid(&self) -> anyhow::Result<uuid::Uuid> {
        // Satu display fisik; UUID tetap agar identitas display stabil antar
        // resume. Bukan ID perangkat.
        Ok(uuid::Uuid::from_u128(
            0x4750_5549_414e_4452_4f49_4400_0000_0001,
        ))
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    fn refresh_interval(&self) -> Option<Duration> {
        self.refresh_interval
    }
}

pub struct AndroidWindow {
    pub shared: SharedRef,
    pub inner: WindowInnerRef,
}

impl AndroidWindow {
    pub fn new(shared: SharedRef, inner: WindowInnerRef) -> Self {
        Self { shared, inner }
    }

    fn is_primary(&self) -> bool {
        self.inner.borrow().is_primary
    }
}

impl HasWindowHandle for AndroidWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let state = self.shared.borrow();
        let native_window = state
            .native_window
            .as_ref()
            .ok_or(HandleError::Unavailable)?;
        let ptr = std::ptr::NonNull::new(native_window.ptr().as_ptr() as *mut std::ffi::c_void)
            .ok_or(HandleError::Unavailable)?;
        Ok(unsafe { WindowHandle::borrow_raw(AndroidNdkWindowHandle::new(ptr).into()) })
    }
}

impl HasDisplayHandle for AndroidWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe { DisplayHandle::borrow_raw(AndroidDisplayHandle::new().into()) })
    }
}

impl PlatformWindow for AndroidWindow {
    fn bounds(&self) -> Bounds<Pixels> {
        self.shared.borrow().bounds()
    }

    fn is_maximized(&self) -> bool {
        true
    }

    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Fullscreen(self.bounds())
    }

    fn content_size(&self) -> Size<Pixels> {
        self.shared.borrow().logical_size()
    }

    fn resize(&mut self, _size: Size<Pixels>) {
        // Ukuran ditentukan Android (fullscreen); permintaan resize desktop
        // tidak punya padanan. Rotasi/split-screen datang sebagai event.
    }

    fn scale_factor(&self) -> f32 {
        self.shared.borrow().scale_factor
    }

    fn appearance(&self) -> WindowAppearance {
        self.shared.borrow().appearance
    }

    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        let state = self.shared.borrow();
        Some(Rc::new(AndroidDisplay {
            bounds: state.bounds(),
            refresh_interval: state.refresh_interval,
        }))
    }

    fn mouse_position(&self) -> Point<Pixels> {
        self.shared.borrow().mouse_position
    }

    fn modifiers(&self) -> Modifiers {
        self.shared.borrow().modifiers
    }

    fn capslock(&self) -> Capslock {
        self.shared.borrow().capslock
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        self.inner.borrow_mut().input_handler = Some(input_handler);
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.inner.borrow_mut().input_handler.take()
    }

    fn set_text_input_configuration(&mut self, configuration: TextInputConfiguration) {
        // Padanan Android: EditorInfo inputType/action. NativeActivity tidak
        // mengekspos InputConnection penuh; set_ime_editor_info di
        // android-activity hanya efektif untuk GameActivity. Dicatat sebagai
        // pekerjaan IME lanjutan; keyboard lunak tetap bisa ditampilkan.
        let _ = configuration;
    }

    fn prompt(
        &self,
        _level: PromptLevel,
        msg: &str,
        detail: Option<&str>,
        _answers: &[PromptButton],
    ) -> Option<futures::channel::oneshot::Receiver<usize>> {
        // Belum ada AlertDialog JNI; kembalikan None (GPUI memperlakukan
        // prompt sebagai tidak tersedia) daripada mengarang jawaban.
        log::warn!(
            "gpui-android: prompt belum diimplementasikan: {msg} {}",
            detail.unwrap_or_default()
        );
        None
    }

    fn activate(&self) {
        let mut state = self.shared.borrow_mut();
        state.active_window_handle = Some(self.inner.borrow().handle);
    }

    fn is_active(&self) -> bool {
        let state = self.shared.borrow();
        state.focused && state.active_window_handle == Some(self.inner.borrow().handle)
    }

    fn visibility(&self) -> WindowVisibility {
        self.shared.borrow().visibility
    }

    fn is_hovered(&self) -> bool {
        // Sentuh tidak punya hover; mouse fisik melacak lewat MouseMove.
        self.shared.borrow().focused
    }

    fn background_appearance(&self) -> WindowBackgroundAppearance {
        self.inner.borrow().background_appearance
    }

    fn set_title(&mut self, title: &str) {
        self.inner.borrow_mut().title = title.to_owned();
    }

    fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance) {
        self.inner.borrow_mut().background_appearance = background_appearance;
    }

    fn minimize(&self) {
        // Tidak ada minimize di Android; pengguna yang menekan Home.
    }

    fn zoom(&self) {}

    fn toggle_fullscreen(&self) {
        // Selalu fullscreen.
    }

    fn is_fullscreen(&self) -> bool {
        true
    }

    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        // Tangkap Arc dispatcher langsung, bukan Shared: waker ini
        // dipanggil GPUI dari dalam update/render entity, jalur yang
        // dulu panic RefCell (log HP Ben 20 Des 2026).
        let dispatcher = self.shared.borrow().dispatcher.clone();
        Some(Rc::new(move || dispatcher.request_frame()))
    }

    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        self.inner.borrow_mut().request_frame_callback = Some(callback);
    }

    fn schedule_frame(&self) {
        if self.is_primary() {
            request_frame(&self.shared);
        }
    }

    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.inner.borrow_mut().input_callback = Some(callback);
    }

    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.inner.borrow_mut().active_status_callback = Some(callback);
    }

    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>) {
        self.inner.borrow_mut().visibility_callback = Some(callback);
    }

    fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.inner.borrow_mut().hover_callback = Some(callback);
    }

    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.inner.borrow_mut().resize_callback = Some(callback);
    }

    fn on_moved(&self, callback: Box<dyn FnMut()>) {
        self.inner.borrow_mut().moved_callback = Some(callback);
    }

    fn on_display_changed(&self, callback: Box<dyn FnMut()>) {
        self.inner.borrow_mut().display_changed_callback = Some(callback);
    }

    fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>) {
        self.inner.borrow_mut().should_close_callback = Some(callback);
    }

    fn on_hit_test_window_control(&self, callback: Box<dyn FnMut() -> Option<WindowControlArea>>) {
        self.inner.borrow_mut().hit_test_callback = Some(callback);
    }

    fn on_close(&self, callback: Box<dyn FnOnce()>) {
        self.inner.borrow_mut().close_callback = Some(callback);
    }

    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>) {
        self.inner.borrow_mut().appearance_callback = Some(callback);
    }

    fn draw(&self, scene: &Scene) {
        if !self.is_primary() {
            return;
        }
        let mut state = self.shared.borrow_mut();
        let needs_another_frame = match state.renderer.as_mut() {
            Some(renderer) if renderer.device_lost() => {
                // Pemulihan device ditangani event loop sebelum frame
                // berikutnya (recover tidur 350ms); jangan gambar sekarang.
                true
            }
            Some(renderer) => {
                let presented = renderer.draw(scene);
                !presented || renderer.needs_redraw()
            }
            None => false,
        };
        if needs_another_frame {
            state.dispatcher.request_frame();
        }
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        let state = self.shared.borrow();
        match state.renderer.as_ref() {
            Some(renderer) => renderer.sprite_atlas().clone() as Arc<dyn PlatformAtlas>,
            None => Arc::new(FallbackAtlas),
        }
    }

    fn is_subpixel_rendering_supported(&self) -> bool {
        false
    }

    fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.shared
            .borrow()
            .renderer
            .as_ref()
            .and_then(|renderer| renderer.gpu_specs())
    }

    fn update_ime_position(&self, _bounds: Bounds<Pixels>) {
        // Kandidat IME Android mengikuti InputConnection; belum ada jalur
        // NativeActivity untuk ini. Dicatat sebagai pekerjaan IME lanjutan.
    }

    fn insets(&self) -> WindowInsets {
        // android-activity NativeActivity: window_insets() selalu None.
        // Insets nyata (status/nav/IME) butuh jembatan Java/Kotlin shell
        // atau GameActivity — pekerjaan lanjutan yang tercatat, bukan
        // angka karangan.
        WindowInsets::default()
    }

    fn on_visual_viewport_changed(&self, callback: Box<dyn FnMut()>) {
        self.inner.borrow_mut().visual_viewport_callback = Some(callback);
    }

    fn on_insets_changed(&self, callback: Box<dyn FnMut(WindowInsets)>) {
        self.inner.borrow_mut().insets_callback = Some(callback);
    }

    fn set_back_handler(&self, callback: Box<dyn FnMut()>) {
        self.inner.borrow_mut().back_handler = Some(callback);
    }

    fn set_back_enabled(&self, enabled: bool) {
        self.inner.borrow_mut().back_enabled = enabled;
    }

    fn show_soft_keyboard(&self) {
        self.shared.borrow().app.show_soft_input(true);
    }

    fn hide_soft_keyboard(&self) {
        self.shared.borrow().app.hide_soft_input(false);
    }

    fn text_input_state_changed(&self, change: TextInputStateChange) {
        match change {
            TextInputStateChange::FocusGained => self.show_soft_keyboard(),
            TextInputStateChange::FocusLost => self.hide_soft_keyboard(),
            TextInputStateChange::SelectionChanged | TextInputStateChange::ContentChanged => {}
        }
    }
}

// WindowInner dipakai state.rs untuk callback; pastikan tipe terpakai.
#[allow(dead_code)]
fn _assert_window_inner(_: &WindowInner) {}
