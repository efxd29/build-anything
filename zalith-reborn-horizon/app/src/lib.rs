//! Zalith Reborn Horizon — engine entry planted into original Zalith Reborn.
//!
//! Play in the original Reborn menu starts this NativeActivity, and
//! `android_main` boots the pinned official Horizon desktop nightly
//! (26.4.1, commit `fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6`) directly:
//! no intermediate menu, account, or download page in this library.
//!
//! Boot order:
//! 1. Resolve folders: big data in internal app storage; user folder
//!    `/storage/emulated/0/games/com.movtery.zalithlauncher`, falling
//!    back to the app-specific external folder when Android refuses it.
//! 2. Open the engine log + panic hook.
//! 3. Extract the bundled Horizon facts archive from APK assets.
//! 4. Prepare resources like ZaRust: already-assembled resources are
//!    reused; otherwise the pinned game files download first from
//!    Mojang's official CDN (streamed, with a visible progress screen
//!    drawn on the NativeActivity window), then assemble Java-free
//!    and boot straight into the game. Imported `input/` files are
//!    still honoured when present.
//! 5. Inject launch arguments (`--game-dir`, `--home`, `--resources`,
//!    `--fullscreen`) via the environment patch 0002 reads, register
//!    the AndroidApp (patch 0002), run `horizon_game::main()` on a
//!    guest-sized stack, then end the :game process (one winit event
//!    loop per process; next Play starts a fresh process).
#![forbid(unsafe_op_in_unsafe_fn)]

