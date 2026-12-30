//! Minecraft — Android shell + launcher menu, written from scratch.
//!
//! Hosts the pinned official Horizon nightly (26.4.1, commit
//! `fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6`) inside Android's built-in
//! `NativeActivity` (`hasCode="false"`, see `AndroidManifest.xml`). There is
//! no Java or Kotlin in this app; the only entry point is [`android_main`].
//!
//! What this shell does, in order:
//! 1. Resolves the app folders: big downloaded/assembled data stays in
//!    internal app storage; the small user-facing folder is
//!    `/storage/emulated/0/games/com.movtery.zalithlauncher` (logs, crash-reports,
//!    resourcepacks, hmods, input), falling back to the app-specific
//!    external folder when Android refuses the shared path.
//! 2. Opens the shell log + panic hook so a failed boot is never a silent
//!    black screen (PRD section 8).
//! 3. Extracts the Horizon facts archive bundled inside the APK
//!    (`assets/horizon-facts-26.4.1.zip`, computed tables only, generated
//!    by Ben's CI) into internal storage. The player never handles it;
//!    an `input/` copy is only a test fallback.
//! 4. Runs the launcher menu (`src/menu.rs`) before the game. First run
//!    is install -> login -> automatic Mojang download -> assemble ->
//!    game, with no manual package step; after that it is the full menu:
//!    home, nightly version, accounts, settings, control layouts, files,
//!    downloads and the own on-screen keyboard. Play returns here.
//! 5. Prepares resources: uses a pre-assembled `input/resources/` folder if
//!    present, else runs Horizon's Java-free `assemble`
//!    (`horizon_prepare::facts::assemble`, docs/prepare-without-java.md at
//!    the pin) from the bundled facts + the client jar and asset index
//!    downloaded from Mojang for the owning Microsoft account (or the
//!    player's own imported `input/` files). If neither is there, it logs
//!    exactly what is missing and still starts the game so Horizon's own
//!    no-resources screen is shown instead of a crash.
//! 6. Injects the launch arguments the desktop launcher would pass
//!    (`--game-dir`, `--home`, `--resources`, `--fullscreen`) through the
//!    environment variable patch 0002 teaches `entry::prepare` to read,
//!    because Android gives a NativeActivity no process argv
//!    (crates/horizon-client/src/entry.rs:24-51 at the pin reads
//!    `env::args_os`).
//! 7. Registers the `AndroidApp` with the engine (patch 0002) so every
//!    `EventLoop::new()` inside the engine is built with
//!    `.with_android_app(app)`; winit 0.30 panics on Android without it
//!    (winit `EventLoopBuilder::build` docs, Android platform note).
//! 8. Runs `horizon_game::main()` on a guest-sized stack (see
//!    [`run_on_guest_stack`]) on this same thread, so winit's event loop
//!    stays on the `android_main` thread android-activity created.
//! 9. Ends the process when the game returns: winit 0.30 allows one event
//!    loop per process, and Android may call `android_main` again in the
//!    same process for a new activity, which could never build a second
//!    loop. Exiting makes the next open a fresh process.
#![forbid(unsafe_op_in_unsafe_fn)]

// Jalur C: accounts (Microsoft device-code / Ely.by / offline) and the
// first download of the player's own Mojang files. Separate modules so
// the menu shell (Jalur B) renders their state without owning the flows;
// see ACCOUNT-DOWNLOAD.md.
mod account;
mod download;

use std::ffi::{CString, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use winit::platform::android::activity::AndroidApp;

mod menu;

/// The pinned nightly this shell boots. Keep in sync with the workflow's
/// `HORIZON_PIN` and STATUS.md; the facts archive name derives from it.
const HORIZON_PIN: &str = "fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6";
const MINECRAFT_VERSION: &str = "26.4.1";
/// Asset index id for 26.4.1: the version JSON names assets "36"
/// (sha1 pinned in research-lock.json), so the file is
/// `assets/indexes/36.json` -- not the 26.json example name in upstream
/// docs/prepare-without-java.md. If the player's index has another name,
/// the shell also accepts any single `*.json` in `input/assets/indexes/`.
const ASSET_INDEX_NAME: &str = "36.json";

/// Guest stack the engine requires: 128 MiB guest + 8 MiB host headroom
/// (crates/horizon-guest-stack/src/guest_stack_constants.rs at the pin).
/// The `android_main` thread's own stack is far smaller, and upstream's
/// `prepare_main` refuses to start below the requirement, so the game runs
/// on a stack this shell maps itself.
const GUEST_STACK_BYTES: usize = 128 * 1024 * 1024;
const HOST_HEADROOM: usize = 8 * 1024 * 1024;
const STACK_BYTES: usize = GUEST_STACK_BYTES + HOST_HEADROOM + 16 * 1024 * 1024;

/// Environment variable patch 0002 reads: one launch argument per line.
/// Paths therefore must not contain a newline; app-specific Android paths
/// never do, and the shell checks before injecting.
const ARGS_ENV: &str = "MINECRAFT_ANDROID_ARGS";

static SHELL_LOG: Mutex<Option<File>> = Mutex::new(None);
static CRASH_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn log_line(message: &str) {
    // stderr goes to logcat on Android; the file is what Ben can send back.
    eprintln!("Minecraft shell: {message}");
    if let Ok(mut slot) = SHELL_LOG.lock()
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

/// The folders this shell owns.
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
/// never a crash: the shell falls back to the app-specific external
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
                    "Minecraft shell: {} -> {}",
                    link.display(),
                    target.display()
                ),
                Err(e) => eprintln!(
                    "Minecraft shell: cannot link {} -> {}: {e};                      the engine will use its internal {link_name} folder",
                    link.display(),
                    target.display()
                ),
            }
        }
    }
}

