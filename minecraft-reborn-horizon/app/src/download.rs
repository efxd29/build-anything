//! First download of the player's own Minecraft files (Jalur C).
//!
//! The lawful boundary, exactly as told to Ben: Mojang's files are
//! downloaded only for a Microsoft account that the Minecraft services
//! have just said owns Java Edition, straight from Mojang's official
//! servers, each file checked against the size and SHA-1 Mojang lists.
//! This mirrors the official Horizon desktop launcher's owner download at
//! the pinned nightly (`launcher/src/mojang.rs` + `launcher/src/sources.rs`
//! at pin `0342a42`, docs/microsoft-account.md "Downloading the game for
//! an owner"). Ely.by and offline accounts never unlock this download;
//! their route to assets is importing the player's own Java Edition files
//! through `input/` (the shell's existing assemble path). Once lawful
//! assets are on the device, all three account kinds play identically
//! with no re-download.
//!
//! What is fetched, in the official launcher's layout under internal app
//! storage (`<internal>/minecraft/`):
//!
//! - `versions/26.4.1/26.4.1.json` -- the pinned version file, from
//!   piston-meta by its pinned SHA-1 (`research-lock.json` at the pin);
//! - `versions/26.4.1/26.4.1.jar` -- the client jar, pinned SHA-1;
//! - `assets/indexes/<id>.json` -- the asset index the version file names;
//! - `assets/objects/xx/<hash>` -- every asset object (sounds included).
//!
//! Libraries and the logging config are deliberately not fetched: nothing
//! in this app runs Java, and Horizon's Java-free `assemble`
//! (`horizon_prepare::facts::assemble`) reads only the client jar, the
//! asset index and the object store. Skipping them saves roughly 85 MB of
//! Ben's mobile data. The facts archive (`horizon-facts-26.4.1.zip`) is
//! Horizon's own tables, not Mojang's files; it still arrives through
//! `input/` from the pack-facts CI job until a later stage hosts it.
//!
//! Resume: every file lands as `<name>.part` first and is renamed only
//! after its SHA-1 matches. An interrupted download keeps finished files
//! and `.part` prefixes; the next run skips verified files and continues
//! partial ones with an HTTP `Range` request (a server that answers 200
//! instead of 206 restarts that one file). Cancelling, losing network or
//! the process dying therefore never corrupts the store and never
//! re-downloads what is already whole -- the PRD section 7 requirement
//! that an interrupted download resumes instead of black-screening.
//!
//! The menu (Jalur B) renders [`FirstRunState`] and [`Progress`]; this
//! module owns no UI. [`download_first_time`] blocks its calling thread,
//! so the menu runs it on a worker and polls the progress callback.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::account::{Account, AccountKind, AccountStore};

/// The pinned version and its Mojang file pins, from `research-lock.json`
/// at nightly `0342a42` (the same values STATUS.md verified against Ben's
/// own copy). A new nightly updates these together with the shell's
/// `MINECRAFT_VERSION`.
pub const VERSION: &str = "26.4.1";
const MANIFEST_SHA1: &str = "2e78ccd27d8b41f8450ba452a9d47689ee544578";
const CLIENT_SHA1: &str = "c51ee711a01fe08367403248f57ab6be85b372ac";
const OBJECTS_BASE: &str = "https://resources.download.minecraft.net";

/// Hosts a download URL may point at. The version file is SHA-1 pinned,
/// so its URLs are Mojang's own; the allowlist is belt-and-braces so a
/// tampered file can never send the phone elsewhere.
const ALLOWED_HOSTS: [&str; 4] = [
    "piston-meta.mojang.com",
    "piston-data.mojang.com",
    "resources.download.minecraft.net",
    "launchermeta.mojang.com",
];

/// Asset objects fetched at once. Thousands of small files: parallel is
/// what fills the line (upstream uses 16 on desktop; a phone on mobile
/// data gets 8).
const JOBS: usize = 8;
/// Tries per file before the download reports failure (the next run
/// resumes from what is already whole).
const TRIES: u32 = 3;

