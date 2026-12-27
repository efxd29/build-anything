//! Accounts: Microsoft, Ely.by and offline (Jalur C, first sign-in/download).
//!
//! Written from scratch for this shell, following the official Horizon
//! desktop launcher's sign-in design at the pinned nightly
//! (`docs/microsoft-account.md` and `launcher/src/account.rs` at pin
//! `050b304`): OAuth device-code flow against Microsoft's `consumers`
//! tenant, then Xbox Live -> XSTS -> Minecraft services -> entitlements
//! (the ownership check) -> profile. The Azure app id is Ben's own
//! configuration and is never written into this repository (PRD section 3):
//! see [`microsoft_client_id`].
//!
//! Ely.by uses its documented launcher authentication
//! (https://docs.ely.by/en/minecraft-auth.html): `POST
//! https://authserver.ely.by/auth/authenticate` with username, password,
//! a stable `clientToken` and `requestUser`, plus `refresh`/`validate`/
//! `invalidate`. The password is used for that one request and never
//! stored. A two-factor account answers 401 "Account protected with two
//! factor auth." and the caller retries with the TOTP code, which this
//! module passes as the documented `password:token` combination.
//!
//! Offline accounts are just a validated username; the engine derives the
//! offline identity from `--name` exactly as the desktop game does without
//! a session file (docs/microsoft-account.md, "Handing the session to the
//! game").
//!
//! Ownership gate (the lawful boundary told to Ben): only a Microsoft
//! account that the Minecraft services say owns Java Edition may download
//! Mojang's files (see `download.rs`). Ely.by and offline accounts never
//! unlock that download; once lawful assets are on the device (downloaded
//! by an owning Microsoft account, or imported from the player's own Java
//! Edition files through `input/`), all three account kinds play the same
//! with no re-download.
//!
//! Storage, all in internal app storage (never the shared external
//! folder): `accounts/accounts.json` holds only public data (kind, name,
//! uuid, which account is selected); tokens live in
//! `accounts/secrets.bin`, sealed with ChaCha20-Poly1305 under a random
//! 32-byte install secret in `accounts/secrets.key` (both mode 0600) --
//! the same fallback pattern the desktop launcher uses where no OS
//! keychain answers. Android's internal storage is already app-private;
//! sealing means a copied secrets file alone is useless. There is no
//! Android Keystore access from a `hasCode="false"` NativeActivity
//! without Java, so that stronger store is not claimed here.
//!
//! Session handoff: a Microsoft account is handed to the engine as the
//! read-once session file the desktop launcher writes
//! (`{"name","uuid","access_token","user_type":"msa","xuid"}`, mode 0600,
//! refused by the game after two minutes). Ely.by and offline accounts
//! launch with `--name` only: the engine's session parser rejects any
//! `user_type` other than `"msa"` (crates/horizon-client-render/src/auth.rs
//! at the pin) and its online-mode join call goes to Mojang's discovery
//! document, so an Ely.by token must not be dressed up as a Microsoft
//! session. Ely.by online-mode servers therefore still need an engine-side
//! Ely.by session service; that is NOT implemented here and is stated
//! openly in ACCOUNT-DOWNLOAD.md.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// OAuth scope the desktop launcher requests: Xbox Live sign-in plus the
/// refresh token (`launcher/src/account.rs` at the pin).
const MS_SCOPE: &str = "XboxLive.signin offline_access";
const MS_OAUTH: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const XBOX_USER: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_SERVICES: &str = "https://api.minecraftservices.com";
const ELY_AUTH: &str = "https://authserver.ely.by";

/// Renew the Minecraft token when less than this is left, as the desktop
/// launcher does before Play (docs/microsoft-account.md, "Refresh").
const RENEW_WHEN_LEFT: u64 = 3600;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Configuration: Ben's Azure app id, never in the repo.
// ---------------------------------------------------------------------------

/// Where Ben puts his Azure application (client) ID: a plain text file in
/// the external user folder, `config/microsoft-client-id.txt`, one line.
/// The shell creates the folder with instructions; the id itself is only
/// ever written by Ben on the phone (or injected at build time through the
/// `MINECRAFT_MSA_CLIENT_ID` compile-time variable, e.g. a GitHub Actions
/// variable -- still never committed). A client ID is public, but PRD
/// section 3 says it is not written in the repo, so it isn't.
pub fn client_id_config_path(external: &Path) -> PathBuf {
    external.join("config").join("microsoft-client-id.txt")
}

/// The configured Azure app id, if any: run-time environment first, then
/// Ben's config file, then the build-time variable. Empty, comment-only or
/// malformed values count as "not configured", never as a guessed id.
pub fn microsoft_client_id(external: &Path) -> Option<String> {
    let from_env = std::env::var("MINECRAFT_MSA_CLIENT_ID").ok();
    let from_file = fs::read_to_string(client_id_config_path(external)).ok();
    let from_build = option_env!("MINECRAFT_MSA_CLIENT_ID").map(str::to_owned);
    [from_env, from_file, from_build]
        .into_iter()
        .flatten()
        .find_map(|raw| parse_client_id(&raw))
}