use std::ffi::{CString, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use winit::platform::android::activity::AndroidApp;


/// The pinned nightly this engine entry boots. Keep in sync with the workflow's
/// `HORIZON_PIN` and STATUS.md; the facts archive name derives from it.
const HORIZON_PIN: &str = "fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6";
const MINECRAFT_VERSION: &str = "26.4.1";
/// Asset index id for 26.4.1: the version JSON names assets "36"
/// (sha1 pinned in research-lock.json), so the file is
/// `assets/indexes/36.json` -- not the 26.json example name in upstream
/// docs/prepare-without-java.md. If the player's index has another name,
/// the engine entry also accepts any single `*.json` in `input/assets/indexes/`.
const ASSET_INDEX_NAME: &str = "36.json";

/// Guest stack the engine requires: 128 MiB guest + 8 MiB host headroom
/// (crates/horizon-guest-stack/src/guest_stack_constants.rs at the pin).
/// The `android_main` thread's own stack is far smaller, and upstream's
/// `prepare_main` refuses to start below the requirement, so the game runs
/// on a stack this engine entry maps itself.
const GUEST_STACK_BYTES: usize = 128 * 1024 * 1024;
const HOST_HEADROOM: usize = 8 * 1024 * 1024;
const STACK_BYTES: usize = GUEST_STACK_BYTES + HOST_HEADROOM + 16 * 1024 * 1024;

/// Environment variable patch 0002 reads: one launch argument per line.
/// Paths therefore must not contain a newline; app-specific Android paths
/// never do, and the engine entry checks before injecting.
const ARGS_ENV: &str = "ZALITH_REBORN_HORIZON_ARGS";

static ENGINE_LOG: Mutex<Option<File>> = Mutex::new(None);
static CRASH_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn log_line(message: &str) {
    // stderr goes to logcat on Android; the file is what Ben can send back.
    eprintln!("Zalith Reborn Horizon: {message}");
    if let Ok(mut slot) = ENGINE_LOG.lock()
        && let Some(file) = slot.as_mut()
    {
        let _ = writeln!(file, "[{}] {message}", unix_seconds());
        let _ = file.flush();
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Shared external folder Ben asked for (2026-12-27): logs, resource
/// packs, `.hmod` files and input live here where a file manager reaches
/// them, while the big downloaded/assembled data stays in internal app
/// storage (small external folder, big internal data).
const SHARED_EXTERNAL: &str = "/storage/emulated/0/games/com.movtery.zalithlauncher";

/// The folders this engine entry owns.
///
/// - `external` (`/storage/emulated/0/games/com.movtery.zalithlauncher` when Android
///   allows it): `logs/`, `crash-reports/`, `resourcepacks/`, `hmods/`,
///   `input/`. This is also the engine `--home`, so its own
///   `logs/latest.log` and `crash-reports/` land in the same place.
/// - `game_dir` and `resources` stay in internal app storage: saves and
///   the tens of thousands of assembled resource files are the big data,
///   and internal storage is fast and always writable.
/// - `game_dir/resourcepacks` and `game_dir/mods` are symlinks to the
///   external `resourcepacks/` and `hmods/` when the filesystem allows
///   it, so the engine reads user packs/mods from the external folder.
///
/// Android 13 scoped storage: a NativeActivity with `hasCode="false"`
/// cannot ask for a runtime permission or open the all-files-access
/// settings screen by itself, so writing the shared path may be refused
/// until Ben grants all-files access in system Settings. That refusal is
/// never a crash: the engine entry falls back to the app-specific external
/// folder (`Android/data/com.movtery.zalithlauncher/files/games/com.movtery.zalithlauncher`, same
/// subfolders, no permission needed) and records why in the log and in
/// `input/READ-ME.txt`.
struct Folders {
    internal: PathBuf,
    /// User-facing root: shared `games/com.movtery.zalithlauncher` or the fallback.
    external: PathBuf,
    /// True when `external` is the shared path, false on fallback.
    external_shared: bool,
    /// Why the fallback was taken (empty when shared worked).
    external_note: String,
    game_dir: PathBuf,
    home: PathBuf,
    input: PathBuf,
    resources: PathBuf,
}

/// Creates `root` plus the user subfolders and proves writability with a
/// probe file (a folder can exist yet refuse writes under scoped
/// storage). Returns the first error verbatim for the log.
fn prepare_external(root: &Path) -> Result<(), String> {
    for sub in [
        "logs",
        "crash-reports",
        "resourcepacks",
        "hmods",
        "input",
        "config",
        "controls",
        "backgrounds",
        "mouse",
        "shaderpacks",
        "world-downloads",
    ] {
        let dir = root.join(sub);
        fs::create_dir_all(&dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let probe = root.join(".write-test");
    fs::write(&probe, b"minecraft")
        .map_err(|e| format!("cannot write {}: {e}", probe.display()))?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

impl Folders {
    fn resolve(app: &AndroidApp) -> Result<Self, String> {
        // AndroidApp::internal_data_path / external_data_path are the
        // android-activity 0.6 accessors for ANativeActivity's
        // internalDataPath / externalDataPath (docs.rs android-activity).
        let internal = app
            .internal_data_path()
            .ok_or("Android gave no internal data path")?;
        let shared = PathBuf::from(SHARED_EXTERNAL);
        let (external, external_shared, external_note) = match prepare_external(&shared) {
            Ok(()) => (shared, true, String::new()),
            Err(shared_err) => {
                // Fallback: same games/com.movtery.zalithlauncher shape inside the
                // app-specific external folder, which needs no
                // permission; internal storage is the last resort.
                let base = app.external_data_path().unwrap_or_else(|| internal.clone());
                let fallback = base.join("games").join("com.movtery.zalithlauncher");
                prepare_external(&fallback).map_err(|fallback_err| {
                    format!(
                        "shared folder refused ({shared_err}) and fallback {}                          also failed: {fallback_err}",
                        fallback.display()
                    )
                })?;
                let note = format!(
                    "shared folder {SHARED_EXTERNAL} is not writable yet                      ({shared_err}); using {} instead. Grant Zalith Reborn all-files access in Android Settings > Apps > Zalith Reborn > Permissions to use the shared folder.",
                    fallback.display()
                );
                (fallback, false, note)
            }
        };
        let folders = Self {
            game_dir: internal.join("game"),
            home: external.clone(),
            input: external.join("input"),
            resources: internal.join("resources").join(MINECRAFT_VERSION),
            internal,
            external,
            external_shared,
            external_note,
        };
        for dir in [
            &folders.game_dir,
            &folders.internal.join("resources"),
        ] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        folders.link_user_folders();
        Ok(folders)
    }

    /// Points the engine's pack/mod folders at the external ones.
    /// Best-effort: if a symlink cannot be made (or a real folder is
    /// already there), the engine simply uses its internal folder and
    /// the external folder stays for manual file management; either way
    /// it is logged, never fatal.
    fn link_user_folders(&self) {
        for (link_name, target) in [
            ("resourcepacks", self.external.join("resourcepacks")),
            ("mods", self.external.join("hmods")),
        ] {
            let link = self.game_dir.join(link_name);
            if link.symlink_metadata().is_ok() {
                continue;
            }
            #[cfg(unix)]
            match std::os::unix::fs::symlink(&target, &link) {
                Ok(()) => eprintln!(
                    "Zalith Reborn Horizon: {} -> {}",
                    link.display(),
                    target.display()
                ),
                Err(e) => eprintln!(
                    "Zalith Reborn Horizon: cannot link {} -> {}: {e};                      the engine will use its internal {link_name} folder",
                    link.display(),
                    target.display()
                ),
            }
        }
    }
}

fn install_log_and_panic_hook(folders: &Folders) {
    let log_path = folders.external.join("logs").join("horizon.log");
    match OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(file) => {
            if let Ok(mut slot) = ENGINE_LOG.lock() {
                *slot = Some(file);
            }
        }
        Err(e) => eprintln!("Zalith Reborn Horizon: cannot open {}: {e}", log_path.display()),
    }
    if let Ok(mut slot) = CRASH_DIR.lock() {
        *slot = Some(folders.external.join("crash-reports"));
    }
    // Chain the previous hook so the panic still reaches logcat, and write a
    // file Ben can send. The engine installs its own crash reporting later
    // (crates/horizon-client-render/src/crash.rs at the pin); this hook only
    // covers the engine entry and anything before that.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let text = format!(
            "Zalith Reborn Horizon {MINECRAFT_VERSION} nightly {HORIZON_PIN}\n{info}\n{backtrace}\n"
        );
        log_line(&text);
        if let Ok(slot) = CRASH_DIR.lock()
            && let Some(dir) = slot.as_ref()
        {
            let _ = fs::create_dir_all(dir);
            let _ = fs::write(dir.join(format!("crash-{}.txt", unix_seconds())), &text);
        }
        previous(info);
    }));
}

fn write_input_readme(folders: &Folders) {
    let shared_note = if folders.external_shared {
        "Shared user folder is in use.".to_string()
    } else if folders.external_note.is_empty() {
        "App-specific external folder is in use.".to_string()
    } else {
        folders.external_note.clone()
    };
    let text = format!(
        "Zalith Reborn Horizon {MINECRAFT_VERSION} nightly {HORIZON_PIN}\n\
         {shared_note}\
         \n\
         User folder (logs, resourcepacks, hmods, input):\n\
         \x20  {external}\
         \x20  logs/           horizon.log + latest.log\n\
         \x20  crash-reports/  crash files to send back\n\
         \x20  resourcepacks/  put resource pack .zip files here\n\
         \x20  hmods/          put .hmod files here\n\
         \x20  input/          import folder, see below\n\
         \n\
         Play in the Reborn menu starts Horizon directly. Resources\n\
         already assembled on this phone are reused as-is.\n\
         \n\
         If resources are not on the phone yet, put ONE of these in\n\
         input/, then press Play again:\n\
         \n\
         A) A pre-assembled resources folder:\n\
         \x20  input/resources/horizon-resources.json  (+ the rest)\n\
         \n\
         B) Assemble inputs from your own Minecraft Java Edition:\n\
         \x20  input/{MINECRAFT_VERSION}.jar\n\
         \x20  input/assets/indexes/{ASSET_INDEX_NAME}\n\
         \x20  input/assets/objects/...\n",
        external = folders.external.display(),
    );
    let _ = fs::write(folders.input.join("READ-ME.txt"), text);
}

/// Where the bundled facts archive lands in internal storage.
fn bundled_facts_path(folders: &Folders) -> PathBuf {
    folders
        .internal
        .join("facts")
        .join(format!("horizon-facts-{MINECRAFT_VERSION}.zip"))
}

/// The facts archive assemble will use: the APK-bundled copy extracted to
/// internal storage wins; `input/` is only the manual test fallback.
fn facts_path(folders: &Folders) -> PathBuf {
    let bundled = bundled_facts_path(folders);
    if bundled.is_file() {
        bundled
    } else {
        folders
            .input
            .join(format!("horizon-facts-{MINECRAFT_VERSION}.zip"))
    }
}

/// Extracts `assets/horizon-facts-<version>.zip` from the APK into
/// internal storage (once; later starts reuse it). Returns true when a
/// facts archive (bundled or manual fallback) is present afterwards.
fn ensure_bundled_facts(app: &AndroidApp, folders: &Folders) -> bool {
    let dest = bundled_facts_path(folders);
    if dest.is_file() && fs::metadata(&dest).map(|m| m.len()).unwrap_or(0) > 0 {
        return true;
    }
    let asset_name = format!("horizon-facts-{MINECRAFT_VERSION}.zip");
    let Ok(c_name) = CString::new(asset_name.clone()) else {
        return facts_path(folders).is_file();
    };
    let Some(mut asset) = app.asset_manager().open(&c_name) else {
        log_line(&format!(
            "no bundled facts asset {asset_name} in this APK build;              falling back to input/ (manual test route only)"
        ));
        return facts_path(folders).is_file();
    };
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = dest.with_extension("zip.part");
    let copied = (|| -> std::io::Result<u64> {
        let mut out = File::create(&tmp)?;
        let mut buf = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = asset.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            total += n as u64;
        }
        out.flush()?;
        Ok(total)
    })();
    match copied {
        Ok(total) if total > 0 => match fs::rename(&tmp, &dest) {
            Ok(()) => {
                log_line(&format!(
                    "bundled Horizon facts extracted to {} ({total} bytes)",
                    dest.display()
                ));
                true
            }
            Err(e) => {
                log_line(&format!("bundled facts rename failed: {e}"));
                let _ = fs::remove_file(&tmp);
                facts_path(folders).is_file()
            }
        },
        Ok(_) => {
            log_line("bundled facts asset was empty; falling back to input/");
            let _ = fs::remove_file(&tmp);
            facts_path(folders).is_file()
        }
        Err(e) => {
            log_line(&format!("bundled facts extraction failed: {e}"));
            let _ = fs::remove_file(&tmp);
            facts_path(folders).is_file()
        }
    }
}