/// Where the downloaded Mojang files live, official-launcher layout.
pub fn minecraft_dir(internal: &Path) -> PathBuf {
    internal.join("minecraft")
}

pub fn client_jar(internal: &Path) -> PathBuf {
    minecraft_dir(internal)
        .join("versions")
        .join(VERSION)
        .join(format!("{VERSION}.jar"))
}

fn version_json(internal: &Path) -> PathBuf {
    minecraft_dir(internal)
        .join("versions")
        .join(VERSION)
        .join(format!("{VERSION}.json"))
}

/// The downloaded asset index, once the version file says which id it is.
/// `None` until the version file is present and readable.
pub fn asset_index(internal: &Path) -> Option<PathBuf> {
    let bytes = fs::read(version_json(internal)).ok()?;
    let manifest: Value = serde_json::from_slice(&bytes).ok()?;
    let id = manifest["assetIndex"]["id"].as_str()?;
    let path = minecraft_dir(internal)
        .join("assets")
        .join("indexes")
        .join(format!("{id}.json"));
    path.is_file().then_some(path)
}

/// Written only when a download run finishes its whole scope, so an
/// interruption during the asset objects is never mistaken for done.
fn complete_marker(internal: &Path) -> PathBuf {
    minecraft_dir(internal).join(".download-complete")
}

/// True when a download run finished: client jar whole, asset index
/// present, and the completion marker written. Without the marker the
/// state stays resumable even if jar+index already landed.
pub fn download_complete(internal: &Path) -> bool {
    sha1_file(&client_jar(internal)).as_deref() == Some(CLIENT_SHA1)
        && asset_index(internal).is_some()
        && complete_marker(internal).is_file()
}

/// What the first-run screen shows. The menu renders this; every variant
/// is a real state of the device, never a guess.
#[derive(Clone, Debug, PartialEq)]
pub enum FirstRunState {
    /// Resources are assembled; Play goes straight to the game. Any
    /// account kind plays, no download is offered again.
    Ready,
    /// No account yet: offer Microsoft / Ely.by / offline sign-in.
    NeedsAccount,
    /// Microsoft sign-in cannot start: Ben's Azure app id is not filled
    /// in yet (see `account::microsoft_client_id`).
    MicrosoftNotConfigured,
    /// Signed in, but this account cannot download Mojang's files
    /// (Ely.by/offline, or a Microsoft account without Java Edition).
    /// Offer Microsoft sign-in or importing own Java Edition files.
    NeedsOwnership { account_name: String, kind: AccountKind },
    /// An owning Microsoft account can start (or resume) the download.
    /// `resumable` is true when a previous attempt left verified files.
    ReadyToDownload { resumable: bool },
    /// Files are downloaded; only the Horizon facts archive is missing
    /// before assemble can run.
    DownloadedNeedsFacts,
    /// Files and facts are present; assemble has not run yet.
    ReadyToAssemble,
}

/// Computes the first-run state from what is actually on the device.
/// `resources_ready` is the shell's manifest check; `facts_present` is
/// whether `input/horizon-facts-<version>.zip` exists. Ownership here is
/// the last verified answer for display only -- starting a download
/// re-asks the Minecraft services (see [`download_first_time`]).
pub fn first_run_state(
    internal: &Path,
    store: &AccountStore,
    microsoft_configured: bool,
    resources_ready: bool,
    facts_present: bool,
) -> FirstRunState {
    if resources_ready {
        return FirstRunState::Ready;
    }
    if download_complete(internal) {
        return if facts_present {
            FirstRunState::ReadyToAssemble
        } else {
            FirstRunState::DownloadedNeedsFacts
        };
    }
    let Some(account) = store.selected() else {
        return FirstRunState::NeedsAccount;
    };
    match account.kind {
        AccountKind::Microsoft => {
            if !microsoft_configured {
                return FirstRunState::MicrosoftNotConfigured;
            }
            match store.last_known_owns_java(account) {
                Some((false, _)) => FirstRunState::NeedsOwnership {
                    account_name: account.name.clone(),
                    kind: account.kind,
                },
                // Owned last time, or not asked yet: the download itself
                // re-verifies before fetching a single Mojang file.
                _ => FirstRunState::ReadyToDownload {
                    resumable: version_json(internal).is_file()
                        || client_jar(internal).is_file(),
                },
            }
        }
        AccountKind::ElyBy | AccountKind::Offline => FirstRunState::NeedsOwnership {
            account_name: account.name.clone(),
            kind: account.kind,
        },
    }
}

