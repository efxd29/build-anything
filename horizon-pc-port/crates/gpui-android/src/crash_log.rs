//! Log file + panic hook yang bisa diambil pengguna tanpa ADB.
//!
//! Tes M1 pertama di HP Ben (20 Des 2026): splash tampil lalu force
//! close, dan tidak ada satu pun catatan penyebabnya — `log::` di backend
//! ini sebelumnya tidak punya logger sama sekali (semua makro log jadi
//! no-op), dan panic Rust di NativeActivity hanya terlihat di logcat.
//!
//! Modul ini memasang:
//! - logger `log::Log` sederhana yang menulis ke file (append) di
//!   `logs/` folder data publik (`/storage/emulated/0/Horizon/logs/`,
//!   keputusan Ben — `Android/data/` susah ditembus file manager;
//!   fallback folder privat bila izin ditolak), yang bisa dibuka Ben
//!   dari file manager HP tanpa ADB;
//! - panic hook yang menulis pesan panic + lokasi + backtrace (bila
//!   tersedia) ke file yang sama sebelum proses mati;
//! - penanda waktu sejak `install` dipanggil, agar log menunjukkan di
//!   tahap mana waktu habis (layar hitam sebelum splash) dan tahap
//!   terakhir sebelum crash.
//!
//! File dibatasi: bila sudah lebih dari ~512 KiB saat `install`, file
//! lama diganti nama jadi `horizon-launcher.log.1` dan file baru dimulai,
//! agar log tidak tumbuh tanpa batas di HP pengguna.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

static LOG_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
static START: Mutex<Option<Instant>> = Mutex::new(None);
static WRITE_LOCK: Mutex<()> = Mutex::new(());

const MAX_LOG_BYTES: u64 = 512 * 1024;
pub const LOG_FILE_NAME: &str = "horizon-launcher.log";

fn elapsed_secs() -> f64 {
    START
        .lock()
        .ok()
        .and_then(|start| *start)
        .map(|start| start.elapsed().as_secs_f64())
        .unwrap_or(0.0)
}

/// Tulis satu baris ke file log (best-effort; kegagalan menulis log tidak
/// boleh ikut menjatuhkan aplikasi).
pub fn write_line(line: &str) {
    let path = match LOG_PATH.lock() {
        Ok(guard) => guard.clone(),
        Err(_) => None,
    };
    let Some(path) = path else { return };
    let _guard = WRITE_LOCK.lock();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{:8.3}s] {}", elapsed_secs(), line);
        let _ = file.flush();
    }
}

struct FileLogger;

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            write_line(&format!(
                "{} {}: {}",
                record.level(),
                record.target(),
                record.args()
            ));
        }
    }

    fn flush(&self) {}
}

static LOGGER: FileLogger = FileLogger;

/// Pasang logger + panic hook. `dir` adalah folder yang bisa ditulis
/// aplikasi dan bisa dibuka pengguna (data eksternal aplikasi).
/// Mengembalikan path file log yang dipakai.
pub fn install(dir: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(LOG_FILE_NAME);
    if let Ok(metadata) = std::fs::metadata(&path) {
        if metadata.len() > MAX_LOG_BYTES {
            let _ = std::fs::rename(&path, dir.join(format!("{LOG_FILE_NAME}.1")));
        }
    }
    if let Ok(mut guard) = START.lock() {
        *guard = Some(Instant::now());
    }
    if let Ok(mut guard) = LOG_PATH.lock() {
        *guard = Some(path.clone());
    }
    // Logger hanya bisa dipasang sekali per proses; abaikan bila sudah ada.
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);

    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "lokasi tidak diketahui".to_string());
        let payload = if let Some(text) = info.payload().downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            "payload panic bukan teks".to_string()
        };
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("<tanpa nama>");
        write_line(&format!(
            "PANIC di thread '{thread_name}' pada {location}: {payload}"
        ));
        // Backtrace hanya terisi bila RUST_BACKTRACE diaktifkan; tetap
        // ditulis agar build yang mengaktifkannya langsung terbaca.
        let backtrace = std::backtrace::Backtrace::force_capture();
        write_line(&format!("backtrace:\n{backtrace}"));
        previous_hook(info);
    }));

    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    write_line(&format!(
        "=== Horizon Launcher (port Android) mulai, unix {unix_secs} ==="
    ));
    path
}

/// Catat penanda tahap inisialisasi (untuk mengukur layar hitam awal dan
/// tahap terakhir sebelum crash).
pub fn milestone(name: &str) {
    write_line(&format!("tahap: {name}"));
    log::info!("gpui-android tahap: {name}");
}