fn install_log_and_panic_hook(folders: &Folders) {
    let log_path = folders.external.join("logs").join("shell.log");
    match OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(file) => {
            if let Ok(mut slot) = SHELL_LOG.lock() {
                *slot = Some(file);
            }
        }
        Err(e) => eprintln!("Minecraft shell: cannot open {}: {e}", log_path.display()),
    }
    if let Ok(mut slot) = CRASH_DIR.lock() {
        *slot = Some(folders.external.join("crash-reports"));
    }
    // Chain the previous hook so the panic still reaches logcat, and write a
    // file Ben can send. The engine installs its own crash reporting later
    // (crates/horizon-client-render/src/crash.rs at the pin); this hook only
    // covers the shell and anything before that.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let text = format!("Minecraft shell panic: {info}\n{backtrace}\n");
        log_line(&text);
        if let Ok(slot) = CRASH_DIR.lock()
            && let Some(dir) = slot.as_ref()
        {
            let path = dir.join(format!("shell-panic-{}.txt", unix_seconds()));
            let _ = fs::write(&path, &text);
        }
        previous(info);
    }));
}

/// Writes the human-readable input instructions next to where the files go,
/// every start, so the folder explains itself on the phone.
fn write_input_readme(folders: &Folders) {
    let shared_note = if folders.external_shared {
        String::new()
    } else {
        format!("\nNOTE: {}\n", folders.external_note)
    };
    let text = format!(
        "Minecraft (Horizon {MINECRAFT_VERSION} nightly {HORIZON_PIN})\n\
         {shared_note}\
         \n\
         User folder (logs, resourcepacks, hmods, input):\n\
         \x20  {external}\n\
         \x20  logs/           shell.log + latest.log\n\
         \x20  crash-reports/  crash files to send back\n\
         \x20  resourcepacks/  put resource pack .zip files here\n\
         \x20  hmods/          put .hmod files here\n\
         \x20  input/          this folder, see below\n\
         \n\
         Big game data (downloaded/assembled resources, saves) stays in\n\
         internal app storage on purpose, so this folder stays small.\n\
         \n\
         Normal first run needs nothing here: open the app, log in with\n\
         a Microsoft account that owns Java Edition, Minecraft downloads\n\
         from Mojang automatically (resumable), resources assemble on the\n\
         phone from the facts archive bundled in the app, and the game\n\
         starts. Ely.by/offline accounts play once files are present but\n\
         cannot download Mojang files.\n\
         \n\
         input/ below is only a manual test/import fallback. Put ONE of\n\
         these in input/, then reopen the app:\n\
         \n\
         A) A pre-assembled resources folder (copied in by hand):\n\
         \x20  input/resources/horizon-resources.json  (+ the rest of that folder)\n\
         \n\
         B) The three assemble inputs from your own Minecraft Java Edition:\n\
         \x20  input/horizon-facts-{MINECRAFT_VERSION}.zip   (only if this build has no bundled facts)\n\
         \x20  input/{MINECRAFT_VERSION}.jar                  (your client jar)\n\
         \x20  input/assets/indexes/{ASSET_INDEX_NAME}        (your asset index)\n\
         \x20  input/assets/objects/...                       (asset store; the\n\
         \x20    panorama/fonts/packs/languages subset assemble copies is enough,\n\
         \x20    sounds come later)\n\
         \n\
         Accounts and first download:\n\
         \x20  config/microsoft-client-id.txt  your own Azure app id (see the\n\
         \x20                                  instructions inside that file)\n\
         \x20  Signing in with a Microsoft account that owns Java Edition\n\
         \x20  downloads Minecraft {MINECRAFT_VERSION} from Mojang automatically\n\
         \x20  (resumable). Ely.by and offline accounts play the same once the\n\
         \x20  files are on the phone, but cannot download Mojang's files:\n\
         \x20  import your own Java Edition files above instead.\n",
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
/// internal storage (once; later starts reuse it). This is what removes
/// the manual input package from the final flow: CI generates the facts
/// tables, packages them into the APK, and the player only logs in and
/// downloads Mojang's files for their own account. Returns true when a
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
    dir.join("horizon-resources.json").is_file()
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

/// Makes sure prepared resources exist and returns the folder to pass as
/// `--resources`. Never fails the boot: with nothing usable it returns the
/// internal resources path anyway and lets the engine show its own
/// no-resources screen, after logging exactly what is missing.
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
    // B) Assemble here, without Java, from the player's own files: either
    // imported through input/, or downloaded from Mojang by an owning
    // Microsoft account into internal storage (download.rs). Imported
    // files win when both exist; either way the same assemble runs and
    // no account kind re-downloads anything.
    let facts = facts_path(folders);
    let imported_jar = folders.input.join(format!("{MINECRAFT_VERSION}.jar"));
    let (client_jar, asset_index) = if imported_jar.is_file() {
        (imported_jar, find_asset_index(&folders.input))
    } else if download::download_complete(&folders.internal) {
        (
            download::client_jar(&folders.internal),
            download::asset_index(&folders.internal),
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
        log_line(&format!(
            "resources are not prepared yet; missing: {}. \
             See {} and the on-screen message. The game will show its \
             no-resources screen instead of the title screen.",
            missing.join(", "),
            folders.input.join("READ-ME.txt").display()
        ));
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
    let progress = |fraction: f32| {
        // Coarse progress only; the assemble log lines carry the detail.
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
    account_args: &[String],
    extra_args: &[String],
    worker_threads: u32,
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
    // Jalur C: `--session-file` for Microsoft, `--name` for Ely.by/offline
    // (account::AccountStore::launch_args). Empty with no account.
    args.extend(account_args.iter().map(OsString::from));
    // Menu choices that map to engine arguments (render distance today).
    args.extend(extra_args.iter().map(OsString::from));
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
    // thread running shell code at this point. Edition 2024 makes set_var
    // unsafe because other threads may read the environment concurrently.
    unsafe {
        std::env::set_var(ARGS_ENV, joined);
        std::env::set_var("HORIZON_HOME", &folders.home);
        std::env::set_var("HOME", &folders.external);
        std::env::set_var("XDG_DATA_HOME", folders.internal.join(".local/share"));
        // Keep the worker pool phone-sized until Tahap 3 tuning measures it
        // (crates/horizon-threads/src/lib.rs:52-64 at the pin reads this cap;
        // the Note 20 has 8 cores).
        if std::env::var_os("HORIZON_WORKER_THREADS").is_none() {
            std::env::set_var("HORIZON_WORKER_THREADS", worker_threads.to_string());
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
    // The Tahap 2 target is arm64 only (Note 20). Other ABIs run on the
    // caller's stack and will likely fail the engine's stack check loudly
    // instead of silently corrupting memory.
    log_line("warning: no guest-stack switch for this CPU architecture");
    body();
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
            eprintln!("Minecraft shell: {e}");
            std::process::exit(1);
        }
    };
    install_log_and_panic_hook(&folders);
    write_input_readme(&folders);
    log_line(&format!(
        "starting Minecraft shell: Horizon {MINECRAFT_VERSION} nightly {HORIZON_PIN}, \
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
    // Final first-run flow: bundled facts extract here, then the menu
    // opens on login when resources are missing and starts the Mojang
    // download automatically after an owning Microsoft login (Jalur C
    // enforces ownership before fetching). No manual package step.
    account::ensure_client_id_template(&folders.external);
    let facts_present = ensure_bundled_facts(&app, &folders);
    let resources_ready = has_manifest(&folders.resources)
        || has_manifest(&folders.input.join("resources"));
    let launch = match menu::run(
        &app,
        menu::Context {
            internal: folders.internal.clone(),
            external: folders.external.clone(),
            game_dir: folders.game_dir.clone(),
            resources_ready,
            facts_present,
            external_shared: folders.external_shared,
            version: MINECRAFT_VERSION,
            pin: HORIZON_PIN,
        },
    ) {
        menu::Outcome::Play(launch) => launch,
        menu::Outcome::Exit => {
            log_line("menu closed without launching; ending the process");
            std::process::exit(0);
        }
    };
    menu::draw_message(
        &app,
        "Launch Game",
        "Preparing resources and starting the game. Do not close the app.",
    );
    let client_id = account::microsoft_client_id(&folders.external);
    let mut account_args: Vec<String> = Vec::new();
    match account::AccountStore::open(&folders.internal) {
        Ok(mut store) => {
            let state = download::first_run_state(
                &folders.internal,
                &store,
                client_id.is_some(),
                resources_ready,
                facts_present,
            );
            log_line(&format!("first-run state at launch: {state:?}"));
            account_args = store.launch_args(
                &folders.internal,
                client_id.as_deref(),
                &|line| log_line(line),
            );
        }
        Err(e) => log_line(&format!("accounts unavailable: {e}; launching without one")),
    }
    let resources = prepare_resources(&folders);
    if let Err(e) = inject_launch_environment(
        &folders,
        &resources,
        &account_args,
        &launch.extra_args,
        launch.worker_threads,
    ) {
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