/// Live progress for the download screen: phase line, files and bytes.
/// Byte totals count only files Mojang lists a size for (all of them in
/// practice); `fraction` is bytes-based when a total is known.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub phase: String,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total > 0 {
            (self.bytes_done as f32 / self.bytes_total as f32).clamp(0.0, 1.0)
        } else if self.files_total > 0 {
            self.files_done as f32 / self.files_total as f32
        } else {
            0.0
        }
    }
}

struct FileSpec {
    url: String,
    sha1: String,
    size: Option<u64>,
    path: PathBuf,
    /// Asset objects may fail without failing the whole download (a
    /// missing sound, as upstream); the jar and index may not.
    optional: bool,
}

/// How much of the asset store to fetch. `Essential` is what Horizon's
/// Java-free assemble actually copies (title panorama, fonts, built-in
/// packs, languages -- `optional_imports` in horizon-prepare at the pin;
/// measured 159 objects / ~100 MB for 26.4.1) and gets Ben to the title
/// screen on far less mobile data. `Full` adds every remaining object,
/// sounds included (~485 MB total), for the audio stage. Essential first,
/// Full later reuses everything already whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadScope {
    Essential,
    Full,
}

/// Downloads the pinned version for an owning Microsoft account.
///
/// The gate is enforced here, not just in the menu: the account must be
/// Microsoft and the Minecraft services must answer *now* that it owns
/// Java Edition, before any Mojang file is fetched. `cancel` stops
/// between chunks; everything finished stays for the next run.
pub fn download_first_time(
    internal: &Path,
    store: &mut AccountStore,
    client_id: Option<&str>,
    account: &Account,
    scope: DownloadScope,
    cancel: &AtomicBool,
    progress: &dyn Fn(&Progress),
    log: &dyn Fn(&str),
) -> Result<(), String> {
    // RefCell: the ownership check's progress callback is `Fn`, not
    // `FnMut`, so the report it updates needs interior mutability.
    let report = std::cell::RefCell::new(Progress {
        phase: "Checking Java Edition ownership".into(),
        ..Progress::default()
    });
    progress(&report.borrow());
    let owns = store.verify_owns_java(client_id, account, &|stage| {
        report.borrow_mut().phase = stage.to_owned();
        progress(&report.borrow());
    })?;
    let mut report = report.into_inner();
    if !owns {
        return Err(format!(
            "the Microsoft account {} does not own Minecraft: Java Edition, \
             so Mojang's files cannot be downloaded for it",
            account.name
        ));
    }

    let dir = minecraft_dir(internal);
    // 1. The pinned version file, by its pinned SHA-1.
    report.phase = format!("Downloading the {VERSION} version file from Mojang");
    progress(&report);
    let manifest_path = version_json(internal);
    let manifest_bytes = fetch_pinned(
        &format!("https://piston-meta.mojang.com/v1/packages/{MANIFEST_SHA1}/{VERSION}.json"),
        MANIFEST_SHA1,
        &manifest_path,
        cancel,
    )?;
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("the {VERSION} version file is unreadable: {e}"))?;
    if manifest["id"].as_str() != Some(VERSION) {
        return Err(format!(
            "the version file is not {VERSION}; refusing to download from it"
        ));
    }

    // 2. Client jar (pinned SHA-1 wins over the file's own listing) and
    //    the asset index.
    let client = &manifest["downloads"]["client"];
    let index = &manifest["assetIndex"];
    let index_id = text(index, "id")?;
    let essential = vec![
        FileSpec {
            url: text(client, "url")?,
            sha1: CLIENT_SHA1.to_owned(),
            size: client["size"].as_u64(),
            path: client_jar(internal),
            optional: false,
        },
        FileSpec {
            url: text(index, "url")?,
            sha1: text(index, "sha1")?,
            size: index["size"].as_u64(),
            path: dir
                .join("assets")
                .join("indexes")
                .join(format!("{index_id}.json")),
            optional: false,
        },
    ];
    report.phase = format!("Downloading Minecraft {VERSION} from Mojang");
    run_files(&essential, 1, cancel, &mut report, progress, log)?;

    // 3. Every asset object, once each, from the index just fetched.
    let index_bytes = fs::read(&essential[1].path)
        .map_err(|e| format!("{}: {e}", essential[1].path.display()))?;
    let index_json: Value = serde_json::from_slice(&index_bytes)
        .map_err(|e| format!("the asset index is unreadable: {e}"))?;
    let objects = object_specs(&index_json, &dir, scope)?;
    report.phase = format!("Downloading assets ({} files)", objects.len());
    report.files_done = 0;
    report.files_total = objects.len();
    report.bytes_done = 0;
    report.bytes_total = objects.iter().filter_map(|f| f.size).sum();
    progress(&report);
    match run_files(&objects, JOBS, cancel, &mut report, progress, log) {
        Ok(()) => {}
        Err(e) if e == CANCELLED => return Err(e),
        // Optional files failing is a log line, not a failed download:
        // the game then lacks those sounds until the next download,
        // exactly as the desktop launcher treats it.
        Err(e) => log(&format!("some assets could not be downloaded: {e}")),
    }

    let marker = complete_marker(internal);
    fs::write(
        &marker,
        match scope {
            DownloadScope::Essential => "essential\n",
            DownloadScope::Full => "full\n",
        },
    )
    .map_err(|e| format!("{}: {e}", marker.display()))?;
    report.phase = "Download complete".into();
    report.files_done = report.files_total;
    progress(&report);
    log(&format!(
        "Minecraft {VERSION} downloaded from Mojang into {}",
        dir.display()
    ));
    Ok(())
}