fn has_manifest(dir: &Path) -> bool {
    // A finished preparation only: manifest naming this Minecraft
    // version plus the horizon-prepare stamp. A half-assembled folder
    // from an interrupted first Play must re-assemble, not boot into
    // a worldgen crash at Loading terrain.
    if !dir.join("horizon-prepare.json").is_file() {
        return false;
    }
    let Ok(text) = fs::read_to_string(dir.join("horizon-resources.json")) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("minecraft").and_then(|m| m.as_str()).map(str::to_owned))
        .is_some_and(|m| m == MINECRAFT_VERSION)
}

/// Finds the asset index: the documented name first, else the only JSON in
/// `input/assets/indexes/`.
fn find_asset_index(input: &Path) -> Option<PathBuf> {
    let indexes = input.join("assets").join("indexes");
    let named = indexes.join(ASSET_INDEX_NAME);
    if named.is_file() {
        return Some(named);
    }
    let mut jsons: Vec<PathBuf> = fs::read_dir(&indexes)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    jsons.sort();
    match jsons.len() {
        1 => jsons.pop(),
        _ => None,
    }
}

/// Client jar already present in internal storage from an earlier
/// install (standard versions/<version>/<version>.jar layout).
fn internal_client_jar(internal: &Path) -> PathBuf {
    internal
        .join("minecraft")
        .join("versions")
        .join(MINECRAFT_VERSION)
        .join(format!("{MINECRAFT_VERSION}.jar"))
}

/// Asset index already present in internal storage, if any.
fn internal_asset_index(internal: &Path) -> Option<PathBuf> {
    let indexes = internal.join("minecraft").join("assets").join("indexes");
    let named = indexes.join(ASSET_INDEX_NAME);
    if named.is_file() {
        return Some(named);
    }
    let mut jsons: Vec<PathBuf> = fs::read_dir(&indexes)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    jsons.sort();
    match jsons.len() {
        1 => jsons.pop(),
        _ => None,
    }
}

/// Makes sure prepared resources exist and returns the folder to pass as
/// `--resources`. Never fails the boot: with nothing usable it returns the
/// internal resources path anyway and lets the engine show its own
/// no-resources screen, after logging exactly what is missing.


// ---------------------------------------------------------- progress screen
// ZaRust downloads its data first with visible progress; Play here does
// the same. The download/assemble runs on the android_main thread (plus
// its worker threads) while a drawer thread paints phase + percent +
// bar directly on the NativeActivity window buffer. It only *queries*
// `app.native_window()` -- it never calls poll_events, so no lifecycle
// event is consumed before winit builds its event loop. Drawing stops
// and the thread joins before the game starts, so winit owns the
// surface alone from then on.
static PROGRESS_ACTIVE: AtomicBool = AtomicBool::new(false);
static PROGRESS_DONE: AtomicU64 = AtomicU64::new(0);
static PROGRESS_TOTAL: AtomicU64 = AtomicU64::new(0);
static PROGRESS_PHASE: Mutex<String> = Mutex::new(String::new());

static PROGRESS_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
static PROGRESS_WRITTEN: AtomicU64 = AtomicU64::new(u64::MAX);

fn write_progress_file() {
    let done = PROGRESS_DONE.load(Ordering::Relaxed);
    let total = PROGRESS_TOTAL.load(Ordering::Relaxed);
    let percent = if total > 0 { done.saturating_mul(100) / total } else { 0 };
    if PROGRESS_WRITTEN.swap(percent, Ordering::Relaxed) == percent {
        return;
    }
    let phase = PROGRESS_PHASE.lock().map(|slot| slot.clone()).unwrap_or_default();
    if let Ok(slot) = PROGRESS_FILE.lock()
        && let Some(path) = slot.as_ref()
    {
        let _ = fs::write(path, format!("{phase} {percent}%\n{percent}\n"));
    }
}

fn set_progress(phase: &str, done: u64, total: u64) {
    if let Ok(mut slot) = PROGRESS_PHASE.lock() {
        *slot = phase.to_string();
    }
    PROGRESS_DONE.store(done, Ordering::Relaxed);
    PROGRESS_TOTAL.store(total, Ordering::Relaxed);
    PROGRESS_WRITTEN.store(u64::MAX, Ordering::Relaxed);
    write_progress_file();
}

fn add_progress(bytes: u64) {
    PROGRESS_DONE.fetch_add(bytes, Ordering::Relaxed);
    write_progress_file();
}

fn sub_progress(bytes: u64) {
    PROGRESS_DONE.fetch_sub(bytes, Ordering::Relaxed);
}

#[repr(C)]
struct WindowBuffer {
    width: i32,
    height: i32,
    stride: i32,
    format: i32,
    bits: *mut u8,
    reserved: [u32; 6],
}

struct WindowFns {
    lock: unsafe extern "C" fn(*mut std::ffi::c_void, *mut WindowBuffer, *mut std::ffi::c_void) -> i32,
    unlock_and_post: unsafe extern "C" fn(*mut std::ffi::c_void) -> i32,
    set_geometry: unsafe extern "C" fn(*mut std::ffi::c_void, i32, i32, i32) -> i32,
}

fn window_fns() -> Option<&'static WindowFns> {
    static FNS: std::sync::OnceLock<Option<WindowFns>> = std::sync::OnceLock::new();
    FNS.get_or_init(|| unsafe {
        let lib_name = CString::new("libandroid.so").ok()?;
        let handle = libc::dlopen(lib_name.as_ptr(), libc::RTLD_NOW);
        if handle.is_null() {
            return None;
        }
        let sym = |name: &str| -> Option<*mut std::ffi::c_void> {
            let c_name = CString::new(name).ok()?;
            let ptr = libc::dlsym(handle, c_name.as_ptr());
            if ptr.is_null() { None } else { Some(ptr) }
        };
        Some(WindowFns {
            lock: std::mem::transmute(sym("ANativeWindow_lock")?),
            unlock_and_post: std::mem::transmute(sym("ANativeWindow_unlockAndPost")?),
            set_geometry: std::mem::transmute(sym("ANativeWindow_setBuffersGeometry")?),
        })
    })
    .as_ref()
}

