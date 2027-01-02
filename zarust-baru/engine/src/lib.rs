//! ZaRust Baru engine entry.
//!
//! Host: Zalith Launcher 2 original (2.9.3). Play in the host starts
//! this NativeActivity, and `android_main` boots the Horizon desktop
//! engine ported here directly from upstream (Minecraft 26.4.1, pin
//! `0632bb989214233e82dcd837950a521c15d97d02`, nightly 2027-01-01)
//! plus the registered Android patches in `engine/patches/`.
//! No invented UI or flow in this library: no menu, account page or
//! download screen of our own. While game data is fetched the host's
//! original game window shows, fullscreen; after that the engine's
//! own original Mojang loading screen takes over. Download progress
//! is recorded in the log only.
//!
//! Boot order:
//! 1. Resolve folders: big data in internal app storage; user folder
//!    `/storage/emulated/0/ZaRust/`, falling back to the app-specific
//!    external folder when Android refuses it.
//! 2. Open the engine log (`logs/zarust-baru.log`) + panic hook,
//!    apply fullscreen (immersive system bars, cutout) via JNI.
//! 3. Extract the bundled Horizon facts archive
//!    (`assets/horizon-facts-26.4.1.zip`) from the APK.
//! 4. Prepare resources, prepared-first: already-assembled resources
//!    are reused; otherwise the game files the host launcher already
//!    prepared in its `.minecraft` folder are assembled Java-free;
//!    only when those are missing or incomplete do the pinned game
//!    files download from Mojang's official CDN (streamed, resumable
//!    `.part` + HTTP Range) into internal storage and assemble.
//! 5. Inject launch arguments (`--game-dir`, `--home`, `--resources`,
//!    `--fullscreen`) via `ZARUST_BARU_ARGS` (patch 0002 reads it),
//!    register the AndroidApp (patch 0002), run
//!    `horizon_game::main()` on a guest-sized stack, then end the
//!    process (one winit event loop per process; next Play starts a
//!    fresh process).
#![forbid(unsafe_op_in_unsafe_fn)]