/// First non-comment line that looks like an Azure GUID. Anything else
/// (the template text, a placeholder) is refused rather than sent to
/// Microsoft as a broken id.
fn parse_client_id(raw: &str) -> Option<String> {
    raw.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .filter(|line| is_guid(line))
        .map(str::to_owned)
}

fn is_guid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(len, part)| part.len() == *len && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Creates `config/` with instructions if Ben has not filled the id in yet.
/// Never overwrites a file Ben edited.
pub fn ensure_client_id_template(external: &Path) {
    let path = client_id_config_path(external);
    if path.exists() {
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let text = "\
# Minecraft: Microsoft sign-in configuration.
#
# Put YOUR Azure application (client) ID on its own line below this
# comment, then reopen the app. It is the GUID from your own Azure app
# registration (Microsoft Entra ID > App registrations; personal
# Microsoft accounts only; Authentication > Allow public client flows:
# Yes). The app also has to be approved by Mojang for the Minecraft API
# (https://aka.ms/mce-reviewappid) before sign-in can finish.
#
# Never use another app's client ID. This file stays on your phone; the
# ID is not part of the app or its source code.
#
# Example shape (not a real id):
# 00000000-0000-0000-0000-000000000000
";
    let _ = fs::write(&path, text);
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    Microsoft,
    ElyBy,
    Offline,
}

impl AccountKind {
    pub fn label(self) -> &'static str {
        match self {
            AccountKind::Microsoft => "Microsoft",
            AccountKind::ElyBy => "Ely.by",
            AccountKind::Offline => "Offline",
        }
    }
}

/// Public account data. No tokens ever live in this struct.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub kind: AccountKind,
    /// Player name as the profile (or the player, offline) spells it.
    pub name: String,
    /// Profile UUID without dashes, lowercase. Empty for offline accounts:
    /// the engine derives the offline UUID from the name itself.
    #[serde(default)]
    pub uuid: String,
}

impl Account {
    /// Stable key for the secrets store and for selection.
    pub fn id(&self) -> String {
        match self.kind {
            AccountKind::Offline => format!("offline:{}", self.name.to_lowercase()),
            AccountKind::Microsoft => format!("microsoft:{}", self.uuid),
            AccountKind::ElyBy => format!("elyby:{}", self.uuid),
        }
    }
}

/// What the sealed store keeps per account. Never logged, never in
/// `accounts.json`.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Secrets {
    /// Microsoft: long-lived refresh token (rotates on use).
    #[serde(default)]
    ms_refresh_token: String,
    /// Microsoft: Minecraft access token + expiry + Xbox user id.
    #[serde(default)]
    mc_access_token: String,
    #[serde(default)]
    mc_expires_at: u64,
    #[serde(default)]
    xuid: Option<String>,
    /// Microsoft: last entitlements answer and when it was given. Kept
    /// beside the tokens, as upstream, so no plain file can claim
    /// ownership. The download gate always re-asks the services; this is
    /// for display and for offline Play only.
    #[serde(default)]
    owns_java: bool,
    #[serde(default)]
    owns_checked_at: u64,
    /// Ely.by: session access token. The password is never stored.
    #[serde(default)]
    ely_access_token: String,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secrets(<hidden>)")
    }
}

