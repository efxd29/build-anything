//! Implementasi `gpui::Platform` untuk Android.
//!
//! Layanan desktop dipetakan ke padanan Android yang hasil akhirnya sama:
//! clipboard -> ClipboardManager (JNI), open_url -> Intent ACTION_VIEW,
//! app_path -> package code path, appearance -> uiMode night, display ->
//! surface fullscreen. Yang belum punya padanan nyata di M1 dicatat
//! eksplisit sebagai stub (prompt_for_paths/SAF, credentials/Keystore,
//! prompt dialog) dan mengembalikan error/None jujur, bukan jawaban palsu.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{
    Action, ActivityGuard, AnyWindowHandle, AppLifecyclePhase, BackgroundExecutor, ClipboardEntry,
    ClipboardItem, CursorStyle, DummyKeyboardMapper, ForegroundExecutor, Keymap, Menu, MenuItem,
    OperatingSystem, PathPromptOptions, Platform, PlatformDisplay, PlatformInfo,
    PlatformKeyboardLayout, PlatformKeyboardMapper, PlatformTarget, PlatformTextSystem, Task,
    ThermalState, WindowAppearance, WindowParams,
};

use crate::jni_bridge;
use crate::state::{SharedRef, WindowInner};
use crate::window::{AndroidDisplay, AndroidWindow};

pub struct AndroidPlatform {
    pub shared: SharedRef,
}

struct AndroidKeyboardLayout;

impl PlatformKeyboardLayout for AndroidKeyboardLayout {
    fn id(&self) -> &str {
        "android.keyboard"
    }

    fn name(&self) -> &str {
        "Android"
    }
}

impl Platform for AndroidPlatform {
    fn platform_info(&self) -> PlatformInfo {
        PlatformInfo {
            os: OperatingSystem::Android,
            target: PlatformTarget::Native,
        }
    }

    fn background_executor(&self) -> BackgroundExecutor {
        self.shared.borrow().background_executor.clone()
    }