use std::ffi::{CString, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use winit::platform::android::activity::AndroidApp;


/// The Horizon desktop pin this engine entry boots (nightly
/// 2027-01-01). Keep in sync with the workflow's `HORIZON_PIN` and
/// `tools/apply-patches.sh`; the facts archive name derives from the
/// Minecraft version below.
const HORIZON_PIN: &str = "0632bb989214233e82dcd837950a521c15d97d02";
const MINECRAFT_VERSION: &str = "26.4.1";
/// Asset index id for 26.4.1: the version JSON names assets "36",
/// so the file is `assets/indexes/36.json`.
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
const ARGS_ENV: &str = "ZARUST_BARU_ARGS";

static ENGINE_LOG: Mutex<Option<File>> = Mutex::new(None);
static CRASH_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn log_line(message: &str) {
    // stderr goes to logcat on Android; the file is the one to send back.
    eprintln!("zarust-baru: {message}");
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

/// Shared external folder: logs, resource packs and `.hmod` files
/// live here where a file manager reaches them, while the big
/// downloaded/assembled data stays in internal app storage (small
/// external folder, big internal data).
const SHARED_EXTERNAL: &str = "/storage/emulated/0/ZaRust";

/// The folders this engine entry owns.
///
/// - `external` (`/storage/emulated/0/ZaRust` when Android
///   allows it): `logs/`, `crash-reports/`, `resourcepacks/`,
///   `hmods/`, `config/`. This is also the engine `--home`, so its
///   own `logs/latest.log` and `crash-reports/` land in the same
///   place.
struct Folders {
    internal: PathBuf,
    /// User-facing root: shared `ZaRust` or the fallback.
    external: PathBuf,
    /// True when `external` is the shared path, false on fallback.
    external_shared: bool,
    /// Why the fallback was taken (empty when shared worked).
    external_note: String,
    game_dir: PathBuf,
    home: PathBuf,
    resources: PathBuf,
    /// Candidate `.minecraft` folders the host launcher may already
    /// have prepared (client jar + asset index + objects), in probe
    /// order. Prepared files there win over any download.
    launcher_minecraft_dirs: Vec<PathBuf>,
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
        "config",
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
        let external_data = app.external_data_path();
        let shared = PathBuf::from(SHARED_EXTERNAL);
        let (external, external_shared, external_note) = match prepare_external(&shared) {
            Ok(()) => (shared, true, String::new()),
            Err(shared_err) => {
                // Fallback: same ZaRust shape inside the
                // app-specific external folder, which needs no
                // permission; internal storage is the last resort.
                let base = external_data.clone().unwrap_or_else(|| internal.clone());
                let fallback = base.join("ZaRust");
                prepare_external(&fallback).map_err(|fallback_err| {
                    format!(
                        "shared folder refused ({shared_err}) and fallback {}                          also failed: {fallback_err}",
                        fallback.display()
                    )
                })?;
                let note = format!(
                    "shared folder {SHARED_EXTERNAL} is not writable yet                      ({shared_err}); using {} instead. Grant ZaRust all-files access in Android Settings > Apps > ZaRust > Permissions to use the shared folder.",
                    fallback.display()
                );
                (fallback, false, note)
            }
        };
        // Prepared-first probe order for the host launcher's
        // `.minecraft`: an explicit host-provided folder wins, then
        // the shared user folder, then the app-private locations a
        // launcher keeps its game files in. Duplicates are dropped.
        let mut launcher_minecraft_dirs: Vec<PathBuf> = Vec::new();
        let mut push_candidate = |dir: PathBuf| {
            if !launcher_minecraft_dirs.contains(&dir) {
                launcher_minecraft_dirs.push(dir);
            }
        };
        if let Some(dir) = std::env::var_os("ZARUST_BARU_MINECRAFT_DIR") {
            if !dir.is_empty() {
                push_candidate(PathBuf::from(dir));
            }
        }
        push_candidate(external.join(".minecraft"));
        push_candidate(internal.join(".minecraft"));
        if let Some(base) = &external_data {
            push_candidate(base.join(".minecraft"));
            push_candidate(base.join("ZaRust").join(".minecraft"));
        }
        let folders = Self {
            game_dir: internal.join("game"),
            home: external.clone(),
            resources: internal.join("resources").join(MINECRAFT_VERSION),
            internal,
            external,
            external_shared,
            external_note,
            launcher_minecraft_dirs,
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
                    "zarust-baru: {} -> {}",
                    link.display(),
                    target.display()
                ),
                Err(e) => eprintln!(
                    "zarust-baru: cannot link {} -> {}: {e};                      the engine will use its internal {link_name} folder",
                    link.display(),
                    target.display()
                ),
            }
        }
    }
}

fn install_log_and_panic_hook(folders: &Folders) {
    let log_path = folders.external.join("logs").join("zarust-baru.log");
    match OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(file) => {
            if let Ok(mut slot) = ENGINE_LOG.lock() {
                *slot = Some(file);
            }
        }
        Err(e) => eprintln!("zarust-baru: cannot open {}: {e}", log_path.display()),
    }
    if let Ok(mut slot) = CRASH_DIR.lock() {
        *slot = Some(folders.external.join("crash-reports"));
    }
    // Chain the previous hook so the panic still reaches logcat, and write a
    // file that can be sent back. The engine installs its own crash
    // reporting later; this hook only covers the engine entry and
    // anything before that.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let text = format!(
            "ZaRust Baru {MINECRAFT_VERSION} horizon {HORIZON_PIN}\n{info}\n{backtrace}\n"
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


/// Where the bundled facts archive lands in internal storage.
fn bundled_facts_path(folders: &Folders) -> PathBuf {
    folders
        .internal
        .join("facts")
        .join(format!("horizon-facts-{MINECRAFT_VERSION}.zip"))
}

/// The facts archive assemble uses: the APK-bundled copy extracted
/// to internal storage. No manual import route.
fn facts_path(folders: &Folders) -> PathBuf {
    bundled_facts_path(folders)
}

/// Extracts `assets/horizon-facts-<version>.zip` from the APK into
/// internal storage (once; later starts reuse it). Returns true when
/// the bundled facts archive is present afterwards.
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
            "no bundled facts asset {asset_name} in this APK build"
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
            log_line("bundled facts asset was empty");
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