#[derive(Default, Serialize, Deserialize)]
struct PublicStore {
    accounts: Vec<Account>,
    selected: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct SecretStore {
    /// Ely.by `clientToken`: one stable random token per install, as the
    /// Ely.by docs require it to stay the same for validation.
    #[serde(default)]
    ely_client_token: String,
    by_id: std::collections::BTreeMap<String, Secrets>,
}

/// The account store rooted in internal app storage.
pub struct AccountStore {
    dir: PathBuf,
    public: PublicStore,
    secrets: SecretStore,
}

impl AccountStore {
    /// Opens (creating if needed) `<internal>/accounts/`. A damaged public
    /// file is an error naming the file; a secrets file that will not
    /// unseal is an error too -- it is never silently overwritten, because
    /// that would sign everyone out without saying so.
    pub fn open(internal: &Path) -> Result<Self, String> {
        let dir = internal.join("accounts");
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let public = match fs::read(dir.join("accounts.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("accounts.json is damaged ({e}); remove it and sign in again"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => PublicStore::default(),
            Err(e) => return Err(format!("accounts.json: {e}")),
        };
        let secrets = match fs::read(dir.join("secrets.bin")) {
            Ok(bytes) => {
                let json = unseal(&dir, &bytes)?.ok_or(
                    "the saved sign-ins cannot be opened on this install; \
                     remove accounts/secrets.bin and accounts/secrets.key and sign in again",
                )?;
                serde_json::from_slice(&json)
                    .map_err(|_| "the saved sign-ins are damaged; sign in again".to_string())?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => SecretStore::default(),
            Err(e) => return Err(format!("secrets.bin: {e}")),
        };
        Ok(Self {
            dir,
            public,
            secrets,
        })
    }

    pub fn accounts(&self) -> &[Account] {
        &self.public.accounts
    }

    pub fn selected(&self) -> Option<&Account> {
        let id = self.public.selected.as_deref()?;
        self.public.accounts.iter().find(|a| a.id() == id)
    }

    pub fn select(&mut self, id: &str) -> Result<(), String> {
        if !self.public.accounts.iter().any(|a| a.id() == id) {
            return Err("that account is not signed in".into());
        }
        self.public.selected = Some(id.to_owned());
        self.save_public()
    }

    /// Adds or replaces an account (same id) and selects it. Refreshing
    /// an existing account keeps whoever was selected selected: a token
    /// renewal must never silently switch who plays.
    fn upsert(&mut self, account: Account, secrets: Secrets) -> Result<Account, String> {
        let id = account.id();
        let was_known = self.public.accounts.iter().any(|a| a.id() == id);
        self.public.accounts.retain(|a| a.id() != id);
        self.public.accounts.push(account.clone());
        if !was_known || self.public.selected.is_none() {
            self.public.selected = Some(id.clone());
        }
        self.secrets.by_id.insert(id, secrets);
        self.save_public()?;
        self.save_secrets()?;
        Ok(account)
    }

    /// Signs an account out locally. For Ely.by the token is also
    /// invalidated at Ely.by, best effort; a network failure there does
    /// not keep the account on the phone.
    pub fn sign_out(&mut self, id: &str) -> Result<(), String> {
        if let Some(secrets) = self.secrets.by_id.get(id)
            && !secrets.ely_access_token.is_empty()
            && !self.secrets.ely_client_token.is_empty()
        {
            let _ = post_json(
                &format!("{ELY_AUTH}/auth/invalidate"),
                &json!({
                    "accessToken": secrets.ely_access_token,
                    "clientToken": self.secrets.ely_client_token,
                }),
                None,
                "Ely.by",
            );
        }
        self.public.accounts.retain(|a| a.id() != id);
        self.secrets.by_id.remove(id);
        if self.public.selected.as_deref() == Some(id) {
            self.public.selected = self.public.accounts.first().map(Account::id);
        }
        self.save_public()?;
        self.save_secrets()
    }

    fn save_public(&self) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(&self.public).map_err(|e| e.to_string())?;
        write_private(&self.dir.join("accounts.json"), &json)
    }

    fn save_secrets(&self) -> Result<(), String> {
        let json = serde_json::to_vec(&self.secrets).map_err(|e| e.to_string())?;
        let sealed = seal(&self.dir, &json)?;
        write_private(&self.dir.join("secrets.bin"), &sealed)
    }

    fn secrets_of(&self, account: &Account) -> Option<&Secrets> {
        self.secrets.by_id.get(&account.id())
    }

    /// Last known ownership answer for display (Microsoft only). The
    /// download gate does not trust this; it re-asks the services.
    pub fn last_known_owns_java(&self, account: &Account) -> Option<(bool, u64)> {
        let secrets = self.secrets_of(account)?;
        (account.kind == AccountKind::Microsoft && secrets.owns_checked_at > 0)
            .then_some((secrets.owns_java, secrets.owns_checked_at))
    }

    // -- Offline -----------------------------------------------------------

    pub fn add_offline(&mut self, name: &str) -> Result<Account, String> {
        let name = validate_offline_name(name)?;
        self.upsert(
            Account {
                kind: AccountKind::Offline,
                name,
                uuid: String::new(),
            },
            Secrets::default(),
        )
    }

    // -- Ely.by ------------------------------------------------------------

    /// Signs in to Ely.by. `totp` is the two-factor code when Ely.by asked
    /// for one; without it a protected account returns
    /// [`ElyError::TwoFactorRequired`] so the menu can ask and retry.
    /// The password is used for this request only and never stored.
    pub fn sign_in_elyby(
        &mut self,
        username: &str,
        password: &str,
        totp: Option<&str>,
    ) -> Result<Account, ElyError> {
        let client_token = self.ely_client_token().map_err(ElyError::Failed)?;
        let password_field = match totp {
            Some(code) if !code.trim().is_empty() => format!("{password}:{}", code.trim()),
            _ => password.to_owned(),
        };
        let (status, v) = post_json(
            &format!("{ELY_AUTH}/auth/authenticate"),
            &json!({
                "username": username.trim(),
                "password": password_field,
                "clientToken": client_token,
                "requestUser": true,
            }),
            None,
            "Ely.by",
        )
        .map_err(ElyError::Failed)?;
        let account = ely_account_from(status, &v)?;
        let access = str_field(&v, "accessToken").ok_or_else(|| {
            ElyError::Failed("Ely.by signed in but sent no access token".into())
        })?;
        let secrets = Secrets {
            ely_access_token: access,
            ..Secrets::default()
        };
        self.upsert(account, secrets).map_err(ElyError::Failed)
    }

    /// Refreshes the stored Ely.by session (`/auth/refresh`); Ely.by
    /// rotates the access token. A refused refresh means sign in again.
    #[allow(dead_code)]
    pub fn refresh_elyby(&mut self, account: &Account) -> Result<(), String> {
        let client_token = self.ely_client_token()?;
        let current = self
            .secrets_of(account)
            .map(|s| s.ely_access_token.clone())
            .filter(|t| !t.is_empty())
            .ok_or("this Ely.by account has no saved session; sign in again")?;
        let (status, v) = post_json(
            &format!("{ELY_AUTH}/auth/refresh"),
            &json!({
                "accessToken": current,
                "clientToken": client_token,
                "requestUser": true,
            }),
            None,
            "Ely.by",
        )?;
        let refreshed = ely_account_from(status, &v).map_err(|e| e.message())?;
        let access = str_field(&v, "accessToken")
            .ok_or("Ely.by refreshed but sent no access token")?;
        let mut secrets = self.secrets_of(account).cloned().unwrap_or_default();
        secrets.ely_access_token = access;
        // The profile may have been renamed at Ely.by; keep the fresh one.
        self.upsert(refreshed, secrets)?;
        Ok(())
    }

    fn ely_client_token(&mut self) -> Result<String, String> {
        if self.secrets.ely_client_token.is_empty() {
            self.secrets.ely_client_token = random_hex(16)?;
            self.save_secrets()?;
        }
        Ok(self.secrets.ely_client_token.clone())
    }

    // -- Microsoft ---------------------------------------------------------

    /// Completes a device-code sign-in: polls until Ben finishes in the
    /// browser (or the code expires / `cancelled` fires), then runs the
    /// Xbox -> XSTS -> Minecraft -> entitlements -> profile chain and
    /// stores the account. `progress` receives short stage lines for the
    /// menu; tokens never appear in them.
    pub fn sign_in_microsoft(
        &mut self,
        client_id: &str,
        code: &DeviceCode,
        cancelled: &dyn Fn() -> bool,
        progress: &dyn Fn(&str),
    ) -> Result<Account, String> {
        progress("Waiting for Microsoft sign-in in the browser");
        let ms = wait_for_ms_tokens(client_id, code, cancelled)?;
        let (account, secrets) = microsoft_chain(&ms, progress)?;
        self.upsert(account, secrets)
    }

    /// Renews the Minecraft token from the stored refresh token when it
    /// has under an hour left (or `force`), re-checking ownership and
    /// profile. A rotated refresh token is saved even if a later step
    /// fails, as upstream does, so the next try can still recover.
    pub fn refresh_microsoft(
        &mut self,
        client_id: &str,
        account: &Account,
        force: bool,
        progress: &dyn Fn(&str),
    ) -> Result<Account, String> {
        let mut secrets = self
            .secrets_of(account)
            .cloned()
            .ok_or("this Microsoft account has no saved sign-in; sign in again")?;
        if !force && secrets.mc_expires_at > now().saturating_add(RENEW_WHEN_LEFT) {
            return Ok(account.clone());
        }
        if secrets.ms_refresh_token.is_empty() {
            return Err("Sign in again with Microsoft".into());
        }
        progress("Renewing the Microsoft sign-in");
        let ms = refresh_ms_tokens(client_id, &secrets.ms_refresh_token)?;
        secrets.ms_refresh_token = ms.refresh.clone();
        // Persist the rotation before the rest of the chain can fail.
        self.secrets.by_id.insert(account.id(), secrets.clone());
        let _ = self.save_secrets();
        let (fresh, mut fresh_secrets) = microsoft_chain(&ms, progress)?;
        fresh_secrets.ms_refresh_token = ms.refresh;
        self.upsert(fresh, fresh_secrets)
    }

    /// The download gate's question, asked fresh: does this Microsoft
    /// account own Java Edition right now? Renews the token first if due.
    /// Ely.by/offline accounts are refused here by construction -- they
    /// never unlock Mojang downloads.
    pub fn verify_owns_java(
        &mut self,
        client_id: Option<&str>,
        account: &Account,
        progress: &dyn Fn(&str),
    ) -> Result<bool, String> {
        if account.kind != AccountKind::Microsoft {
            return Err(format!(
                "a {} account cannot download Minecraft files; sign in with a \
                 Microsoft account that owns Java Edition, or import your own \
                 Java Edition files",
                account.kind.label()
            ));
        }
        let client_id = client_id.ok_or(
            "Microsoft sign-in is not configured yet (Azure app id missing; \
             see config/microsoft-client-id.txt)",
        )?;
        let account = self.refresh_microsoft(client_id, account, false, progress)?;
        let secrets = self
            .secrets_of(&account)
            .cloned()
            .ok_or("this Microsoft account has no saved sign-in; sign in again")?;
        progress("Checking Java Edition ownership");
        let owns = owns_java(&secrets.mc_access_token)?;
        let mut secrets = secrets;
        secrets.owns_java = owns;
        secrets.owns_checked_at = now();
        self.secrets.by_id.insert(account.id(), secrets);
        self.save_secrets()?;
        Ok(owns)
    }

    /// Launch arguments for the selected account, in the desktop
    /// launcher's shape: a read-once `--session-file` for Microsoft, or
    /// `--name` for Ely.by/offline. With no account, no arguments (the
    /// engine's own offline default). A Microsoft token that cannot be
    /// renewed because the network is down still launches by name when
    /// ownership was verified before -- offline play is never blocked by
    /// being offline, as upstream decided; the log line says so.
    pub fn launch_args(
        &mut self,
        internal: &Path,
        client_id: Option<&str>,
        log: &dyn Fn(&str),
    ) -> Vec<String> {
        let Some(account) = self.selected().cloned() else {
            return Vec::new();
        };
        match account.kind {
            AccountKind::Offline | AccountKind::ElyBy => {
                vec!["--name".to_owned(), account.name]
            }
            AccountKind::Microsoft => {
                let account = match client_id {
                    Some(id) => match self.refresh_microsoft(id, &account, false, &|_| {}) {
                        Ok(fresh) => fresh,
                        Err(e) => {
                            log(&format!(
                                "Microsoft session could not be renewed ({e}); \
                                 launching offline as {}",
                                account.name
                            ));
                            return vec!["--name".to_owned(), account.name];
                        }
                    },
                    None => account,
                };
                match self.write_session_file(internal, &account) {
                    Ok(path) => vec![
                        "--session-file".to_owned(),
                        path.to_string_lossy().into_owned(),
                    ],
                    Err(e) => {
                        log(&format!(
                            "session file could not be written ({e}); launching offline as {}",
                            account.name
                        ));
                        vec!["--name".to_owned(), account.name]
                    }
                }
            }
        }
    }

    /// The read-once session file, exactly the desktop launcher's format
    /// and hygiene: fresh random name, mode 0600, in a 0700 folder inside
    /// internal storage, stale files (older than the game's two-minute
    /// limit) swept first.
    fn write_session_file(&self, internal: &Path, account: &Account) -> Result<PathBuf, String> {
        let secrets = self
            .secrets_of(account)
            .ok_or("this Microsoft account has no saved sign-in")?;
        if secrets.mc_access_token.is_empty() {
            return Err("this Microsoft account has no Minecraft token yet".into());
        }
        let dir = internal.join("sessions");
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        }
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let stale = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > Duration::from_secs(120)));
                if stale {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        let path = dir.join(format!("session-{}.json", random_hex(12)?));
        let body = json!({
            "name": account.name,
            "uuid": account.uuid,
            "access_token": secrets.mc_access_token,
            "user_type": "msa",
            "xuid": secrets.xuid,
        });
        write_private_new(&path, body.to_string().as_bytes())?;
        Ok(path)
    }
}

