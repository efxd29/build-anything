//! Shell APK Horizon Launcher: UI official apa adanya di atas backend
//! GPUI Android sendiri (`crates/gpui-android`).
//!
//! UI-nya bukan salinan dan bukan tampilan baru: `basis/launcher/src/main.rs`
//! official dimasukkan sebagai modul `ui` lewat `#[path]`, jadi semua
//! halaman/menu/fitur yang ter-compile adalah file yang sama persis dengan
//! bin desktop. Satu-satunya perbedaan titik masuk: desktop memanggil
//! `ui::run(gpui_platform::application())`, Android memanggil
//! `ui::run(gpui_android::application())`.
//!
//! Modul halaman official menulis `crate::theme`, `crate::shell`,
//! `crate::backend`, dst. — di bin desktop `crate::` adalah root main.rs,
//! di sini root-nya crate shell ini, jadi nama-nama itu di-re-export di
//! bawah agar path yang sama tetap resolve tanpa mengubah file halaman.

#[path = "../../../basis/launcher/src/main.rs"]
mod ui;

// Nama root main.rs yang dirujuk modul halaman sebagai `crate::<nama>`.
pub(crate) use ui::{
    art, backend, blocks, cli, cli_tools, game_tools, hover_fade, i18n, keyboard, mcp,
    offline_name, perf, plate, shell, text, theme, track_hover,
};

/// Titik masuk NativeActivity. Memblokir di event loop GPUI Android
/// sampai activity dihancurkan / aplikasi quit.
#[no_mangle]
fn android_main(app: gpui_android::AndroidApp) {
    // Log + panic hook ke folder data eksternal aplikasi
    // (Android/data/dev.playhorizon.launcher.personal/files/), yang bisa
    // dibuka dari file manager HP tanpa ADB. Tes M1 pertama force close
    // sesudah splash tanpa catatan apa pun; iterasi ini tidak boleh buta.
    let log_dir = app
        .external_data_path()
        .or_else(|| app.internal_data_path());
    if let Some(log_dir) = log_dir {
        gpui_android::crash_log::install(log_dir);
    }
    gpui_android::crash_log::milestone("android_main mulai");
    // Padanan Android untuk direktori rumah desktop: folder data internal
    // aplikasi. Kode launcher membaca rumah lewat `dirs`/`$HOME`, jadi
    // arahkan ke sana sebelum UI membaca setting/data apa pun.
    if let Some(home) = app.internal_data_path() {
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_DATA_HOME", home.join(".local/share"));
        std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
        std::env::set_var("XDG_CACHE_HOME", home.join(".cache"));
    }
    gpui_android::set_android_app(app);
    gpui_android::crash_log::milestone("membuat gpui::Application");
    let application = gpui_android::application();
    gpui_android::crash_log::milestone("masuk ui::run (event loop)");
    ui::run(application);
    gpui_android::crash_log::milestone("ui::run kembali (aplikasi berhenti)");
}