/// Client jar destination in internal storage (standard
/// versions/<version>/<version>.jar layout under `minecraft/`).
fn internal_client_jar(internal: &Path) -> PathBuf {
    internal
        .join("minecraft")
        .join("versions")
        .join(MINECRAFT_VERSION)
        .join(format!("{MINECRAFT_VERSION}.jar"))
}

/// Client jar already present in a `.minecraft`-shaped folder, if
/// any: the standard `versions/26.4.1/26.4.1.jar` first, then any
/// `versions/<name>/26.4.1.jar` a launcher profile may have used.
fn client_jar_in(minecraft_dir: &Path) -> Option<PathBuf> {
    let standard = minecraft_dir
        .join("versions")
        .join(MINECRAFT_VERSION)
        .join(format!("{MINECRAFT_VERSION}.jar"));
    if standard.is_file() {
        return Some(standard);
    }
    let mut found: Vec<PathBuf> = fs::read_dir(minecraft_dir.join("versions"))
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path().join(format!("{MINECRAFT_VERSION}.jar")))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Asset index already present in a `.minecraft`-shaped folder, if
/// any: `assets/indexes/36.json` for 26.4.1, or the single index
/// JSON present when it is the only one.
fn asset_index_in(minecraft_dir: &Path) -> Option<PathBuf> {
    let indexes = minecraft_dir.join("assets").join("indexes");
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

/// Asset index already present in internal storage, if any.
fn internal_asset_index(internal: &Path) -> Option<PathBuf> {
    asset_index_in(&internal.join("minecraft"))
}

/// Makes sure prepared resources exist and returns the folder to pass as
/// `--resources`. Never fails the boot: with nothing usable it returns the
/// internal resources path anyway and lets the engine show its own
/// no-resources screen, after logging exactly what is missing.


// Download accounting for the log only. No progress UI is drawn
// and none is invented: the host's original game window shows
// fullscreen during a fallback download, then the engine's own
// original Mojang loading screen.
static DOWNLOADED_BYTES: AtomicU64 = AtomicU64::new(0);
static DOWNLOAD_TOTAL: AtomicU64 = AtomicU64::new(0);
static DOWNLOAD_LOGGED_PERCENT: AtomicU64 = AtomicU64::new(u64::MAX);

fn set_download_total(total: u64) {
    DOWNLOAD_TOTAL.store(total, Ordering::Relaxed);
    DOWNLOADED_BYTES.store(0, Ordering::Relaxed);
    DOWNLOAD_LOGGED_PERCENT.store(u64::MAX, Ordering::Relaxed);
}

fn add_downloaded(bytes: u64) {
    let done = DOWNLOADED_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes;
    let total = DOWNLOAD_TOTAL.load(Ordering::Relaxed);
    if total > 0 {
        let percent = done.saturating_mul(100) / total;
        let logged = DOWNLOAD_LOGGED_PERCENT.load(Ordering::Relaxed);
        if percent >= logged.saturating_add(5) || logged == u64::MAX {
            DOWNLOAD_LOGGED_PERCENT.store(percent, Ordering::Relaxed);
            log_line(&format!("game data download {percent}% ({done}/{total} bytes)"));
        }
    }
}

fn sub_downloaded(bytes: u64) {
    DOWNLOADED_BYTES.fetch_sub(bytes, Ordering::Relaxed);
}

/// Streams one file to `dest` (never into memory whole), verifying
/// the exact size Mojang's JSON names, retrying transient failures.
/// Already-complete files are kept and partial `.part` files resume
/// with an HTTP Range request, so an interrupted download continues
/// where it stopped instead of starting over.
fn save_streamed(
    agent: &ureq::Agent,
    url: &str,
    dest: &Path,
    size: u64,
) -> Result<(), String> {
    if dest.is_file() && fs::metadata(dest).map(|m| m.len()).unwrap_or(0) == size {
        add_downloaded(size);
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("part");
    let mut counted: u64 = 0;
    let mut last_err = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(600 * attempt));
        }
        let resume_from = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        let resume_from = if resume_from < size { resume_from } else { 0 };
        if counted < resume_from {
            add_downloaded(resume_from - counted);
            counted = resume_from;
        }
        let attempt_bytes = AtomicU64::new(0);
        let result = (|| -> Result<(), String> {
            let mut request = agent
                .get(url)
                .header("User-Agent", "ZaRust-Baru/26.4.1");
            if resume_from > 0 {
                request = request.header("Range", &format!("bytes={resume_from}-"));
            }
            let mut response = request.call().map_err(|e| e.to_string())?;
            let status = response.status().as_u16();
            let appending = resume_from > 0 && status == 206;
            if resume_from > 0 && !appending {
                // Server ignored the Range request: restart this file.
                sub_downloaded(counted);
                counted = 0;
            }
            // as_reader() is unlimited; read_to_vec() caps at 10 MiB
            // and the 42.6 MB client jar would die on that cap.
            let mut reader = response.body_mut().as_reader();
            let mut out = if appending {
                OpenOptions::new()
                    .append(true)
                    .open(&tmp)
                    .map_err(|e| e.to_string())?
            } else {
                File::create(&tmp).map_err(|e| e.to_string())?
            };
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                attempt_bytes.fetch_add(n as u64, Ordering::Relaxed);
                add_downloaded(n as u64);
            }
            out.flush().map_err(|e| e.to_string())?;
            let written = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
            if written != size {
                return Err(format!("size {written} != {size} for {url}"));
            }
            fs::rename(&tmp, dest).map_err(|e| e.to_string())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                // Keep the .part file: the next attempt (or the next
                // Play) resumes from its length. Downloaded-byte
                // accounting already includes those bytes.
                counted += attempt_bytes.load(Ordering::Relaxed);
                last_err = e;
            }
        }
    }
    Err(format!("{url}: {last_err}"))
}