/// Ely.by sign-in outcomes the menu must tell apart.
#[derive(Debug)]
pub enum ElyError {
    /// Account is protected by two-factor auth; ask for the TOTP code and
    /// call again with it.
    TwoFactorRequired,
    Failed(String),
}

impl ElyError {
    pub fn message(&self) -> String {
        match self {
            ElyError::TwoFactorRequired => {
                "This Ely.by account uses two-factor authentication; enter the code".into()
            }
            ElyError::Failed(msg) => msg.clone(),
        }
    }
}

fn ely_account_from(status: u16, v: &Value) -> Result<Account, ElyError> {
    if status != 200 {
        let message = str_field(v, "errorMessage").unwrap_or_default();
        if message.contains("two factor") {
            return Err(ElyError::TwoFactorRequired);
        }
        return Err(ElyError::Failed(match status {
            401 => "Ely.by refused the username or password".into(),
            429 => "Too many Ely.by sign-ins in a short time; wait a minute".into(),
            _ if message.is_empty() => format!("Ely.by sign-in failed (HTTP {status})"),
            _ => format!("Ely.by sign-in failed: {message}"),
        }));
    }
    let profile = v.get("selectedProfile");
    let (Some(uuid), Some(name)) = (
        profile.and_then(|p| str_field(p, "id")),
        profile.and_then(|p| str_field(p, "name")),
    ) else {
        return Err(ElyError::Failed(
            "Ely.by signed in but sent no Minecraft profile".into(),
        ));
    };
    Ok(Account {
        kind: AccountKind::ElyBy,
        name,
        uuid: uuid.replace('-', "").to_lowercase(),
    })
}