pub const CANCELLED: &str = "download cancelled";

/// The version file: already-there-and-whole wins, else fetch + verify.
fn fetch_pinned(
    url: &str,
    sha1: &str,
    path: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, String> {
    if let Ok(bytes) = fs::read(path)
        && sha1_hex(&bytes) == sha1
    {
        return Ok(bytes);
    }
    let spec = FileSpec {
        url: url.to_owned(),
        sha1: sha1.to_owned(),
        size: None,
        path: path.to_path_buf(),
        optional: false,
    };
    fetch_one(&spec, cancel, &AtomicU64::new(0))?;
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Whether assemble copies this indexed asset (panorama, fonts, built-in
/// packs, languages): the `optional_imports` kinds in horizon-prepare's
/// sounds.rs at the pin. Sounds are deliberately not essential.
fn is_essential_asset(name: &str) -> bool {
    name == "pack.mcmeta"
        || name.starts_with("minecraft/lang/")
        || name.starts_with("minecraft/font/")
        || name.starts_with("minecraft/resourcepacks/")
        || (name.starts_with("minecraft/textures/gui/title/background/panorama")
            && name.ends_with(".png"))
}

/// Asset objects from the index: deduplicated by hash, hash-shaped paths.
fn object_specs(
    index: &Value,
    dir: &Path,
    scope: DownloadScope,
) -> Result<Vec<FileSpec>, String> {
    let objects = index["objects"]
        .as_object()
        .ok_or("the asset index has no objects")?;
    let mut by_hash: std::collections::BTreeMap<&str, Option<u64>> = Default::default();
    for (name, object) in objects {
        if scope == DownloadScope::Essential && !is_essential_asset(name) {
            continue;
        }
        if let Some(hash) = object["hash"].as_str() {
            by_hash.insert(hash, object["size"].as_u64());
        }
    }
    by_hash
        .into_iter()
        .map(|(hash, size)| {
            if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("bad asset hash {hash:?} in the asset index"));
            }
            let rel = format!("{}/{hash}", &hash[..2]);
            Ok(FileSpec {
                url: format!("{OBJECTS_BASE}/{rel}"),
                sha1: hash.to_owned(),
                size,
                path: dir.join("assets").join("objects").join(rel),
                optional: true,
            })
        })
        .collect()
}

/// Fetches `files` with `jobs` workers, reporting progress. Essential
/// failures stop the batch; optional failures are counted and reported
/// at the end (the caller decides whether that is fatal).
fn run_files(
    files: &[FileSpec],
    jobs: usize,
    cancel: &AtomicBool,
    report: &mut Progress,
    progress: &dyn Fn(&Progress),
    log: &dyn Fn(&str),
) -> Result<(), String> {
    report.files_total = files.len();
    report.bytes_total = files.iter().filter_map(|f| f.size).sum();
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let bytes = AtomicU64::new(0);
    let failed = std::sync::Mutex::new(None::<String>);
    let optional_failed = AtomicUsize::new(0);
    // Workers collect optional-failure lines here; `log` itself is only
    // called on this thread (a `&dyn Fn` is not `Sync` for the workers).
    let optional_lines = std::sync::Mutex::new(Vec::<String>::new());

    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..jobs.clamp(1, files.len().max(1)))
            .map(|_| {
                scope.spawn(|| {
                    while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if cancel.load(Ordering::Relaxed) {
                            set_first(&failed, CANCELLED.to_owned());
                            break;
                        }
                        if failed.lock().is_ok_and(|f| f.is_some()) {
                            break;
                        }
                        // Already whole from an earlier run: resume skips it.
                        if sha1_file(&file.path).as_deref() == Some(file.sha1.as_str()) {
                            bytes.fetch_add(file.size.unwrap_or(0), Ordering::Relaxed);
                        } else {
                            match fetch_with_retries(file, cancel, &bytes) {
                                Ok(()) => {}
                                Err(e) if e == CANCELLED => {
                                    set_first(&failed, e);
                                    break;
                                }
                                Err(e) if file.optional => {
                                    optional_failed.fetch_add(1, Ordering::Relaxed);
                                    if let Ok(mut lines) = optional_lines.lock()
                                        && lines.len() < 20
                                    {
                                        lines.push(format!("asset {} failed: {e}", file.url));
                                    }
                                }
                                Err(e) => {
                                    set_first(&failed, e);
                                    break;
                                }
                            }
                        }
                        done.fetch_add(1, Ordering::Relaxed);
                    }
                })
            })
            .collect();
        while !workers.iter().all(|w| w.is_finished()) {
            report.files_done = done.load(Ordering::Relaxed);
            report.bytes_done = bytes.load(Ordering::Relaxed);
            progress(report);
            std::thread::sleep(Duration::from_millis(200));
        }
    });

    report.files_done = done.load(Ordering::Relaxed);
    report.bytes_done = bytes.load(Ordering::Relaxed);
    progress(report);
    for line in optional_lines
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
    {
        log(&line);
    }
    if let Some(e) = failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
        return Err(e);
    }
    let optional_failed = optional_failed.load(Ordering::Relaxed);
    if optional_failed > 0 {
        return Err(format!("{optional_failed} asset files failed"));
    }
    Ok(())
}

