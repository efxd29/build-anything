//! Minecraft — Android shell (Tahap 2), written from scratch.
//!
//! Hosts the pinned official Horizon nightly (26.4.1, commit
//! `0342a42bd8279d6d5ba4b06ef6f3271b797f5667`) inside Android's built-in
//! `NativeActivity` (`hasCode="false"`, see `AndroidManifest.xml`). There is
//! no Java or Kotlin in this app; the only entry point is [`android_main`].
//!
//! What this shell does, in order:
//! 1. Resolves the app folders: big downloaded/assembled data stays in
//!    internal app storage; the small user-facing folder is
//!    `/storage/emulated/0/games/com.mojang` (logs, crash-reports,
//!    resourcepacks, hmods, input), falling back to the app-specific
//!    external folder when Android refuses the shared path.
//! 2. Opens the shell log + panic hook so a failed boot is never a silent
//!    black screen (PRD section 8).
//! 3. Prepares resources: uses a pre-assembled `input/resources/` folder if
//!    present, else runs Horizon's Java-free `assemble`
//!    (`horizon_prepare::facts::assemble`, docs/prepare-without-java.md at
//!    the pin) from `input/horizon-facts-26.4.1.zip` + the player's own
//!    `input/26.4.1.jar` + `input/assets/indexes/26.json`. If neither is
//!    there, it logs exactly what is missing and still starts the game so
//!    Horizon's own no-resources screen is shown instead of a crash.
//! 4. Injects the launch arguments the desktop launcher would pass
//!    (`--game-dir`, `--home`, `--resources`, `--fullscreen`) through the
//!    environment variable patch 0002 teaches `entry::prepare` to read,
//!    because Android gives a NativeActivity no process argv
//!    (crates/horizon-client/src/entry.rs:24-51 at the pin reads
//!    `env::args_os`).
//! 5. Registers the `AndroidApp` with the engine (patch 0002) so every
//!    `EventLoop::new()` inside the engine is built with
//!    `.with_android_app(app)`; winit 0.30 panics on Android without it
//!    (winit `EventLoopBuilder::build` docs, Android platform note).
//! 6. Runs `horizon_game::main()` on a guest-sized stack (see
//!    [`run_on_guest_stack`]) on this same thread, so winit's event loop
//!    stays on the `android_main` thread android-activity created.
//! 7. Ends the process when the game returns: winit 0.30 allows one event
//!    loop per process, and Android may call `android_main` again in the
//!    same process for a new activity, which could never build a second
//!    loop. Exiting makes the next open a fresh process.
#![forbid(unsafe_op_in_unsafe_fn)]

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use winit::platform::android::activity::AndroidApp;

/// The pinned nightly this shell boots. Keep in sync with the workflow's
/// `HORIZON_PIN` and STATUS.md; the facts archive name derives from it.
const HORIZON_PIN: &str = "0342a42bd8279d6d5ba4b06ef6f3271b797f5667";
const MINECRAFT_VERSION: &str = "26.4.1";
/// Asset index id for 26.4.1 as named in docs/prepare-without-java.md
/// (`assets/indexes/26.json`). If the player's index has another name, the
/// shell also accepts any single `*.json` in `input/assets/indexes/`.
const ASSET_INDEX_NAME: &str = "26.json";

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
/// storage (the ZaRust split: small external folder, big internal data).
const SHARED_EXTERNAL: &str = "/storage/emulated/0/games/com.mojang";

/// The folders this shell owns.
///
/// - `external` (`/storage/emulated/0/games/com.mojang` when Android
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
/// folder (`Android/data/com.mojang/files/games/com.mojang`, same
/// subfolders, no permission needed) and records why in the log and in
/// `input/READ-ME.txt`.
struct Folders {
    internal: PathBuf,
    /// User-facing root: shared `games/com.mojang` or the fallback.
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
    for sub in ["logs", "crash-reports", "resourcepacks", "hmods", "input"] {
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
                // Fallback: same games/com.mojang shape inside the
                // app-specific external folder, which needs no
                // permission; internal storage is the last resort.
                let base = app.external_data_path().unwrap_or_else(|| internal.clone());
                let fallback = base.join("games").join("com.mojang");
                prepare_external(&fallback).map_err(|fallback_err| {
                    format!(
                        "shared folder refused ({shared_err}) and fallback {}                          also failed: {fallback_err}",
                        fallback.display()
                    )
                })?;
                let note = format!(
                    "shared folder {SHARED_EXTERNAL} is not writable yet                      ({shared_err}); using {} instead. Grant Minecraft                      all-files access in Android Settings > Apps >                      Minecraft > Permissions to use the shared folder.",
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
         Put ONE of these in input/, then reopen the app:\n\
         \n\
         A) A pre-assembled resources folder (from the assemble CI job):\n\
         \x20  input/resources/horizon-resources.json  (+ the rest of that folder)\n\
         \n\
         B) The three assemble inputs from your own Minecraft Java Edition:\n\
         \x20  input/horizon-facts-{MINECRAFT_VERSION}.zip   (from the pack-facts CI job)\n\
         \x20  input/{MINECRAFT_VERSION}.jar                  (your client jar)\n\
         \x20  input/assets/indexes/{ASSET_INDEX_NAME}        (your asset index)\n\
         \x20  input/assets/objects/...                       (your asset store)\n",
        external = folders.external.display(),
    );
    let _ = fs::write(folders.input.join("READ-ME.txt"), text);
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
    // B) Assemble here, without Java, from the player's own files.
    let facts = folders
        .input
        .join(format!("horizon-facts-{MINECRAFT_VERSION}.zip"));
    let client_jar = folders.input.join(format!("{MINECRAFT_VERSION}.jar"));
    let asset_index = find_asset_index(&folders.input);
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
fn inject_launch_environment(folders: &Folders, resources: &Path) -> Result<(), String> {
    let args: Vec<OsString> = vec![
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
            std::env::set_var("HORIZON_WORKER_THREADS", "6");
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
    let resources = prepare_resources(&folders);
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