fn fetch_json(agent: &ureq::Agent, url: &str) -> Result<(Vec<u8>, serde_json::Value), String> {
    let mut response = agent
        .get(url)
        .header("User-Agent", "ZaRust-Baru/26.4.1")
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
/// internal storage (same hosts the official launcher uses), so
/// first Play downloads its data, then assembles and opens the
/// game. Files land in internal/minecraft.
fn download_game_files(folders: &Folders) -> Result<(), String> {
    let mc = folders.internal.join("minecraft");
    let jar = internal_client_jar(&folders.internal);
    let idx_dir = mc.join("assets/indexes");
    let obj_dir = mc.join("assets/objects");
    // One agent: cloning shares the connection pool across the object
    // workers instead of a fresh TLS handshake per file.
    let agent = ureq::Agent::new_with_defaults();
    log_line("downloading game files 26.4.1 from Mojang CDN (fallback)");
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
    set_download_total(client_size + index_size + assets_total);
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

/// Assembles prepared resources Java-free from one source set
/// (bundled facts + client jar + asset index, with the asset objects
/// beside the index) into staging and swaps it in, so a failure
/// keeps any old resources. Returns the folder to boot with, or
/// `None` when this source set could not assemble.
fn assemble_from(
    folders: &Folders,
    facts: &Path,
    client_jar: &Path,
    asset_index: &Path,
    origin: &str,
) -> Option<PathBuf> {
    let staging = folders
        .internal
        .join("resources")
        .join(format!("{MINECRAFT_VERSION}.staging"));
    let _ = fs::remove_dir_all(&staging);
    log_line(&format!(
        "assembling resources from {origin}: {} + {} + {} (no Java)",
        facts.display(),
        client_jar.display(),
        asset_index.display()
    ));
    let sources = horizon_prepare::facts::Sources {
        facts,
        client_jar,
        asset_index,
        assets_dir: None,
    };
    let log = |line: &str| log_line(line);
    let progress = |fraction: f32| {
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
                    Some(folders.resources.clone())
                }
                Err(e) => {
                    log_line(&format!(
                        "assemble finished but moving {} into place failed: {e}; \
                         using the staging folder for this start",
                        staging.display()
                    ));
                    Some(staging)
                }
            }
        }
        Ok(_) => {
            log_line("assemble reported success but wrote no horizon-resources.json");
            let _ = fs::remove_dir_all(&staging);
            None
        }
        Err(e) => {
            log_line(&format!("assemble from {origin} failed: {e}"));
            let _ = fs::remove_dir_all(&staging);
            None
        }
    }
}