fn set_first(slot: &std::sync::Mutex<Option<String>>, error: String) {
    if let Ok(mut slot) = slot.lock() {
        slot.get_or_insert(error);
    }
}

fn fetch_with_retries(
    file: &FileSpec,
    cancel: &AtomicBool,
    bytes: &AtomicU64,
) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..TRIES {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        match fetch_one(file, cancel, bytes) {
            Ok(()) => return Ok(()),
            Err(e) if e == CANCELLED => return Err(e),
            Err(e) => {
                last = e;
                // The .part prefix stays; the retry resumes from it.
                std::thread::sleep(Duration::from_millis(500 * (attempt as u64 + 1)));
            }
        }
    }
    Err(format!("{}: {last}", file.url))
}

/// One file, resumable: streams into `<path>.part` (continuing it with a
/// Range request when a prefix exists), verifies size + SHA-1 of the
/// whole, then renames into place. A partial file never takes the final
/// name, so nothing downstream can read half a jar.
fn fetch_one(file: &FileSpec, cancel: &AtomicBool, bytes: &AtomicU64) -> Result<(), String> {
    check_url(&file.url)?;
    if let Some(parent) = file.path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let part = file.path.with_extension("part");
    let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if let Some(size) = file.size
        && have > size
    {
        // Longer than Mojang lists: not a prefix of this file. Start over.
        let _ = fs::remove_file(&part);
        have = 0;
    }
    if have > 0 && file.size == Some(have) && sha1_file(&part).as_deref() == Some(&file.sha1) {
        // A previous run finished the bytes but died before the rename.
        bytes.fetch_add(have, Ordering::Relaxed);
        return rename_part(&part, &file.path);
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent(concat!("Minecraft/", env!("CARGO_PKG_VERSION")))
        .build();
    let mut request = agent.get(&file.url);
    if have > 0 {
        request = request.set("Range", &format!("bytes={have}-"));
    }
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(416, _)) => {
            // Range not satisfiable: the prefix is not usable.
            let _ = fs::remove_file(&part);
            return Err("the partial file was refused; retrying from zero".into());
        }
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("Mojang answered HTTP {code}"));
        }
        Err(_) => return Err("the download could not be reached; check the connection".into()),
    };
    // 206 continues the prefix; 200 means the server ignored Range and
    // sends the whole file, so the prefix is discarded.
    let append = have > 0 && response.status() == 206;
    if !append {
        have = 0;
    }
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(!append)
        .append(append)
        .open(&part)
        .map_err(|e| format!("{}: {e}", part.display()))?;
    let mut reader = response.into_reader();
    let mut buf = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            // Keep the prefix: the next run resumes from it.
            let _ = out.sync_all();
            return Err(CANCELLED.into());
        }
        let read = reader
            .read(&mut buf)
            .map_err(|_| "the connection dropped during the download".to_string())?;
        if read == 0 {
            break;
        }
        out.write_all(&buf[..read])
            .map_err(|e| format!("{}: {e}", part.display()))?;
        bytes.fetch_add(read as u64, Ordering::Relaxed);
    }
    out.sync_all()
        .map_err(|e| format!("{}: {e}", part.display()))?;
    drop(out);

    let total = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if let Some(size) = file.size
        && total != size
    {
        // Short (or long) of Mojang's size: keep a short prefix for
        // resume, refuse a long one.
        if total > size {
            let _ = fs::remove_file(&part);
        }
        return Err(format!(
            "downloaded {total} bytes, Mojang lists {size}"
        ));
    }
    match sha1_file(&part) {
        Some(actual) if actual == file.sha1 => rename_part(&part, &file.path),
        Some(actual) => {
            // Whole but wrong: not a prefix of the right file. Discard.
            let _ = fs::remove_file(&part);
            Err(format!("sha1 {actual} is not the one Mojang lists"))
        }
        None => Err("the downloaded file could not be read back".into()),
    }
}