/// 3x5 bitmap glyphs for the progress text (phase, percent, MB).
fn glyph(ch: char) -> [&'static str; 5] {
    match ch {
        'A' => ["010", "101", "111", "101", "101"],
        'B' => ["110", "101", "110", "101", "110"],
        'C' => ["011", "100", "100", "100", "011"],
        'D' => ["110", "101", "101", "101", "110"],
        'E' => ["111", "100", "110", "100", "111"],
        'F' => ["111", "100", "110", "100", "100"],
        'G' => ["011", "100", "101", "101", "011"],
        'I' => ["111", "010", "010", "010", "111"],
        'L' => ["100", "100", "100", "100", "111"],
        'M' => ["101", "111", "111", "101", "101"],
        'N' => ["101", "111", "111", "111", "101"],
        'O' => ["010", "101", "101", "101", "010"],
        'P' => ["110", "101", "110", "100", "100"],
        'R' => ["110", "101", "110", "101", "101"],
        'S' => ["011", "100", "010", "001", "110"],
        'T' => ["111", "010", "010", "010", "010"],
        'W' => ["101", "101", "111", "111", "101"],
        '0' => ["111", "101", "101", "101", "111"],
        '1' => ["010", "110", "010", "010", "111"],
        '2' => ["110", "001", "010", "100", "111"],
        '3' => ["110", "001", "010", "001", "110"],
        '4' => ["101", "101", "111", "001", "001"],
        '5' => ["111", "100", "110", "001", "110"],
        '6' => ["011", "100", "110", "101", "010"],
        '7' => ["111", "001", "010", "010", "010"],
        '8' => ["010", "101", "010", "101", "010"],
        '9' => ["010", "101", "011", "001", "110"],
        '%' => ["101", "001", "010", "100", "101"],
        '.' => ["000", "000", "000", "000", "010"],
        '/' => ["001", "001", "010", "100", "100"],
        '-' => ["000", "000", "111", "000", "000"],
        _ => ["000", "000", "000", "000", "000"],
    }
}

fn draw_progress(window: *mut std::ffi::c_void, geometry_for: &mut usize) {
    let Some(fns) = window_fns() else { return };
    unsafe {
        if *geometry_for != window as usize {
            // 0x0 keeps the window's own size; format 1 = RGBA_8888.
            (fns.set_geometry)(window, 0, 0, 1);
            *geometry_for = window as usize;
        }
        let mut buffer = WindowBuffer {
            width: 0,
            height: 0,
            stride: 0,
            format: 0,
            bits: std::ptr::null_mut(),
            reserved: [0; 6],
        };
        if (fns.lock)(window, &mut buffer, std::ptr::null_mut()) != 0
            || buffer.bits.is_null()
            || buffer.width <= 0
            || buffer.height <= 0
            || buffer.stride < buffer.width
        {
            return;
        }
        let (w, h, stride) = (
            buffer.width as usize,
            buffer.height as usize,
            buffer.stride as usize,
        );
        let pixels = buffer.bits.cast::<u32>();
        let pack = |r: u32, g: u32, b: u32| 0xFF00_0000 | (b << 16) | (g << 8) | r;
        let bg = pack(16, 20, 24);
        let fg = pack(240, 240, 240);
        let dim = pack(90, 100, 110);
        let fill = pack(61, 220, 132);
        for y in 0..h {
            for x in 0..w {
                pixels.add(y * stride + x).write_unaligned(bg);
            }
        }
        let done = PROGRESS_DONE.load(Ordering::Relaxed);
        let total = PROGRESS_TOTAL.load(Ordering::Relaxed);
        let fraction = if total > 0 {
            (done as f64 / total as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let phase = PROGRESS_PHASE
            .lock()
            .map(|slot| slot.clone())
            .unwrap_or_default();
        let percent = (fraction * 100.0) as u64;
        let title = if phase.is_empty() {
            format!("DOWNLOADING {MINECRAFT_VERSION}")
        } else {
            phase
        };
        let detail = if total > 1000 {
            format!(
                "{} / {} MB",
                done / 1_000_000,
                total / 1_000_000
            )
        } else {
            String::new()
        };
        let scale = (w / 360).clamp(3, 8);
        let draw_text = |text: &str, cy: usize, color: u32| {
            let text_w = text.chars().count() * 4 * scale;
            let mut cx = w.saturating_sub(text_w) / 2;
            for ch in text.chars() {
                let rows = glyph(ch.to_ascii_uppercase());
                for (row, bits) in rows.iter().enumerate() {
                    for (col, bit) in bits.bytes().enumerate() {
                        if bit != b'1' {
                            continue;
                        }
                        for dy in 0..scale {
                            for dx in 0..scale {
                                let x = cx + col * scale + dx;
                                let y = cy + row * scale + dy;
                                if x < w && y < h {
                                    pixels.add(y * stride + x).write_unaligned(color);
                                }
                            }
                        }
                    }
                }
                cx += 4 * scale;
            }
        };
        let bar_w = w * 70 / 100;
        let bar_x = (w - bar_w) / 2;
        let bar_h = (h / 40).clamp(16, 36);
        let bar_y = h / 2;
        draw_text(
            &format!("{title} {percent}%"),
            bar_y.saturating_sub(5 * scale + 24),
            fg,
        );
        for y in bar_y..(bar_y + bar_h).min(h) {
            for x in bar_x..(bar_x + bar_w).min(w) {
                let edge = y == bar_y || y == bar_y + bar_h - 1 || x == bar_x || x == bar_x + bar_w - 1;
                let filled = (x - bar_x) as f64 <= bar_w as f64 * fraction;
                let color = if edge {
                    fg
                } else if filled {
                    fill
                } else {
                    dim
                };
                pixels.add(y * stride + x).write_unaligned(color);
            }
        }
        if !detail.is_empty() {
            draw_text(&detail, bar_y + bar_h + 24, fg);
        }
        (fns.unlock_and_post)(window);
    }
}

fn spawn_progress_screen(app: AndroidApp) -> std::thread::JoinHandle<()> {
    PROGRESS_ACTIVE.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        let mut geometry_for = 0usize;
        let mut last_logged_percent = u64::MAX;
        while PROGRESS_ACTIVE.load(Ordering::Relaxed) {
            if let Some(window) = app.native_window() {
                draw_progress(window.ptr().as_ptr().cast(), &mut geometry_for);
            }
            let done = PROGRESS_DONE.load(Ordering::Relaxed);
            let total = PROGRESS_TOTAL.load(Ordering::Relaxed);
            if total > 1000 {
                let percent = done.saturating_mul(100) / total;
                if percent >= last_logged_percent.saturating_add(5) || last_logged_percent == u64::MAX {
                    last_logged_percent = percent;
                    log_line(&format!(
                        "download progress {percent}% ({done}/{total} bytes)"
                    ));
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    })
}

fn stop_progress_screen(handle: std::thread::JoinHandle<()>) {
    PROGRESS_ACTIVE.store(false, Ordering::Relaxed);
    let _ = handle.join();
}


/// Streams one file to `dest` (never into memory whole), verifying the
/// exact size Mojang's JSON names, retrying transient failures.
/// Already-complete files are kept, so a later Play resumes where a
/// failed download stopped instead of starting over.
fn save_streamed(
    agent: &ureq::Agent,
    url: &str,
    dest: &Path,
    size: u64,
) -> Result<(), String> {
    if dest.is_file() && fs::metadata(dest).map(|m| m.len()).unwrap_or(0) == size {
        add_progress(size);
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("part");
    let mut last_err = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(600 * attempt));
        }
        let attempt_bytes = AtomicU64::new(0);
        let result = (|| -> Result<(), String> {
            let mut response = agent
                .get(url)
                .header("User-Agent", "ZalithReborn-Horizon/26.4.1")
                .call()
                .map_err(|e| e.to_string())?;
            // as_reader() is unlimited. read_to_vec() caps at 10 MiB --
            // that cap is exactly why ZalithReborn-9 never downloaded:
            // the 42.6 MB client jar died on it, the error went to the
            // log only, and Play fell through to the no-resources screen.
            let mut reader = response.body_mut().as_reader();
            let mut out = File::create(&tmp).map_err(|e| e.to_string())?;
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                attempt_bytes.fetch_add(n as u64, Ordering::Relaxed);
                add_progress(n as u64);
            }
            out.flush().map_err(|e| e.to_string())?;
            let written = attempt_bytes.load(Ordering::Relaxed);
            if written != size {
                return Err(format!("size {written} != {size} for {url}"));
            }
            fs::rename(&tmp, dest).map_err(|e| e.to_string())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                sub_progress(attempt_bytes.load(Ordering::Relaxed));
                let _ = fs::remove_file(&tmp);
                last_err = e;
            }
        }
    }
    Err(format!("{url}: {last_err}"))
}