fn prepare_resources(folders: &Folders) -> PathBuf {
    // Already assembled on a previous start: reuse as-is.
    if has_manifest(&folders.resources) {
        log_line(&format!(
            "using assembled resources at {}",
            folders.resources.display()
        ));
        return folders.resources.clone();
    }
    let facts = facts_path(folders);
    if !facts.is_file() {
        log_line(&format!(
            "resources missing: bundled facts {}",
            facts.display()
        ));
        return folders.resources.clone();
    }
    // Prepared-first: game files the host launcher already prepared
    // in its `.minecraft` folder assemble directly, no download.
    for dir in &folders.launcher_minecraft_dirs {
        if let (Some(client_jar), Some(asset_index)) =
            (client_jar_in(dir), asset_index_in(dir))
        {
            log_line(&format!(
                "using prepared game files from launcher folder {}",
                dir.display()
            ));
            if let Some(resources) = assemble_from(
                folders,
                &facts,
                &client_jar,
                &asset_index,
                "launcher .minecraft",
            ) {
                return resources;
            }
            log_line(
                "prepared launcher files did not assemble; trying the next source",
            );
        }
    }
    // Game files already in internal storage from an earlier
    // fallback download.
    let client_jar = internal_client_jar(&folders.internal);
    if client_jar.is_file() {
        if let Some(asset_index) = internal_asset_index(&folders.internal) {
            if let Some(resources) = assemble_from(
                folders,
                &facts,
                &client_jar,
                &asset_index,
                "internal storage",
            ) {
                return resources;
            }
        }
    }
    // Last resort: download the pinned game files from Mojang's
    // official CDN (resumable; complete files and partial `.part`
    // files from an interrupted download are kept), then assemble.
    match download_game_files(folders) {
        Ok(()) => {}
        Err(e) => {
            log_line(&format!("game file download failed: {e}"));
            return folders.resources.clone();
        }
    }
    match internal_asset_index(&folders.internal) {
        Some(asset_index) if client_jar.is_file() => assemble_from(
            folders,
            &facts,
            &client_jar,
            &asset_index,
            "downloaded game files",
        )
        .unwrap_or_else(|| folders.resources.clone()),
        _ => {
            log_line("resources missing after download: client jar or asset index");
            folders.resources.clone()
        }
    }
}

/// Injects the desktop launcher's arguments for patch 0002, and the
/// environment the engine's path policy reads (`HORIZON_HOME`,
/// `HOME`, `XDG_DATA_HOME`; without them upstream path/logging code
/// would fall back to the temp dir on Android).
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
        // guest-sized stack, so the desktop default is cut for
        // phone memory at worldgen.
        if std::env::var_os("HORIZON_WORKER_THREADS").is_none() {
            std::env::set_var("HORIZON_WORKER_THREADS", "2");
        }
    }
    // The game folder is also the working directory, as the desktop
    // launcher runs it; setting it here too keeps relative paths
    // sane before that runs.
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
// The host Zalith Launcher 2 original touch controls send input
// through CallbackBridge's native methods (that class is part of
// the host). Those JNI symbols live here unchanged and feed the
// engine input queue (patch 0005); nothing about the controls'
// appearance, layout or defaults changes.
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