/// Vanilla offline names: 3-16 chars of letters, digits, underscore.
pub fn validate_offline_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if (3..=16).contains(&name.chars().count())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        Ok(name.to_owned())
    } else {
        Err("an offline name is 3-16 letters, digits or underscores".into())
    }
}

// ---------------------------------------------------------------------------
// Microsoft device-code flow (desktop launcher's flow, docs/microsoft-account.md)
// ---------------------------------------------------------------------------

/// What the menu shows Ben: type `user_code` at `verification_uri`.
pub struct DeviceCode {
    pub user_code: String,
    pub verification_uri: String,
    /// Seconds between polls, as Microsoft asked.
    pub interval: u64,
    /// Unix seconds when the code stops working.
    pub expires_at: u64,
    device_code: String,
}

impl std::fmt::Debug for DeviceCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceCode")
            .field("user_code", &self.user_code)
            .field("verification_uri", &self.verification_uri)
            .field("device_code", &"<hidden>")
            .finish()
    }
}

/// Starts the device-code flow. Without Ben's Azure app id this is never
/// called; the menu shows the configuration state instead.
pub fn begin_microsoft_sign_in(client_id: &str) -> Result<DeviceCode, String> {
    let (status, v) = post_form(
        &format!("{MS_OAUTH}/devicecode"),
        &[("client_id", client_id), ("scope", MS_SCOPE)],
        "Microsoft",
    )?;
    match (
        status,
        str_field(&v, "user_code"),
        str_field(&v, "device_code"),
    ) {
        (200, Some(user_code), Some(device_code)) => Ok(DeviceCode {
            user_code,
            verification_uri: str_field(&v, "verification_uri")
                .unwrap_or_else(|| "https://www.microsoft.com/link".into()),
            interval: v
                .get("interval")
                .and_then(Value::as_u64)
                .unwrap_or(5)
                .clamp(1, 60),
            expires_at: now().saturating_add(
                v.get("expires_in")
                    .and_then(Value::as_u64)
                    .unwrap_or(900)
                    .min(3600),
            ),
            device_code,
        }),
        _ => Err(oauth_error(&v)),
    }
}

