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

mod public_data;

// Nama root main.rs yang dirujuk modul halaman sebagai `crate::<nama>`.
pub(crate) use ui::{
    art, backend, blocks, cli, cli_tools, game_tools, hover_fade, i18n, keyboard, mcp,
    offline_name, perf, plate, shell, text, theme, track_hover,
};

/// Titik masuk NativeActivity. Memblokir di event loop GPUI Android
/// sampai activity dihancurkan / aplikasi quit.
#[no_mangle]
fn android_main(app: gpui_android::AndroidApp) {
    // Folder privat aplikasi: fallback bila izin folder publik ditolak,
    // dan tempat log sementara sebelum akar data final ditentukan.
    let private_root = app
        .internal_data_path()
        .map(|dir| dir.join("Horizon"))
        .unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp/Horizon"));
    let _ = std::fs::create_dir_all(private_root.join("logs"));
    gpui_android::crash_log::install(private_root.join("logs"));
    gpui_android::crash_log::milestone("android_main mulai");

    // Keputusan Ben: data di folder publik /storage/emulated/0/Horizon/
    // (gampang ditembus file manager), bukan Android/data. Bila izin
    // All files access belum ada, layar izin Settings dibuka sekali dan
    // ditunggu; bila ditolak, run ini memakai struktur yang sama di
    // folder privat dan alasannya tercatat di log. Lihat public_data.rs.
    gpui_android::crash_log::milestone("menentukan folder data (publik/fallback)");
    let data = public_data::resolve(&app, &private_root);
    // Crash log final di <akar>/logs/ — di folder publik bila izin ada,
    // jadi Ben tinggal buka Horizon/logs/horizon-launcher.log dari file
    // manager untuk mengirimnya.
    gpui_android::crash_log::install(data.log_dir());
    gpui_android::crash_log::milestone(&format!(
        "folder data: {} (publik: {}); {}",
        data.root.display(),
        data.public,
        data.reason
    ));

    // Seam env official launcher: HORIZON_HOME = game home (saves, mods,
    // resourcepacks, logs, instances), HORIZON_LAUNCHER_HOME = data_dir
    // launcher (versions, minecraft, settings.json). HOME diarahkan ke
    // akar yang sama agar dirs::home_dir() konsisten; cache/config XDG
    // tetap di folder privat (tidak perlu diakses Ben, dan menghindari
    // sampah .cache/.config di folder publik).
    std::env::set_var("HOME", &data.root);
    std::env::set_var("HORIZON_HOME", data.game_home());
    std::env::set_var("HORIZON_LAUNCHER_HOME", data.launcher_home());
    if let Some(internal) = app.internal_data_path() {
        std::env::set_var("XDG_DATA_HOME", internal.join(".local/share"));
        std::env::set_var("XDG_CONFIG_HOME", internal.join(".config"));
        std::env::set_var("XDG_CACHE_HOME", internal.join(".cache"));
    }
    gpui_android::set_android_app(app);
    gpui_android::crash_log::milestone("membuat gpui::Application");
    let application = gpui_android::application();
    gpui_android::crash_log::milestone("masuk ui::run (event loop)");
    ui::run(application);
    gpui_android::crash_log::milestone("ui::run kembali (aplikasi berhenti)");
}