/// Game fullscreen for this NativeActivity window, via JNI: decor
/// fits system windows off, status+navigation bars hidden with
/// transient-swipe behaviour, layout into the display cutout, keep
/// screen on. The same window behaviour the host game activity
/// applies; no invented UI.
fn apply_game_fullscreen(app: &AndroidApp) {
    let vm = match unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) } {
        Ok(vm) => vm,
        Err(e) => {
            log_line(&format!("fullscreen: no JavaVM: {e}"));
            return;
        }
    };
    let mut env = match vm.attach_current_thread() {
        Ok(env) => env,
        Err(e) => {
            log_line(&format!("fullscreen: attach failed: {e}"));
            return;
        }
    };
    let activity = unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr().cast()) };
    let result = (|| -> Result<(), jni::errors::Error> {
        let window = env
            .call_method(&activity, "getWindow", "()Landroid/view/Window;", &[])?
            .l()?;
        // WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON = 128,
        // FLAG_FULLSCREEN = 1024.
        env.call_method(&window, "addFlags", "(I)V", &[(128 | 1024).into()])?;
        env.call_method(&window, "setDecorFitsSystemWindows", "(Z)V", &[false.into()])?;
        // Layout into the notch: LayoutParams.layoutInDisplayCutoutMode
        // = LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS (3).
        let attrs = env
            .call_method(
                &window,
                "getAttributes",
                "()Landroid/view/WindowManager$LayoutParams;",
                &[],
            )?
            .l()?;
        env.set_field(&attrs, "layoutInDisplayCutoutMode", "I", 3.into())?;
        env.call_method(
            &window,
            "setAttributes",
            "(Landroid/view/WindowManager$LayoutParams;)V",
            &[(&attrs).into()],
        )?;
        let controller = env
            .call_method(
                &window,
                "getInsetsController",
                "()Landroid/view/WindowInsetsController;",
                &[],
            )?
            .l()?;
        if !controller.is_null() {
            // BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE = 2;
            // WindowInsets.Type.systemBars() mask = 7.
            env.call_method(
                &controller,
                "setSystemBarsBehavior",
                "(I)V",
                &[2.into()],
            )?;
            env.call_method(&controller, "hide", "(I)V", &[7.into()])?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        log_line(&format!("fullscreen apply failed: {e}"));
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
            eprintln!("zarust-baru: {e}");
            std::process::exit(1);
        }
    };
    install_log_and_panic_hook(&folders);
    install_signal_handler(&folders);
    apply_game_fullscreen(&app);
    // First-run phone defaults only (never overwrite the player's
    // own options): desktop 12/12 chunk distances are heavy for a
    // phone at worldgen. Seed is Horizon upstream's own
    // FullPerformance first-launch preset distances (render 6,
    // simulation 5, graphics_preset.rs at the pin); still
    // changeable in the original menu afterwards.
    let options_path = folders.game_dir.join("options.txt");
    if !options_path.is_file() {
        let _ = fs::write(&options_path, "renderDistance:6\nsimulationDistance:5\n");
        let _ = fs::write(folders.game_dir.join(".phone-defaults-v1"), "6/5\n");
    } else if !folders.game_dir.join(".phone-defaults-v1").is_file() {
        // One-time migration: clamp only values above 6/5 once;
        // after the marker exists the player's own settings in the
        // original menu are respected untouched.
        if let Ok(text) = fs::read_to_string(&options_path) {
            let clamped: Vec<String> = text
                .lines()
                .map(|line| {
                    for (key, max) in [("renderDistance:", 6), ("simulationDistance:", 5)] {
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
        let _ = fs::write(folders.game_dir.join(".phone-defaults-v1"), "6/5\n");
    }
    log_line(&format!(
        "starting ZaRust Baru: Horizon {MINECRAFT_VERSION} pin {HORIZON_PIN}, \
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
    // Play goes straight to the engine: extract bundled facts,
    // prepare resources (prepared-first from the launcher
    // `.minecraft`, official Mojang download only as fallback),
    // boot the game.
    let _facts_present = ensure_bundled_facts(&app, &folders);
    let resources = prepare_resources(&folders);
    apply_game_fullscreen(&app);
    if let Err(e) = inject_launch_environment(&folders, &resources) {
        log_line(&format!("cannot inject launch arguments: {e}"));
        std::process::exit(1);
    }
    // Patch 0002: every EventLoop the engine builds takes this app.
    horizon_client::entry::set_android_app(app);

    // The panic payload is carried OUT of the guest stack in a slot
    // and resumed only after the stack switch has returned
    // normally: resume_unwind inside would unwind across the asm
    // block and the extern "C" enter shim, which is undefined
    // behaviour.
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