    fn foreground_executor(&self) -> ForegroundExecutor {
        self.shared.borrow().foreground_executor.clone()
    }

    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.shared.borrow().text_system.clone()
    }

    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) {
        // Launching ditunda sampai surface pertama siap (InitWindow) agar
        // window pertama GPUI langsung punya renderer/atlas wgpu asli.
        // Method ini memblokir menjalankan event loop Android, sama seperti
        // Platform::run desktop memblokir di run loop OS.
        {
            let mut state = self.shared.borrow_mut();
            state.on_finish_launching = Some(on_finish_launching);
        }
        crate::event_loop::run_event_loop(&self.shared);
    }

    fn quit(&self) {
        let (callback, dispatcher) = {
            let mut state = self.shared.borrow_mut();
            state.quit_requested = true;
            (state.quit_callback.take(), state.dispatcher.clone())
        };
        if let Some(mut callback) = callback {
            let _ = callback();
            self.shared.borrow_mut().quit_callback = Some(callback);
        }
        dispatcher.wake();
    }

    fn restart(&self, _binary_path: Option<PathBuf>, _arguments: Vec<OsString>) {
        // Restart proses di Android butuh Intent relaunch dari shell;
        // belum diimplementasikan. Jangan berpura-pura berhasil.
        log::warn!("gpui-android: restart belum diimplementasikan");
    }

    fn activate(&self, _ignoring_other_apps: bool) {
        // Activity sudah foreground saat kode ini jalan.
    }

    fn hide(&self) {
        // Padanan Android: moveTaskToBack. Belum diimplementasikan via JNI.
        log::warn!("gpui-android: hide (moveTaskToBack) belum diimplementasikan");
    }

    fn hide_other_apps(&self) {}
    fn unhide_other_apps(&self) {}

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        let state = self.shared.borrow();
        vec![Rc::new(AndroidDisplay {
            bounds: state.bounds(),
            refresh_interval: state.refresh_interval,
        })]
    }

    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        self.displays().into_iter().next()
    }

    fn on_displays_changed(&self, callback: Box<dyn FnMut()>) {
        self.shared.borrow_mut().displays_changed_callback = Some(callback);
    }

    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.shared.borrow().active_window_handle
    }

    fn open_window(
        &self,
        handle: AnyWindowHandle,
        _options: WindowParams,
    ) -> anyhow::Result<Box<dyn gpui::PlatformWindow>> {
        let is_primary = {
            let state = self.shared.borrow();
            state.primary_window_inner().is_none()
        };
        let inner = Rc::new(RefCell::new(WindowInner::new(handle, is_primary)));
        if is_primary {
            let mut state = self.shared.borrow_mut();
            state.primary_window = Some(Rc::downgrade(&inner));
            state.active_window_handle = Some(handle);
        } else {
            // Satu surface fisik: window tambahan dicatat dan menerima
            // callback-nya sendiri, tetapi tidak digambar/diberi input.
            // Padanan penuhnya (overlay/dialog di atas window utama) adalah
            // pekerjaan lanjutan yang tercatat.
            log::warn!(
                "gpui-android: window tambahan dibuka; hanya window utama yang ditampilkan (M1)"
            );
        }
        Ok(Box::new(AndroidWindow::new(self.shared.clone(), inner)))
    }

    fn window_appearance(&self) -> WindowAppearance {
        self.shared.borrow().appearance
    }

    fn open_url(&self, url: &str) {
        let app = self.shared.borrow().app.clone();
        if let Err(error) = jni_bridge::open_url(&app, url) {
            log::error!("gpui-android: open_url gagal: {error:#}");
        }
    }

    fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>) {
        // Deep link masuk lewat Intent di shell; belum disambungkan.
        self.shared.borrow_mut().open_urls_callback = Some(callback);
    }

    fn register_url_scheme(&self, _url: &str) -> Task<anyhow::Result<()>> {
        // Skema URL di Android dideklarasikan di AndroidManifest (intent
        // filter), bukan runtime.
        Task::ready(Err(anyhow::anyhow!(
            "register_url_scheme: deklarasikan intent-filter di AndroidManifest"
        )))
    }

    fn prompt_for_paths(
        &self,
        _options: PathPromptOptions,
    ) -> oneshot::Receiver<anyhow::Result<Option<Vec<PathBuf>>>> {
        // Padanan Android: Storage Access Framework (ACTION_OPEN_DOCUMENT)
        // lewat shell Java/Kotlin. Belum disambungkan di M1; error jujur.
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(Err(anyhow::anyhow!(
            "prompt_for_paths: SAF belum disambungkan (pekerjaan shell lanjutan)"
        )));
        rx
    }

    fn prompt_for_new_path(
        &self,
        _directory: &Path,
        _suggested_name: Option<&str>,
    ) -> oneshot::Receiver<anyhow::Result<Option<PathBuf>>> {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(Err(anyhow::anyhow!(
            "prompt_for_new_path: SAF belum disambungkan (pekerjaan shell lanjutan)"
        )));
        rx
    }

    fn can_select_mixed_files_and_dirs(&self) -> bool {
        false
    }

    fn reveal_path(&self, _path: &Path) {
        log::warn!("gpui-android: reveal_path tidak punya padanan Android");
    }

    fn open_with_system(&self, path: &Path) {
        // Padanan penuh: Intent ACTION_VIEW + FileProvider. Untuk path yang
        // sudah berupa URL, teruskan ke open_url.
        let text = path.to_string_lossy();
        if text.starts_with("http://") || text.starts_with("https://") {
            self.open_url(&text);
        } else {
            log::warn!(
                "gpui-android: open_with_system untuk file lokal belum diimplementasikan (FileProvider)"
            );
        }
    }

    fn on_quit(&self, callback: Box<dyn FnMut() -> bool>) {
        self.shared.borrow_mut().quit_callback = Some(callback);
    }

    fn on_reopen(&self, callback: Box<dyn FnMut()>) {
        self.shared.borrow_mut().reopen_callback = Some(callback);
    }

    fn on_system_sleep(&self, callback: Box<dyn FnMut()>) {
        self.shared.borrow_mut().system_sleep_callback = Some(callback);
    }

    fn on_system_wake(&self, callback: Box<dyn FnMut()>) {
        self.shared.borrow_mut().system_wake_callback = Some(callback);
    }

    fn on_app_lifecycle(&self, callback: Box<dyn FnMut(AppLifecyclePhase)>) {
        self.shared.borrow_mut().lifecycle_callback = Some(callback);
    }

    fn on_memory_warning(&self, callback: Box<dyn FnMut()>) {
        self.shared.borrow_mut().memory_warning_callback = Some(callback);
    }

    fn set_menus(&self, _menus: Vec<Menu>, _keymap: &Keymap) {
        // Tidak ada menu bar aplikasi di Android.
    }

    fn set_dock_menu(&self, _menu: Vec<MenuItem>, _keymap: &Keymap) {}

    fn on_app_menu_action(&self, _callback: Box<dyn FnMut(&dyn Action)>) {}
    fn on_will_open_app_menu(&self, _callback: Box<dyn FnMut()>) {}
    fn on_validate_app_menu_command(&self, _callback: Box<dyn FnMut(&dyn Action) -> bool>) {}

    fn thermal_state(&self) -> ThermalState {
        // PowerManager.getCurrentThermalStatus via JNI: pekerjaan lanjutan.
        ThermalState::Nominal
    }

    fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>) {
        self.shared.borrow_mut().thermal_callback = Some(callback);
    }

    fn prevent_idle_sleep(&self, _reason: &str) -> Task<anyhow::Result<ActivityGuard>> {
        // Padanan: WindowManager FLAG_KEEP_SCREEN_ON selama guard hidup.
        let app = self.shared.borrow().app.clone();
        app.set_window_flags(
            android_activity::WindowManagerFlags::KEEP_SCREEN_ON,
            android_activity::WindowManagerFlags::empty(),
        );
        Task::ready(Ok(ActivityGuard::new(move || {
            app.set_window_flags(
                android_activity::WindowManagerFlags::empty(),
                android_activity::WindowManagerFlags::KEEP_SCREEN_ON,
            );
        })))
    }

    fn app_path(&self) -> anyhow::Result<PathBuf> {
        let app = self.shared.borrow().app.clone();
        jni_bridge::app_path(&app)
    }

    fn path_for_auxiliary_executable(&self, name: &str) -> anyhow::Result<PathBuf> {
        // Binary pendamping di Android tinggal di nativeLibraryDir; belum
        // disambungkan.
        Err(anyhow::anyhow!(
            "path_for_auxiliary_executable({name}): belum diimplementasikan"
        ))
    }

    fn set_cursor_style(&self, _style: CursorStyle) {
        // Pointer sentuh tidak punya kursor; mouse fisik memakai kursor
        // sistem Android.
    }

    fn hide_cursor_until_mouse_moves(&self) {}

    fn is_cursor_visible(&self) -> bool {
        false
    }

    fn should_auto_hide_scrollbars(&self) -> bool {
        true
    }

    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        let app = self.shared.borrow().app.clone();
        match jni_bridge::clipboard_read_text(&app) {
            Ok(Some(text)) => Some(ClipboardItem::new_string(text)),
            Ok(None) => self.shared.borrow().clipboard_fallback.clone(),
            Err(error) => {
                log::warn!("gpui-android: baca clipboard sistem gagal: {error:#}");
                self.shared.borrow().clipboard_fallback.clone()
            }
        }
    }

    fn write_to_clipboard(&self, item: ClipboardItem) {
        self.shared.borrow_mut().clipboard_fallback = Some(item.clone());
        let text = item.entries.iter().find_map(|entry| match entry {
            ClipboardEntry::String(string) => Some(string.text.clone()),
            _ => None,
        });
        if let Some(text) = text {
            let app = self.shared.borrow().app.clone();
            if let Err(error) = jni_bridge::clipboard_write_text(&app, &text) {
                log::warn!("gpui-android: tulis clipboard sistem gagal: {error:#}");
            }
        }
    }

    fn write_credentials(
        &self,
        _url: &str,
        _username: &str,
        _password: &[u8],
    ) -> Task<anyhow::Result<()>> {
        // Padanan: Android Keystore. Belum diimplementasikan; error jujur
        // agar pemanggil tidak mengira kredensial tersimpan aman.
        Task::ready(Err(anyhow::anyhow!(
            "write_credentials: Android Keystore belum disambungkan"
        )))
    }

    fn read_credentials(&self, _url: &str) -> Task<anyhow::Result<Option<(String, Vec<u8>)>>> {
        Task::ready(Err(anyhow::anyhow!(
            "read_credentials: Android Keystore belum disambungkan"
        )))
    }

    fn delete_credentials(&self, _url: &str) -> Task<anyhow::Result<()>> {
        Task::ready(Err(anyhow::anyhow!(
            "delete_credentials: Android Keystore belum disambungkan"
        )))
    }

    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(AndroidKeyboardLayout)
    }

    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(DummyKeyboardMapper)
    }

    fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>) {
        self.shared.borrow_mut().keyboard_layout_callback = Some(callback);
    }
}
