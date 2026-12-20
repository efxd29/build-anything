//! Folder data publik di `/storage/emulated/0/Horizon/`.
//!
//! Keputusan Ben (20 Des 2026): folder data JANGAN di `Android/data/`
//! karena di Android sekarang folder itu susah ditembus file manager.
//! Mod, resource pack, log, world, dll harus gampang diakses dari file
//! manager, meniru pola folder ZaRust-nya
//! (`/storage/emulated/0/ZaRust/.minecraft/versions/26.3-rust/`).
//!
//! Struktur yang dipilih setia launcher official PC:
//!
//! ```text
//! /storage/emulated/0/Horizon/          <- HORIZON_HOME (game home official:
//!   saves/ mods/ resourcepacks/            saves, options.txt, instances,
//!   shaderpacks/ screenshots/ config/      logs, crash-reports — sama seperti
//!   instances/ logs/ crash-reports/        ~/.local/share/horizon di Linux)
//!   launcher/                            <- HORIZON_LAUNCHER_HOME (data_dir
//!     versions/ minecraft/ trash/          official: versions, minecraft,
//!     settings.json accounts.json          settings.json, accounts.json)
//!   logs/horizon-launcher.log            <- crash log port ini
//! ```
//!
//! Nama `Horizon` (bukan `.minecraft`, bukan `ZaRust`) karena itu nama
//! game home official-nya sendiri (`~/.local/share/horizon`); isinya
//! persis struktur official, hanya lokasinya yang dipindah ke penyimpanan
//! publik. Seam-nya env override official `HORIZON_HOME` +
//! `HORIZON_LAUNCHER_HOME` yang memang disediakan launcher untuk itu —
//! UI/kode official tidak diubah.
//!
//! Akses tulis bebas di `/storage/emulated/0/` pada Android modern
//! butuh All files access (`MANAGE_EXTERNAL_STORAGE`, API 30+), yang
//! hanya bisa diberikan pengguna lewat layar Settings khusus. Bila izin
//! ditolak/tidak tersedia, aplikasi tetap jalan dengan struktur yang
//! sama di folder privat aplikasi (fallback), dan alasannya tercatat
//! jelas di log — tidak stuck, tidak crash.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Akar folder publik. `/storage/emulated/0` adalah penyimpanan bersama
/// utama di semua HP Android modern (padanan yang Ben pakai untuk ZaRust).
pub const PUBLIC_ROOT: &str = "/storage/emulated/0/Horizon";

/// Subfolder game home official yang dibuat di awal agar Ben langsung
/// melihat tempat menaruh mod/resource pack/dll dari file manager.
const GAME_SUBDIRS: &[&str] = &[
    "saves",
    "mods",
    "resourcepacks",
    "shaderpacks",
    "screenshots",
    "config",
    "instances",
    "logs",
    "crash-reports",
];

/// Subfolder data launcher official (`data_dir()` di PC).
const LAUNCHER_SUBDIRS: &[&str] = &["versions", "minecraft", "trash"];

pub struct DataRoot {
    /// Akar yang dipakai run ini (publik atau fallback privat).
    pub root: PathBuf,
    /// True bila akar publik `/storage/emulated/0/Horizon` yang dipakai.
    pub public: bool,
    /// Penjelasan untuk log (kenapa publik/fallback).
    pub reason: String,
}

impl DataRoot {
    pub fn game_home(&self) -> PathBuf {
        self.root.clone()
    }
    pub fn launcher_home(&self) -> PathBuf {
        self.root.join("launcher")
    }
    pub fn log_dir(&self) -> PathBuf {
        self.root.join("logs")
    }
}

/// Uji tulis nyata: buat folder + tulis/hapus file probe. Izin yang
/// tercatat granted belum tentu berarti folder benar-benar bisa ditulis
/// (OEM, scoped storage), jadi keputusan akhir dari uji ini.
fn probe_writable(root: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root)
        .map_err(|e| format!("create_dir_all {} gagal: {e}", root.display()))?;
    let probe = root.join(".horizon-write-probe");
    std::fs::write(&probe, b"ok")
        .map_err(|e| format!("tulis probe {} gagal: {e}", probe.display()))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