struct MsTokens {
    access: String,
    refresh: String,
}

impl std::fmt::Debug for MsTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MsTokens(<hidden>)")
    }
}

enum Poll {
    Pending,
    SlowDown,
    Unreachable(String),
    Busy,
    Done(MsTokens),
}

fn poll_ms_tokens(client_id: &str, code: &DeviceCode) -> Result<Poll, String> {
    let sent = post_form(
        &format!("{MS_OAUTH}/token"),
        &[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", client_id),
            ("device_code", &code.device_code),
        ],
        "Microsoft",
    );
    let (status, v) = match sent {
        Ok(answer) => answer,
        Err(unreachable) => return Ok(Poll::Unreachable(unreachable)),
    };
    match v.get("error").and_then(Value::as_str) {
        Some("authorization_pending") => return Ok(Poll::Pending),
        Some("slow_down") => return Ok(Poll::SlowDown),
        _ if status == 429 || status >= 500 => return Ok(Poll::Busy),
        _ => {}
    }
    ms_tokens(status, &v).map(Poll::Done)
}

/// Polls as Microsoft asked until Ben finishes, the code expires, or the
/// menu cancels. Back-off mirrors the desktop launcher: `slow_down` adds
/// five seconds, unreachable/busy doubles up to a minute, a pending answer
/// returns to the base interval.
fn wait_for_ms_tokens(
    client_id: &str,
    code: &DeviceCode,
    cancelled: &dyn Fn() -> bool,
) -> Result<MsTokens, String> {
    let mut base = code.interval;
    let mut interval = base;
    let mut failed: Option<String> = None;
    loop {
        let until = std::time::Instant::now() + Duration::from_secs(interval);
        while std::time::Instant::now() < until {
            if cancelled() {
                return Err("Sign-in cancelled".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if now() > code.expires_at {
            return Err(failed.unwrap_or_else(|| "The sign-in code expired; start again".into()));
        }
        match poll_ms_tokens(client_id, code)? {
            Poll::Pending => {
                failed = None;
                interval = base;
            }
            Poll::SlowDown => {
                failed = None;
                base = (base + 5).min(60);
                interval = base;
            }
            Poll::Unreachable(why) => {
                failed = Some(why);
                interval = (interval * 2).min(60);
            }
            Poll::Busy => {
                failed = None;
                interval = (interval * 2).min(60);
            }
            Poll::Done(tokens) => return Ok(tokens),
        }
    }
}

fn refresh_ms_tokens(client_id: &str, refresh: &str) -> Result<MsTokens, String> {
    let (status, v) = post_form(
        &format!("{MS_OAUTH}/token"),
        &[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh),
            ("scope", MS_SCOPE),
        ],
        "Microsoft",
    )?;
    ms_tokens(status, &v)
}

fn ms_tokens(status: u16, v: &Value) -> Result<MsTokens, String> {
    match (
        status,
        str_field(v, "access_token"),
        str_field(v, "refresh_token"),
    ) {
        (200, Some(access), Some(refresh)) => Ok(MsTokens { access, refresh }),
        _ => Err(oauth_error(v)),
    }
}

/// OAuth error codes as messages. Unknown server text never reaches the
/// menu or the log, as upstream.
fn oauth_error(v: &Value) -> String {
    match v.get("error").and_then(Value::as_str) {
        Some("authorization_declined") => "Sign-in was declined in the browser".into(),
        Some("expired_token") => "The sign-in code expired; start again".into(),
        Some("bad_verification_code") => "The sign-in code was not recognised; start again".into(),
        Some("invalid_grant") => "Sign in again with Microsoft".into(),
        Some("invalid_client" | "unauthorized_client") => {
            "Microsoft refused this app's registration (client ID); check \
             config/microsoft-client-id.txt and that public client flows are allowed"
                .into()
        }
        _ => "Microsoft sign-in failed".into(),
    }
}

/// Xbox Live -> XSTS -> Minecraft token -> entitlements -> profile.
fn microsoft_chain(
    ms: &MsTokens,
    progress: &dyn Fn(&str),
) -> Result<(Account, Secrets), String> {
    progress("Signing in to Xbox Live");
    let (status, xbl) = post_json(
        XBOX_USER,
        &json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={}", ms.access),
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        }),
        None,
        "Xbox Live",
    )?;
    let xbl_token = str_field(&xbl, "Token")
        .filter(|_| status == 200)
        .ok_or("Xbox Live refused the sign-in")?;
    let (status, xsts) = post_json(
        XSTS,
        &json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT",
        }),
        None,
        "Xbox Live",
    )?;
    if let Some(code) = xsts.get("XErr").and_then(Value::as_u64) {
        return Err(xsts_error(code));
    }
    let claims = xsts.pointer("/DisplayClaims/xui/0");
    let (Some(xsts_token), Some(uhs)) = (
        str_field(&xsts, "Token").filter(|_| status == 200),
        claims.and_then(|c| str_field(c, "uhs")),
    ) else {
        return Err("Xbox Live refused the sign-in".into());
    };
    let xuid = claims.and_then(|c| str_field(c, "xid"));

    progress("Getting the Minecraft session");
    let (mc_token, expires_in) = minecraft_token(&format!("XBL3.0 x={uhs};{xsts_token}"))?;

    progress("Checking Java Edition ownership");
    let owns = owns_java(&mc_token)?;

    progress("Loading the Minecraft profile");
    let account = minecraft_profile(&mc_token)?.ok_or(
        "this Microsoft account has no Minecraft profile yet; \
         create one on minecraft.net first",
    )?;

    let secrets = Secrets {
        ms_refresh_token: ms.refresh.clone(),
        mc_access_token: mc_token,
        mc_expires_at: now().saturating_add(expires_in.min(7 * 86_400)),
        xuid,
        owns_java: owns,
        owns_checked_at: now(),
        ely_access_token: String::new(),
    };
    Ok((account, secrets))
}