fn rename_part(part: &Path, path: &Path) -> Result<(), String> {
    fs::rename(part, path).map_err(|e| format!("{}: {e}", path.display()))
}

fn check_url(url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("refusing a non-HTTPS download URL: {url}"))?;
    let host = rest.split(['/', ':', '?', '#']).next().unwrap_or("");
    if ALLOWED_HOSTS.contains(&host) {
        Ok(())
    } else {
        Err(format!("refusing a download from {host}; only Mojang's servers"))
    }
}

fn text(v: &Value, key: &str) -> Result<String, String> {
    v[key]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("the {VERSION} version file has no {key}"))
}

pub fn sha1_hex(data: &[u8]) -> String {
    Sha1::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn sha1_file(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Some(
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mojang_https_urls() {
        assert!(check_url("https://piston-data.mojang.com/v1/objects/x/client.jar").is_ok());
        assert!(check_url("https://resources.download.minecraft.net/ab/abc").is_ok());
        assert!(check_url("http://piston-data.mojang.com/x").is_err());
        assert!(check_url("https://piston-data.mojang.com.evil.example/x").is_err());
        assert!(check_url("https://example.com/x").is_err());
    }

    #[test]
    fn sha1_matches_known_vector() {
        assert_eq!(
            sha1_hex(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }
}