fn create_structure(root: &Path) {
    for sub in GAME_SUBDIRS {
        let _ = std::fs::create_dir_all(root.join(sub));
    }
    for sub in LAUNCHER_SUBDIRS {
        let _ = std::fs::create_dir_all(root.join("launcher").join(sub));
    }
}

/// Tentukan akar data run ini.
///
/// Urutan:
/// 1. Folder publik sudah bisa ditulis (izin sudah pernah diberikan)
///    -> pakai publik, tanpa mengganggu pengguna.
/// 2. Belum bisa -> minta izin (layar Settings All files access di
///    API 30+, dialog runtime di bawahnya), tunggu pengguna kembali
///    (maks ~90 detik; berhenti lebih awal begitu jendela fokus lagi
///    dan izin tetap tidak ada), lalu uji tulis ulang.
/// 3. Tetap tidak bisa -> fallback struktur sama di folder privat
///    aplikasi; aplikasi tetap jalan penuh, hanya foldernya yang
///    susah diakses file manager. Run berikutnya mencoba lagi.
pub fn resolve(app: &gpui_android::AndroidApp, private_root: &Path) -> DataRoot {
    let public_root = PathBuf::from(PUBLIC_ROOT);

    if let Err(first_err) = probe_writable(&public_root) {
        // Belum bisa ditulis: minta izin sekali, lalu tunggu.
        let sdk = gpui_android::sdk_int(app).unwrap_or(0);
        let request_result = if sdk >= 30 {
            if gpui_android::is_external_storage_manager(app) {
                // Izin tercatat ada tapi uji tulis gagal (aneh/OEM);
                // tidak ada gunanya membuka Settings lagi.
                Err("All files access tercatat aktif tetapi folder publik tetap tidak bisa ditulis".to_string())
            } else {
                gpui_android::request_all_files_access(app)
                    .map_err(|e| format!("membuka layar izin All files access gagal: {e}"))
            }
        } else {
            gpui_android::request_legacy_storage_permission(app)
                .map_err(|e| format!("meminta izin penyimpanan runtime gagal: {e}"))
        };

        match request_result {
            Ok(()) => {
                // Tunggu pengguna di layar izin. Keluar dari tunggu bila:
                // folder jadi bisa ditulis (izin diberikan), atau
                // jendela fokus kembali sesudah sempat tidak fokus dan
                // izin tetap tidak ada (pengguna kembali tanpa memberi
                // izin), atau batas waktu habis. Tidak pernah menggantung
                // tanpa batas.
                let deadline = Instant::now() + Duration::from_secs(90);
                let mut saw_unfocused = false;
                let mut focused_since: Option<Instant> = None;
                loop {
                    if probe_writable(&public_root).is_ok() {
                        break;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    if gpui_android::has_window_focus(app) {
                        if saw_unfocused {
                            // Kembali ke aplikasi: beri jeda singkat
                            // (izin kadang tercatat sesaat sesudah
                            // kembali), lalu putuskan.
                            let since = *focused_since.get_or_insert_with(Instant::now);
                            if since.elapsed() > Duration::from_secs(3) {
                                break;
                            }
                        }
                    } else {
                        saw_unfocused = true;
                        focused_since = None;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
            Err(reason) => {
                let root = private_root.to_path_buf();
                create_structure(&root);
                return DataRoot {
                    root,
                    public: false,
                    reason: format!(
                        "folder publik tidak bisa ditulis ({first_err}); {reason}; memakai folder privat aplikasi"
                    ),
                };
            }
        }
    }

    match probe_writable(&public_root) {
        Ok(()) => {
            create_structure(&public_root);
            DataRoot {
                root: public_root,
                public: true,
                reason: "folder publik /storage/emulated/0/Horizon bisa ditulis".to_string(),
            }
        }
        Err(err) => {
            let root = private_root.to_path_buf();
            create_structure(&root);
            DataRoot {
                root,
                public: false,
                reason: format!(
                    "izin folder publik tidak diberikan/tidak cukup ({err}); memakai folder privat aplikasi untuk run ini, run berikutnya mencoba lagi"
                ),
            }
        }
    }
}