fn xsts_error(code: u64) -> String {
    match code {
        2148916233 => "This Microsoft account has no Xbox profile yet; \
                       sign in once at xbox.com to create one, then try again"
            .into(),
        2148916235 => "Xbox Live is not available in your country or region".into(),
        2148916236 | 2148916237 => {
            "This account needs adult verification on xbox.com before it can play".into()
        }
        2148916238 => "This is a child account: an adult needs to add it to a \
                       Microsoft family first"
            .into(),
        _ => format!("Xbox Live refused the sign-in (error {code})"),
    }
}

/// `launcher/login` first, `login_with_xbox` as fallback -- the desktop
/// launcher's order at the pin (a fresh account's login_with_xbox token
/// names no profile). A 403 here is Mojang's app review gate.
fn minecraft_token(xtoken: &str) -> Result<(String, u64), String> {
    let lifetime = |v: &Value| v.get("expires_in").and_then(Value::as_u64).unwrap_or(86_400);
    if let Ok((200, v)) = post_json(
        &format!("{MC_SERVICES}/launcher/login"),
        &json!({ "xtoken": xtoken, "platform": "PC_LAUNCHER" }),
        None,
        "the Minecraft services",
    ) && let Some(token) = str_field(&v, "access_token")
    {
        return Ok((token, lifetime(&v)));
    }
    let (status, v) = post_json(
        &format!("{MC_SERVICES}/authentication/login_with_xbox"),
        &json!({ "identityToken": xtoken }),
        None,
        "the Minecraft services",
    )?;
    match (status, str_field(&v, "access_token")) {
        (200, Some(token)) => Ok((token, lifetime(&v))),
        (403, _) => Err(
            "The Minecraft services refused this app: its Azure app id is not \
             approved by Mojang yet (Minecraft API access review)"
                .into(),
        ),
        (429, _) => Err("Too many sign-ins in a short time; wait a minute".into()),
        _ => Err("The Minecraft services refused the sign-in".into()),
    }
}

/// Entitlements: `game_minecraft` or `product_minecraft` (Game Pass
/// included) means the account owns Java Edition.
fn owns_java(mc_token: &str) -> Result<bool, String> {
    let (status, v) = get_json(
        &format!("{MC_SERVICES}/entitlements/mcstore"),
        Some(mc_token),
        "the Minecraft services",
    )?;
    match status {
        200 => Ok(v
            .get("items")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items.iter().any(|i| {
                    matches!(
                        i.get("name").and_then(Value::as_str),
                        Some("game_minecraft" | "product_minecraft")
                    )
                })
            })),
        401 => Err("Sign in again with Microsoft".into()),
        _ => Err("Could not check which games this account owns".into()),
    }
}

fn minecraft_profile(mc_token: &str) -> Result<Option<Account>, String> {
    let (status, v) = get_json(
        &format!("{MC_SERVICES}/minecraft/profile"),
        Some(mc_token),
        "the Minecraft services",
    )?;
    match status {
        200 => {
            let (Some(uuid), Some(name)) = (str_field(&v, "id"), str_field(&v, "name")) else {
                return Err("Could not read the Minecraft profile".into());
            };
            Ok(Some(Account {
                kind: AccountKind::Microsoft,
                name,
                uuid: uuid.replace('-', "").to_lowercase(),
            }))
        }
        404 => Ok(None),
        401 => Err("Sign in again with Microsoft".into()),
        _ => Err("Could not read the Minecraft profile".into()),
    }
}