fn fetch_json(agent: &ureq::Agent, url: &str) -> Result<(Vec<u8>, serde_json::Value), String> {
    let mut response = agent
        .get(url)
        .header("User-Agent", "ZalithReborn-Horizon/26.4.1")
        .call()
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    Ok((bytes, value))
}

/// Downloads the pinned game files from Mojang's official CDN into
/// internal storage (same hosts the official launcher uses), so Play
/// downloads its data first like ZaRust, then assembles and opens the
/// game. No account page, no shell: files land in internal/minecraft.
fn download_game_files(folders: &Folders) -> Result<(), String> {
    let mc = folders.internal.join("minecraft");
    let jar = internal_client_jar(&folders.internal);
    let idx_dir = mc.join("assets/indexes");
    let obj_dir = mc.join("assets/objects");
    // One agent: cloning shares the connection pool across the object
    // workers instead of a fresh TLS handshake per file.
    let agent = ureq::Agent::new_with_defaults();
    set_progress(&format!("DOWNLOADING {MINECRAFT_VERSION}"), 0, 0);
    log_line("downloading game files 26.4.1 from Mojang CDN (first Play only)");
    let (_, manifest) = fetch_json(
        &agent,
        "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
    )?;
    let version_entry = manifest["versions"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["id"] == MINECRAFT_VERSION))
        .ok_or("26.4.1 not in manifest")?;
    let version_url = version_entry["url"].as_str().ok_or("no version url")?;
    let (version_bytes, version_json) = fetch_json(&agent, version_url)?;
    if let Some(parent) = jar.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fs::write(
            parent.join(format!("{MINECRAFT_VERSION}.json")),
            &version_bytes,
        );
    }
    let client = &version_json["downloads"]["client"];
    let client_size = client["size"].as_u64().ok_or("no client size")?;
    let asset_index = &version_json["assetIndex"];
    let index_size = asset_index["size"].as_u64().ok_or("no index size")?;
    let assets_total = asset_index["totalSize"].as_u64().unwrap_or(0);
    set_progress(
        &format!("DOWNLOADING {MINECRAFT_VERSION}"),
        0,
        client_size + index_size + assets_total,
    );
    save_streamed(
        &agent,
        client["url"].as_str().ok_or("no client url")?,
        &jar,
        client_size,
    )?;
    let index_path = idx_dir.join(ASSET_INDEX_NAME);
    save_streamed(
        &agent,
        asset_index["url"].as_str().ok_or("no index url")?,
        &index_path,
        index_size,
    )?;
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(&index_path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let objects = index["objects"].as_object().ok_or("no objects")?;
    let mut jobs: Vec<(String, PathBuf, u64)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for object in objects.values() {
        let hash = object["hash"].as_str().unwrap_or("");
        if hash.len() < 2 || !seen.insert(hash.to_string()) {
            continue;
        }
        jobs.push((
            format!(
                "https://resources.download.minecraft.net/{}/{hash}",
                &hash[..2]
            ),
            obj_dir.join(&hash[..2]).join(hash),
            object["size"].as_u64().unwrap_or(0),
        ));
    }
    log_line(&format!("downloading {} asset objects", jobs.len()));
    let jobs = std::sync::Arc::new(jobs);
    let next = std::sync::Arc::new(AtomicUsize::new(0));
    let first_err = std::sync::Arc::new(Mutex::new(None::<String>));
    std::thread::scope(|scope| {
        for _ in 0..16 {
            let agent = agent.clone();
            let jobs = jobs.clone();
            let next = next.clone();
            let first_err = first_err.clone();
            scope.spawn(move || loop {
                if first_err.lock().map(|slot| slot.is_some()).unwrap_or(true) {
                    break;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= jobs.len() {
                    break;
                }
                let (url, dest, size) = &jobs[i];
                if let Err(e) = save_streamed(&agent, url, dest, *size) {
                    if let Ok(mut slot) = first_err.lock() {
                        if slot.is_none() {
                            *slot = Some(e);
                        }
                    }
                    break;
                }
            });
        }
    });
    if let Some(e) = first_err.lock().ok().and_then(|mut slot| slot.take()) {
        return Err(e);
    }
    log_line("game files downloaded");
    Ok(())
}

fn prepare_resources(folders: &Folders) -> PathBuf {
    // A) Pre-assembled folder dropped in by hand / from the assemble job.
    let dropped = folders.input.join("resources");
    if has_manifest(&dropped) {
        log_line(&format!(
            "using pre-assembled resources at {}",
            dropped.display()
        ));
        return dropped;
    }
    // Already assembled on a previous start.
    if has_manifest(&folders.resources) {
        log_line(&format!(
            "using assembled resources at {}",
            folders.resources.display()
        ));
        return folders.resources.clone();
    }
    // B) Assemble here, without Java, from files already on the phone:
    // imported through input/, or a client jar + asset index already
    // present in internal storage from an earlier install. Imported
    // files win when both exist.
    let facts = facts_path(folders);
    let imported_jar = folders.input.join(format!("{MINECRAFT_VERSION}.jar"));
    let (client_jar, asset_index) = if imported_jar.is_file() {
        (imported_jar, find_asset_index(&folders.input))
    } else if internal_client_jar(&folders.internal).is_file() {
        (
            internal_client_jar(&folders.internal),
            internal_asset_index(&folders.internal),
        )
    } else {
        (imported_jar, find_asset_index(&folders.input))
    };
    let mut missing: Vec<String> = Vec::new();
    if !facts.is_file() {
        missing.push(facts.display().to_string());
    }
    if !client_jar.is_file() {
        missing.push(client_jar.display().to_string());
    }
    if asset_index.is_none() {
        missing.push(
            folders
                .input
                .join("assets")
                .join("indexes")
                .join(ASSET_INDEX_NAME)
                .display()
                .to_string(),
        );
    }
    if !missing.is_empty() {
        if std::env::var_os("ZALITH_REBORN_DOWNLOADED").is_none() {
            unsafe { std::env::set_var("ZALITH_REBORN_DOWNLOADED", "1") };
            match download_game_files(folders) {
                Ok(()) => return prepare_resources(folders),
                Err(e) => log_line(&format!("game file download failed: {e}")),
            }
        }
        log_line(&format!("resources missing: {}", missing.join(", ")));
        return folders.resources.clone();
    }
    let asset_index = asset_index.expect("checked above");
    // Assemble into staging and swap in, so a failure keeps any old
    // resources (docs/prepare-without-java.md: "Assemble into a staging
    // folder and swap it in").
    let staging = folders
        .internal
        .join("resources")
        .join(format!("{MINECRAFT_VERSION}.staging"));
    let _ = fs::remove_dir_all(&staging);
    log_line(&format!(
        "assembling resources from {} + {} + {} (no Java)",
        facts.display(),
        client_jar.display(),
        asset_index.display()
    ));
    let sources = horizon_prepare::facts::Sources {
        facts: &facts,
        client_jar: &client_jar,
        asset_index: &asset_index,
        assets_dir: None,
    };
    let log = |line: &str| log_line(line);
    set_progress("ASSEMBLING", 0, 1000);
    let progress = |fraction: f32| {
        set_progress("ASSEMBLING", (fraction * 1000.0) as u64, 1000);
        if (fraction * 10.0).fract() < 0.01 {
            log_line(&format!("assemble {:.0}%", fraction * 100.0));
        }
    };
    match horizon_prepare::facts::assemble(&sources, &staging, &log, &progress) {
        Ok(_) if has_manifest(&staging) => {
            let _ = fs::remove_dir_all(&folders.resources);
            match fs::rename(&staging, &folders.resources) {
                Ok(()) => {
                    log_line(&format!(
                        "resources assembled at {}",
                        folders.resources.display()
                    ));
                    folders.resources.clone()
                }
                Err(e) => {
                    log_line(&format!(
                        "assemble finished but moving {} into place failed: {e}; \
                         using the staging folder for this start",
                        staging.display()
                    ));
                    staging
                }
            }
        }
        Ok(_) => {
            log_line("assemble reported success but wrote no horizon-resources.json");
            folders.resources.clone()
        }
        Err(e) => {
            log_line(&format!(
                "assemble failed: {e}. Fix the input files (see READ-ME.txt) \
                 and reopen the app; the game will show its no-resources screen."
            ));
            let _ = fs::remove_dir_all(&staging);
            folders.resources.clone()
        }
    }
}

/// Injects the desktop launcher's arguments for patch 0002, and the
/// environment the engine's path policy reads (`HORIZON_HOME`, `HOME`,
/// `XDG_DATA_HOME`; crates/horizon-mod-package/src/selection/context.rs:9-26
/// and crates/horizon-client-render/src/logging.rs:92-101 at the pin would
/// otherwise fall back to the temp dir on Android).
fn inject_launch_environment(
    folders: &Folders,
    resources: &Path,
) -> Result<(), String> {
    let mut args: Vec<OsString> = vec![
        "--game-dir".into(),
        folders.game_dir.clone().into_os_string(),
        "--home".into(),
        folders.home.clone().into_os_string(),
        "--resources".into(),
        resources.as_os_str().to_owned(),
        "--fullscreen".into(),
    ];
    let mut joined = String::new();
    for arg in &args {
        let text = arg
            .to_str()
            .ok_or("a launch path is not valid UTF-8")?;
        if text.contains('\n') {
            return Err(format!("launch argument contains a newline: {text:?}"));
        }
        joined.push_str(text);
        joined.push('\n');
    }
    // SAFETY: set before any engine thread starts; android_main is the only
    // thread running engine entry code at this point. Edition 2024 makes set_var
    // unsafe because other threads may read the environment concurrently.
    unsafe {
        std::env::set_var(ARGS_ENV, joined);
        std::env::set_var("HORIZON_HOME", &folders.home);
        std::env::set_var("HOME", &folders.external);
        std::env::set_var("XDG_DATA_HOME", folders.internal.join(".local/share"));
        // Phone-sized worker pool: each upstream worker carries a
        // guest-sized stack. 6 -> 3 (ZalithReborn-11) -> 2: Ben
        // still dies entering a world on -18 (CPH2235, 3-4 GB
        // class phone) at 8/8 + 3 workers, so worldgen peak is cut
        // again together with the 6/5 distance migration below.
        if std::env::var_os("HORIZON_WORKER_THREADS").is_none() {
            std::env::set_var("HORIZON_WORKER_THREADS", "1");
        }
    }
    // The game folder is also the working directory, as the desktop
    // launcher runs it (Options::read set_current_dir, launch_options.rs
    // at the pin); setting it here too keeps relative paths sane before
    // that runs.
    std::env::set_current_dir(&folders.game_dir)
        .map_err(|e| format!("cannot enter game folder {}: {e}", folders.game_dir.display()))
}

/// Runs `body` on a freshly mapped guest-sized stack, on this same thread.
///
/// Switching stacks instead of spawning a thread keeps winit's event loop on
/// the `android_main` thread (android-activity documents event polling as
/// main-thread work), while still giving the engine the 152 MiB stack
/// `horizon-guest-stack` requires. `body` must not unwind across the switch;
/// the caller wraps it in `catch_unwind` inside the closure.
///
/// # Safety
/// `body` runs with a stack pointer into a mapping this function owns for
/// the whole call. It must not return through any other path, and no other
/// thread may use the mapping.
#[cfg(target_arch = "aarch64")]
unsafe fn run_on_guest_stack(body: impl FnOnce()) {
    // Map STACK_BYTES plus a guard page at the bottom (stack grows down).
    let page = 4096usize;
    let total = STACK_BYTES + page;
    // SAFETY: anonymous private mapping, checked against MAP_FAILED below.
    let base = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            total,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    if base == libc::MAP_FAILED {
        panic!(
            "cannot map the {} MiB guest stack: {}",
            total / (1024 * 1024),
            std::io::Error::last_os_error()
        );
    }
    // SAFETY: base..base+page is inside the mapping just made.
    if unsafe { libc::mprotect(base, page, libc::PROT_NONE) } != 0 {
        panic!(
            "cannot guard the guest stack: {}",
            std::io::Error::last_os_error()
        );
    }
    let top = (base as usize + total) & !0xF; // 16-byte aligned, as AAPCS64 requires.

    extern "C" fn enter(run: *mut std::ffi::c_void) {
        // SAFETY: run points at the closure reference below, which outlives
        // the call; the closure itself catches unwinds.
        let run = unsafe { &mut *run.cast::<&mut dyn FnMut()>() };
        run();
    }
    let mut body = Some(body);
    let mut run = move || {
        if let Some(body) = body.take() {
            body();
        }
    };
    let mut run_ref: &mut dyn FnMut() = &mut run;
    // SAFETY: saves the callee-saved registers it uses (x19-x21, x30) on the
    // original stack, switches sp to the mapped stack, calls enter with the
    // closure pointer in x0, then restores sp and the saved registers.
    // top/enter ride in callee-saved x20/x21 so setting sp cannot clobber
    // the x0 argument.
    unsafe {
        std::arch::asm!(
            "stp x19, x20, [sp, #-32]!",
            "stp x21, x30, [sp, #16]",
            "mov x19, sp",
            "mov sp, x20",
            "blr x21",
            "mov sp, x19",
            "ldp x21, x30, [sp, #16]",
            "ldp x19, x20, [sp], #32",
            in("x20") top,
            in("x21") enter as extern "C" fn(*mut std::ffi::c_void),
            in("x0") std::ptr::from_mut(&mut run_ref).cast::<std::ffi::c_void>(),
            clobber_abi("C"),
        );
    }
    // SAFETY: the mapping is no longer in use; body has returned.
    unsafe {
        libc::munmap(base, total);
    }
}

#[cfg(not(target_arch = "aarch64"))]
unsafe fn run_on_guest_stack(body: impl FnOnce()) {
    // The target is arm64 only. Other ABIs run on the
    // caller's stack and will likely fail the engine's stack check loudly
    // instead of silently corrupting memory.
    log_line("warning: no guest-stack switch for this CPU architecture");
    body();
}


// ------------------------------------------------- original controls input
// The original Zalith ControlLayout/Touchpad overlay (HorizonActivity
// glue) sends input through CallbackBridge's native methods, exactly
// as it did to the Java runtime. Those symbols live here now and feed
// the engine input queue (patch 0002/0004); nothing about the
// controls' appearance, layout or defaults changes.
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendKey(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    key: i32,
    _scancode: i32,
    pressed: i32,
    _mods: i32,
) {
    horizon_client::entry::push_android_input(
        horizon_client::entry::AndroidInput::Key { glfw: key, pressed: pressed != 0 },
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendMouseButton(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    button: i32,
    pressed: i32,
    _mods: i32,
) {
    horizon_client::entry::push_android_input(
        horizon_client::entry::AndroidInput::MouseButton { button, pressed: pressed != 0 },
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendCursorPos(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    x: f32,
    y: f32,
) {
    horizon_client::entry::push_android_input(
        horizon_client::entry::AndroidInput::Cursor { x: f64::from(x), y: f64::from(y) },
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendScroll(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    x: f64,
    y: f64,
) {
    horizon_client::entry::push_android_input(
        horizon_client::entry::AndroidInput::Scroll { x, y },
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendChar(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    _ch: u16,
) -> u8 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendCharMods(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    _ch: u16,
    _mods: i32,
) -> u8 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendScreenSize(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    _width: i32,
    _height: i32,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSetWindowAttrib(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    _attrib: i32,
    _value: i32,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSetCursorShape(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    _shape: i32,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSetUseInputStackQueue(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    _use_queue: u8,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeCreateGamepadAxisBuffer(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) -> *mut std::ffi::c_void {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_nativeCreateGamepadButtonBuffer(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) -> *mut std::ffi::c_void {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_org_lwjgl_glfw_CallbackBridge_getCurrentFps(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) -> i32 {
    0
}

// ---------------------------------------------------------- crash signal
// A native crash (SIGSEGV/SIGABRT/SIGBUS) leaves no panic file; write
// the signal number to crash-reports/ before dying so the next phone
// test distinguishes a native crash from an LMK/OOM kill (which
// leaves neither panic nor signal file).
static SIGNAL_CRASH_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

extern "C" fn on_crash_signal(signal: i32) {
    if let Ok(slot) = SIGNAL_CRASH_PATH.try_lock()
        && let Some(path) = slot.as_ref()
        && let Ok(c_path) = CString::new(path.as_os_str().as_encoded_bytes())
    {
        unsafe {
            let fd = libc::open(
                c_path.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
                0o644,
            );
            if fd >= 0 {
                let text = format!("native crash signal {signal}\n");
                libc::write(fd, text.as_ptr().cast(), text.len());
                libc::close(fd);
            }
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
    unsafe { libc::_exit(128 + signal) }
}

fn install_signal_handler(folders: &Folders) {
    if let Ok(mut slot) = SIGNAL_CRASH_PATH.lock() {
        *slot = Some(
            folders
                .external
                .join("crash-reports")
                .join(format!("signal-{}.txt", unix_seconds())),
        );
    }
    unsafe {
        libc::signal(libc::SIGSEGV, on_crash_signal as usize);
        libc::signal(libc::SIGABRT, on_crash_signal as usize);
        libc::signal(libc::SIGBUS, on_crash_signal as usize);
    }
}

fn recreate_activity(app: &AndroidApp) {
    // Activity.recreate() via JNI (jni crate, porting glue only).
    let vm = match unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) } {
        Ok(vm) => vm,
        Err(e) => {
            log_line(&format!("recreate: no JavaVM: {e}"));
            return;
        }
    };
    let mut env = match vm.attach_current_thread() {
        Ok(env) => env,
        Err(e) => {
            log_line(&format!("recreate: attach failed: {e}"));
            return;
        }
    };
    let activity = unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr().cast()) };
    if let Err(e) = env.call_method(&activity, "recreate", "()V", &[]) {
        log_line(&format!("recreate call failed: {e}"));
        let _ = env.exception_clear();
    }
}

/// NativeActivity entry point. The `android_main` symbol and signature are
/// the android-activity glue contract winit 0.30 re-exports
/// (`winit::platform::android::activity::AndroidApp`); the manifest names
/// this library via `android.app.lib_name`.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let folders = match Folders::resolve(&app) {
        Ok(folders) => folders,
        Err(e) => {
            eprintln!("Zalith Reborn Horizon: {e}");
            std::process::exit(1);
        }
    };
    install_log_and_panic_hook(&folders);
    install_signal_handler(&folders);
    if let Ok(mut slot) = PROGRESS_FILE.lock() {
        *slot = Some(folders.internal.join("progress.txt"));
    }
    // First-run phone defaults only (never overwrite the player's
    // own options): desktop 12/12 chunk distances are heavy for a
    // phone at worldgen. Seed is Horizon upstream's own
    // FullPerformance first-launch preset distances (render 6,
    // simulation 5, graphics_preset.rs at the pin); still
    // changeable in the original menu afterwards.
    let options_path = folders.game_dir.join("options.txt");
    if !options_path.is_file() {
        let _ = fs::write(&options_path, "renderDistance:4\nsimulationDistance:4\n");
        let _ = fs::write(folders.game_dir.join(".phone-defaults-v4"), "4/4\n");
    } else if !folders.game_dir.join(".phone-defaults-v4").is_file() {
        // One-time migration v3: Ben still crashes entering a world
        // on ZalithReborn-18, which already clamped to 8/8 (v2
        // marker) with 3 workers on his CPH2235. Clamp only values
        // above 6/5 once; after the marker exists the player's own
        // settings in the original menu are respected untouched.
        // NOTE: latestcrash_33 he sent is NOT this crash -- it is
        // the 2026-12-31 11:56 -14 display-metrics crash, fixed in
        // -15; no horizon.log/signal file for the world crash has
        // been supplied, so this is a load cut, not a proven root
        // cause. Signal/panic files in crash-reports/ distinguish
        // native crash vs LMK kill on the next test.
        if let Ok(text) = fs::read_to_string(&options_path) {
            let clamped: Vec<String> = text
                .lines()
                .map(|line| {
                    for (key, max) in [("renderDistance:", 4), ("simulationDistance:", 4)] {
                        if let Some(value) = line.strip_prefix(key)
                            && value.trim().parse::<i64>().unwrap_or(0) > max
                        {
                            return format!("{key}{max}");
                        }
                    }
                    line.to_string()
                })
                .collect();
            let _ = fs::write(&options_path, clamped.join("\n") + "\n");
        }
        let _ = fs::write(folders.game_dir.join(".phone-defaults-v4"), "4/4\n");
    }
    write_input_readme(&folders);
    log_line(&format!(
        "starting Zalith Reborn Horizon: Horizon {MINECRAFT_VERSION} nightly {HORIZON_PIN}, \
         internal={}, external={} (shared={}), game={}, home={}",
        folders.internal.display(),
        folders.external.display(),
        folders.external_shared,
        folders.game_dir.display(),
        folders.home.display()
    ));
    if !folders.external_note.is_empty() {
        log_line(&folders.external_note);
    }
    // Play goes straight to Horizon: extract bundled facts, prepare
    // resources from files already on the phone, boot the game.
    let _facts_present = ensure_bundled_facts(&app, &folders);
    // First Play downloads its data with visible progress, like ZaRust;
    // later starts reuse assembled resources and boot straight in.
    let resources_ready = has_manifest(&folders.input.join("resources"))
        || has_manifest(&folders.resources);
    static RECREATED_AFTER_DOWNLOAD: AtomicBool = AtomicBool::new(false);
    let mut progress_screen = if resources_ready {
        None
    } else {
        set_progress(&format!("DOWNLOADING {MINECRAFT_VERSION}"), 0, 0);
        Some(spawn_progress_screen(app.clone()))
    };
    // The Java main thread blocks in onStart/onNativeWindowCreated
    // until android_main polls events; without polling, the overlay
    // progress never draws and the screen stays black during the
    // first download. Poll while a worker prepares resources, then
    // recreate the activity once so winit receives fresh
    // Resume/InitWindow events it can consume itself.
    let resources = if !resources_ready
        && !RECREATED_AFTER_DOWNLOAD.swap(true, Ordering::Relaxed)
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let worker_folders = Folders {
            internal: folders.internal.clone(),
            external: folders.external.clone(),
            external_shared: folders.external_shared,
            external_note: folders.external_note.clone(),
            game_dir: folders.game_dir.clone(),
            home: folders.home.clone(),
            input: folders.input.clone(),
            resources: folders.resources.clone(),
        };
        std::thread::spawn(move || {
            let _ = tx.send(prepare_resources(&worker_folders));
        });
        use winit::platform::android::activity::{InputStatus, PollEvent};
        let prepared = loop {
            match rx.try_recv() {
                Ok(resources) => break resources,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    app.poll_events(
                        Some(std::time::Duration::from_millis(50)),
                        |event| {
                            if let PollEvent::Main(main_event) = event {
                                log_line(&format!("download poll main event: {main_event:?}"));
                            }
                        },
                    );
                    if let Ok(mut iter) = app.input_events_iter() {
                        while iter.next(|_event| InputStatus::Handled) {}
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    break folders.resources.clone();
                }
            }
        };
        if let Some(handle) = progress_screen.take() {
            stop_progress_screen(handle);
        }
        if let Ok(slot) = PROGRESS_FILE.lock()
            && let Some(path) = slot.as_ref()
        {
            let _ = fs::write(path, "DONE\n100\n");
        }
        if has_manifest(&prepared) {
            log_line("download finished; recreating activity for a fresh game window");
            recreate_activity(&app);
            return;
        }
        prepared
    } else {
        prepare_resources(&folders)
    };
    if let Some(handle) = progress_screen {
        stop_progress_screen(handle);
    }
    if let Ok(slot) = PROGRESS_FILE.lock()
        && let Some(path) = slot.as_ref()
    {
        let _ = fs::write(path, "DONE\n100\n");
    }
    if let Err(e) = inject_launch_environment(&folders, &resources) {
        log_line(&format!("cannot inject launch arguments: {e}"));
        std::process::exit(1);
    }
    // Patch 0002: every EventLoop the engine builds takes this app.
    horizon_client::entry::set_android_app(app);

    // The panic payload is carried OUT of the guest stack in a slot and
    // resumed only after the stack switch has returned normally:
    // resume_unwind inside would unwind across the asm block and the
    // extern "C" enter shim, which is undefined behaviour (audit
    // 2026-12-27, COMPILE-AUDIT.md).
    let mut panic_payload: Option<Box<dyn std::any::Any + Send>> = None;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: see run_on_guest_stack. The closure catches its own
        // unwinds so nothing unwinds across the stack switch.
        unsafe {
            run_on_guest_stack(|| {
                let inner = std::panic::catch_unwind(|| {
                    // Same identity marker the desktop executables retain
                    // (crates/horizon-game/src/main.rs at the pin).
                    static GAME_IDENTITY: [u8; horizon_game::GAME_IDENTITY.len()] =
                        horizon_game::GAME_IDENTITY;
                    std::hint::black_box(&GAME_IDENTITY);
                    horizon_game::main();
                });
                if let Err(payload) = inner {
                    log_line("the game panicked; see crash-reports/ and logs/latest.log");
                    panic_payload = Some(payload);
                }
            });
        }
    }));
    let result = match (result, panic_payload) {
        (Ok(()), Some(payload)) => Err(payload),
        (other, _) => other,
    };
    match result {
        Ok(()) => {
            log_line("the game returned; ending the process so the next open starts fresh");
            std::process::exit(0);
        }
        Err(_) => {
            log_line("the game panicked out of android_main; ending the process");
            std::process::exit(1);
        }
    }
}
