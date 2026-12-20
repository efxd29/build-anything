//! Backend GPUI untuk Android — ditulis sendiri dari awal (M1).
//!
//! Tujuan: menjalankan UI Horizon Launcher PC official apa adanya di
//! Android. Yang diimplementasikan di sini hanya lapisan platform GPUI
//! (`Platform`, `PlatformWindow`, `PlatformDisplay`, dispatcher) di atas
//! NativeActivity; rendering diserahkan ke renderer wgpu resmi GPUI
//! (`gpui-fast-wgpu::WgpuRenderer`) dan teks ke cosmic-text
//! (`CosmicTextSystem` dari crate yang sama).
//!
//! Aturan proyek: tidak memakai Starling, tidak memakai crate
//! `horizon-android` atau modul `android/` dari fork Horizon-Android
//! sebagai mesin. `android-activity`/`ndk`/`jni` adalah library jembatan
//! umum Android, bukan mesin port Horizon.
//!
//! # Pemakaian
//!
//! Di shell APK (crate cdylib dengan NativeActivity):
//!
//! ```ignore
//! #[no_mangle]
//! fn android_main(app: gpui_android::AndroidApp) {
//!     gpui_android::run(app, |cx| {
//!         // kode launching launcher official yang sama dengan desktop,
//!         // mis. cx.open_window(...)
//!     });
//! }
//! ```
//!
//! Atau, bila launcher sudah punya titik masuk `Application` sendiri,
//! ganti satu baris pembuatan aplikasi di Android:
//!
//! ```ignore
//! gpui_android::set_android_app(app);
//! let application = gpui_android::application(); // gpui::Application
//! application.run(|cx| { /* ... */ });
//! ```
//!
//! `Application::run` memblokir di event loop Android (thread
//! `android_main`) sampai aplikasi quit / activity dihancurkan. Callback
//! launching dipanggil setelah surface pertama + renderer wgpu siap.
//!
//! # Yang sudah nyata vs stub tercatat (M1)
//!
//! Nyata: lifecycle Init/TerminateWindow, surface ANativeWindow ->
//! raw-window-handle -> WgpuRenderer (Mailbox), resize/rotate/density,
//! pause/resume (unconfigure/replace surface, atlas dipertahankan),
//! sentuh (Touch -> tap/scroll/momentum core GPUI), mouse fisik + wheel,
//! keyboard fisik + karakter KeyCharacterMap, tombol Back (handler GPUI
//! atau default sistem), clipboard sistem (JNI), open_url (Intent),
//! appearance dark/light, soft keyboard show/hide, keep-screen-on,
//! dispatcher background/foreground/timer.
//!
//! Stub tercatat (padanan Android menyusul, error/None jujur):
//! prompt_for_paths/prompt_for_new_path (Storage Access Framework),
//! credentials (Android Keystore), prompt dialog (AlertDialog), insets
//! nyata (NativeActivity tidak mengeksposnya; butuh shell Java/Kotlin),
//! IME composition penuh (InputConnection), window tambahan (satu surface),
//! restart/hide (Intent relaunch/moveTaskToBack), thermal state.

#[cfg(target_os = "android")]
pub mod crash_log;
#[cfg(target_os = "android")]
mod dispatcher;
#[cfg(target_os = "android")]
mod event_loop;
#[cfg(target_os = "android")]
mod input;
#[cfg(target_os = "android")]
mod jni_bridge;
#[cfg(target_os = "android")]
mod platform;
#[cfg(target_os = "android")]
mod state;
#[cfg(target_os = "android")]
mod window;

#[cfg(target_os = "android")]
pub use android_activity::AndroidApp;

#[cfg(target_os = "android")]
mod android_api {
    use std::rc::Rc;
    use std::sync::Mutex;

    use android_activity::AndroidApp;

    use crate::platform::AndroidPlatform;
    use crate::state::Shared;

    static ANDROID_APP: Mutex<Option<AndroidApp>> = Mutex::new(None);
    static SCALE_OVERRIDE: Mutex<Option<f32>> = Mutex::new(None);

    /// Simpan `AndroidApp` dari `android_main` agar `application()` bisa
    /// memakainya. Panggil sekali sebelum `application()`.
    pub fn set_android_app(app: AndroidApp) {
        *ANDROID_APP.lock().unwrap() = Some(app);
    }

    /// Override scale factor (logical pixel per dp). Default: density
    /// perangkat / 160. UI PC yang padat mungkin butuh scale lebih kecil
    /// agar muat di layar HP; keputusan itu milik launcher, bukan backend.
    pub fn set_scale_factor_override(scale: Option<f32>) {
        *SCALE_OVERRIDE.lock().unwrap() = scale;
    }

    /// Buat `gpui::Application` dengan backend Android ini.
    ///
    /// Panik bila `set_android_app` belum dipanggil — itu kesalahan
    /// pemrograman shell, bukan kondisi runtime.
    pub fn application() -> gpui::Application {
        let app = ANDROID_APP
            .lock()
            .unwrap()
            .take()
            .expect("gpui_android::set_android_app(app) harus dipanggil sebelum application()");
        let scale_override = *SCALE_OVERRIDE.lock().unwrap();
        let shared = Shared::new(app, scale_override);
        gpui::Application::with_platform(Rc::new(AndroidPlatform { shared }))
    }

    /// Jalan pintas: simpan app, buat Application, jalankan.
    /// `on_finish_launching` dipanggil di thread `android_main` setelah
    /// surface pertama siap; method ini memblokir sampai aplikasi selesai.
    pub fn run(app: AndroidApp, on_finish_launching: impl FnOnce(&mut gpui::App) + 'static) {
        set_android_app(app);
        application().run(on_finish_launching);
    }
}

#[cfg(target_os = "android")]
pub use android_api::{application, run, set_android_app, set_scale_factor_override};

/// Layanan penyimpanan publik untuk shell APK (folder data di
/// /storage/emulated/0/): cek + minta All files access lewat JNI.
#[cfg(target_os = "android")]
pub use jni_bridge::{
    has_window_focus, is_external_storage_manager, request_all_files_access,
    request_legacy_storage_permission, sdk_int,
};

/// Di luar Android crate ini tidak punya backend; fungsi ini ada agar
/// kode launcher yang sama tetap ter-compile untuk target desktop saat
/// memeriksa tipe, dan panik jelas bila benar-benar dipanggil.
#[cfg(not(target_os = "android"))]
pub fn application() -> gpui::Application {
    panic!("gpui_android::application() hanya tersedia di target Android")
}