// ---------------------------------------------------------------------------
// HTTP (ureq, rustls + webpki roots -- the same TLS stack the engine uses;
// no native certs, which Android cannot provide to a hasCode=false app)
// ---------------------------------------------------------------------------

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .timeout_connect(Duration::from_secs(10))
        .user_agent(concat!("Minecraft/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// One JSON request. Returns (status, parsed body); a transport failure is
/// an error naming only the service, never the URL or body, so no token
/// can reach a log through an error string.
fn send_json(
    request: ureq::Request,
    body: Option<&Value>,
    service: &str,
) -> Result<(u16, Value), String> {
    let sent = match body {
        Some(body) => request
            .set("Content-Type", "application/json")
            .set("Accept", "application/json")
            .send_string(&body.to_string()),
        None => request.set("Accept", "application/json").call(),
    };
    read_json_response(sent, service)
}

fn post_json(
    url: &str,
    body: &Value,
    bearer: Option<&str>,
    service: &str,
) -> Result<(u16, Value), String> {
    let mut request = agent().post(url);
    if let Some(token) = bearer {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    send_json(request, Some(body), service)
}

fn get_json(url: &str, bearer: Option<&str>, service: &str) -> Result<(u16, Value), String> {
    let mut request = agent().get(url);
    if let Some(token) = bearer {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    send_json(request, None, service)
}

fn post_form(url: &str, fields: &[(&str, &str)], service: &str) -> Result<(u16, Value), String> {
    let sent = agent()
        .post(url)
        .set("Accept", "application/json")
        .send_form(fields);
    read_json_response(sent, service)
}

fn read_json_response(
    sent: Result<ureq::Response, ureq::Error>,
    service: &str,
) -> Result<(u16, Value), String> {
    let response = match sent {
        Ok(response) => response,
        // ureq surfaces 4xx/5xx as errors; the body still carries the
        // OAuth/XSTS/Ely.by error the callers map to messages.
        Err(ureq::Error::Status(_, response)) => response,
        Err(_) => return Err(format!("{service} could not be reached; check the connection")),
    };
    let status = response.status();
    let text = response
        .into_string()
        .map_err(|_| format!("{service} sent an unreadable answer"))?;
    let value = if text.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::Null)
    };
    Ok((status, value))
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

// ---------------------------------------------------------------------------
// Sealed secrets file (desktop launcher's fallback pattern)
// ---------------------------------------------------------------------------

const SEALED: &[u8] = b"MCSECv1\n";

fn seal(dir: &Path, json: &[u8]) -> Result<Vec<u8>, String> {
    use chacha20poly1305::{aead::Aead, KeyInit};
    let secret = install_secret(dir, true)?.expect("made");
    let key = file_key(&secret);
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let sealed = chacha20poly1305::ChaCha20Poly1305::new(&key)
        .encrypt(&nonce.into(), json)
        .map_err(|_| "the saved sign-ins could not be sealed".to_string())?;
    Ok([SEALED, &nonce, &sealed].concat())
}

fn unseal(dir: &Path, bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    use chacha20poly1305::{aead::Aead, KeyInit};
    let Some(rest) = bytes.strip_prefix(SEALED) else {
        return Ok(None);
    };
    let Some(secret) = install_secret(dir, false)? else {
        return Ok(None);
    };
    let Some((nonce, sealed)) = rest.split_at_checked(12) else {
        return Ok(None);
    };
    let nonce: [u8; 12] = nonce.try_into().expect("12 bytes");
    Ok(
        chacha20poly1305::ChaCha20Poly1305::new(&file_key(&secret))
            .decrypt(&nonce.into(), sealed)
            .ok(),
    )
}

/// SHA-256 of a constant plus the install secret, as upstream derives its
/// file key (there with the machine id too; Android internal storage is
/// already per-app, and the random secret is what a copied file lacks).
fn file_key(install_secret: &[u8; 32]) -> chacha20poly1305::Key {
    use sha2::Digest;
    let mut hash = sha2::Sha256::new();
    hash.update(b"minecraft-android account-secrets v1");
    hash.update(install_secret);
    hash.finalize()
}

fn install_secret(dir: &Path, make: bool) -> Result<Option<[u8; 32]>, String> {
    let path = dir.join("secrets.key");
    match fs::read(&path) {
        Ok(bytes) => <[u8; 32]>::try_from(bytes).map(Some).map_err(|_| {
            format!(
                "{} is damaged; remove it and secrets.bin and sign in again",
                path.display()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && make => {
            let mut secret = [0u8; 32];
            getrandom::fill(&mut secret).map_err(|e| e.to_string())?;
            write_private_new(&path, &secret)?;
            Ok(Some(secret))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whole-or-nothing private write: temp file beside the target (0600),
/// fsync, rename. A crash never leaves a half-written store.
fn write_private(path: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    write_private_new(&tmp, data)?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

fn write_private_new(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.write_all(data)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_id_must_be_a_guid() {
        assert_eq!(
            parse_client_id("# comment\n\n123e4567-e89b-12d3-a456-426614174000\n"),
            Some("123e4567-e89b-12d3-a456-426614174000".into())
        );
        assert_eq!(parse_client_id("# only the template\n"), None);
        assert_eq!(parse_client_id("isi-nanti"), None);
        assert_eq!(parse_client_id(""), None);
    }

    #[test]
    fn offline_names_follow_vanilla() {
        assert!(validate_offline_name("Ben_99").is_ok());
        assert!(validate_offline_name("ab").is_err());
        assert!(validate_offline_name("has space").is_err());
        assert!(validate_offline_name("seventeen_chars_x").is_err());
    }

    #[test]
    fn ely_two_factor_is_its_own_outcome() {
        let v = json!({
            "error": "ForbiddenOperationException",
            "errorMessage": "Account protected with two factor auth."
        });
        assert!(matches!(
            ely_account_from(401, &v),
            Err(ElyError::TwoFactorRequired)
        ));
    }
}
