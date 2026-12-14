// Simple Voice Chat for Horizon (server side), clean-room port.
// Original mod by henkelmax (All Rights Reserved): behaviour, config keys,
// commands and channel names mirrored from documented behaviour; no original
// code or assets. Horizon-only wire protocol (see voicechat-core crate).
// Permissions (original nodes): voicechat.listen / voicechat.speak /
// voicechat.groups default to everyone, voicechat.admin to ops. Horizon has
// permission levels but no per-node system, so equivalence is: listen/
// speak/groups impose no restriction (everyone, exactly the original
// default; there is no way to revoke them per-player here), and admin-gated
// actions (/voicechat test) require permission level >= 2 (ops). The
// original has no config toggles for these, so none were invented.
// Enhanced Groups (same author, server-only addon) hooks into this module
// through the pub(crate) `eg_*` functions; the two bundles ship together in
// one engine binary with TabTPS.
use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use voicechat_core::config::{EnhancedGroupsConfig, ServerConfig};
use voicechat_core::enhanced::{
    group_summary, instant_group_members, restore_persistent, serialize_persistent, AutoJoin,
    EnhancedState,
};
use voicechat_core::groups::{receivers, Groups, PlayerInfo, Route};
use voicechat_core::proto::*;
use voicechat_core::{uuid_string, Uuid, ZERO_UUID};

const WHITE: u32 = 0xFF_FFFF;
const GRAY: u32 = 0xAA_AAAA;
const RED: u32 = 0xFF_5555;
const GREEN: u32 = 0x55_FF55;

type Game<'a> = crate::game::Game<'a>;

#[derive(Clone)]
struct VoicePlayer {
    name: String,
    secret: Option<[u8; 16]>,
    addr: Option<SocketAddr>,
    muted: bool,
    disabled: bool,
    has_client: bool,
    joined: Instant,
    last_seen: Instant,
    permission: u8,
    mic_window_start: Instant,
    mic_count: u32,
    tcp_window_start: Instant,
    tcp_count: u32,
    force_kicked: bool,
}

struct Inner {
    cfg: ServerConfig,
    eg_cfg: EnhancedGroupsConfig,
    groups: Groups,
    eg: EnhancedState,
    players: HashMap<Uuid, VoicePlayer>,
    invites: HashMap<Uuid, (Uuid, Instant)>, // invited player -> (group, when)
    snapshot: Vec<PlayerInfo>,
    socket: Option<Arc<UdpSocket>>,
    started: bool,
    config_dir: PathBuf,
    summary_pending: Vec<Uuid>,
    last_keep_alive: Instant,
}

static STATE: OnceLock<Arc<Mutex<Inner>>> = OnceLock::new();
static NONCE: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);
static RUNNING: AtomicBool = AtomicBool::new(false);

fn state() -> Arc<Mutex<Inner>> {
    STATE
        .get_or_init(|| {
            Arc::new(Mutex::new(Inner {
                cfg: ServerConfig::default(),
                eg_cfg: EnhancedGroupsConfig::default(),
                groups: Groups::new(),
                eg: EnhancedState::default(),
                players: HashMap::new(),
                invites: HashMap::new(),
                snapshot: Vec::new(),
                socket: None,
                started: false,
                config_dir: PathBuf::new(),
                summary_pending: Vec::new(),
                last_keep_alive: Instant::now(),
            }))
        })
        .clone()
}

fn nonce() -> [u8; 12] {
    let n = NONCE.fetch_add(0x2545_f491_4f6c_dd1d, Ordering::Relaxed);
    let mut out = [0u8; 12];
    out[..8].copy_from_slice(&n.to_le_bytes());
    out[8..].copy_from_slice(&(n >> 32).to_le_bytes()[..4]);
    out
}

fn random_secret() -> [u8; 16] {
    let mut buf = [0u8; 16];
    // Read EXACTLY 16 bytes. A read_to_end on urandom never EOFs and
    // urandom never EOFs: that was the unbounded startup allocation that
    // grew RSS 1.2->2.9 GB and got Termux killed (r71).
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(&mut buf).is_ok() {
            return buf;
        }
    }
    // Fallback: time + pid xorshift (only if urandom is unavailable).
    let mut x = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678)
        ^ (std::process::id() as u64) << 32;
    for b in buf.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = x as u8;
    }
    buf
}

fn text(s: impl Into<String>, color: u32) -> horizon_client::text::Text {
    horizon_client::text::Text::colored(s.into(), color)
}

fn tell(game: &mut Game, uuid: Uuid, s: impl Into<String>, color: u32) {
    game.native_tell(uuid, text(s, color));
}

fn send_payload(game: &mut Game, uuid: Uuid, channel: &str, data: &[u8]) {
    let _ = game.native_send_custom_payload_to_player(uuid, channel, data);
}

/// State as seen by `viewer`: a hidden group's id is masked (ZERO) for
/// non-members so hidden groups are neither listed nor synced to outsiders.
fn player_state_for(inner: &Inner, uuid: Uuid, viewer: Uuid) -> Option<PlayerState> {
    let p = inner.players.get(&uuid)?;
    let group = inner.groups.group_of(uuid).unwrap_or(ZERO_UUID);
    let group = match inner.groups.get(group) {
        Some(g) if g.hidden && !g.members.contains(&viewer) => ZERO_UUID,
        _ => group,
    };
    Some(PlayerState {
        player: uuid,
        name: p.name.clone(),
        muted: p.muted,
        disabled: p.disabled,
        group,
        disconnected: !p.has_client,
    })
}

fn broadcast_state(game: &mut Game, inner: &Inner, uuid: Uuid) {
    let targets: Vec<Uuid> = inner
        .players
        .iter()
        .filter(|(_, p)| p.has_client)
        .map(|(u, _)| *u)
        .collect();
    for t in targets {
        if let Some(st) = player_state_for(inner, uuid, t) {
            send_payload(game, t, CH_PLAYER_STATE, &st.encode());
        }
    }
}

fn broadcast_group(game: &mut Game, inner: &Inner, group: Uuid) {
    if let Some(g) = inner.groups.get(group) {
        if g.hidden {
            return;
        }
        let data = g.info().encode();
        for (u, _p) in inner.players.iter().filter(|(_, p)| p.has_client) {
            send_payload(game, *u, CH_ADD_GROUP, &data);
        }
    }
}

fn broadcast_remove_group(game: &mut Game, inner: &Inner, group: Uuid) {
    let data = encode_uuid(group);
    for (u, _p) in inner.players.iter().filter(|(_, p)| p.has_client) {
        send_payload(game, *u, CH_REMOVE_GROUP, &data);
    }
}

fn send_joined(game: &mut Game, inner: &Inner, uuid: Uuid) {
    let group = inner.groups.group_of(uuid).unwrap_or(ZERO_UUID);
    send_payload(game, uuid, CH_JOINED_GROUP, &encode_uuid(group));
}

fn load_or_create(path: &PathBuf, default_text: &str) -> String {
    match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, default_text);
            default_text.to_owned()
        }
    }
}

fn save_eg_stores(inner: &Inner) {
    let dir = inner.config_dir.join("enhancedgroups");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(
        dir.join("persistent-groups.txt"),
        serialize_persistent(&inner.groups),
    );
    let _ = std::fs::write(dir.join("auto-join.txt"), inner.eg.serialize_auto_join());
}


// Internal startup memory guard (r71): independent thread, spawned before
// any init work, samples own RSS + MemAvailable for the first 180 s.
// Trip (RSS > 850 MB or MemAvailable < 1.4 GB) exits 70 so the wrapper
// falls back to the original engine instead of Android LMK killing Termux.
fn spawn_startup_memory_guard() {
    std::thread::spawn(|| {
        let start = Instant::now();
        let mut peak_kb = 0u64;
        while start.elapsed() < Duration::from_secs(180) {
            let rss_kb = std::fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|t| t.lines().find(|l| l.starts_with("VmRSS:"))
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|v| v.parse::<u64>().ok()))
                .unwrap_or(0);
            peak_kb = peak_kb.max(rss_kb);
            let avail_kb = std::fs::read_to_string("/proc/meminfo")
                .ok()
                .and_then(|t| t.lines().find(|l| l.starts_with("MemAvailable:"))
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|v| v.parse::<u64>().ok()))
                .unwrap_or(u64::MAX);
            if rss_kb > 850 * 1024 || avail_kb < 1400 * 1024 {
                eprintln!("[voicechat] startup memory guard trip: rss={} MB peak={} MB avail={} MB, exiting for wrapper fallback",
                    rss_kb / 1024, peak_kb / 1024, avail_kb / 1024);
                std::process::exit(70);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        eprintln!("[voicechat] startup memory guard ok: peak rss={} MB", peak_kb / 1024);
    });
}

pub(crate) fn init(game: &mut Game) {
    let arc = state();
    let mut inner = arc.lock().unwrap();
    if inner.started {
        return;
    }
    inner.started = true;
    spawn_startup_memory_guard();
    let config_dir = Game::native_config_dir().unwrap_or_else(|_| PathBuf::from("config"));
    inner.config_dir = config_dir.clone();
    let cfg_text = load_or_create(
        &config_dir.join("voicechat").join("voicechat-server.properties"),
        &ServerConfig::default().to_properties(),
    );
    inner.cfg = ServerConfig::parse(&cfg_text);
    let eg_text = load_or_create(
        &config_dir
            .join("enhancedgroups")
            .join("enhancedgroups.properties"),
        &EnhancedGroupsConfig::default().to_properties(),
    );
    inner.eg_cfg = EnhancedGroupsConfig::parse(&eg_text);
    // Migrate pre-parity EG key names in place (all values preserved).
    // Server properties are NOT rewritten: the non-original `enabled`
    // master switch is read from that file and never written back, so a
    // rewrite would silently drop it.
    let eg_canonical = inner.eg_cfg.to_properties();
    if eg_text != eg_canonical {
        let _ = std::fs::write(
            config_dir
                .join("enhancedgroups")
                .join("enhancedgroups.properties"),
            &eg_canonical,
        );
    }
    if inner.cfg.threaded_server_support {
        eprintln!("[voicechat] threaded_server_support=true ignored: Horizon game logic is single-threaded");
    }
    if !inner.cfg.use_natives {
        eprintln!("[voicechat] use_natives=false: no native libraries are used by this port either way");
    }
    inner.groups.seed(u128::from_le_bytes(random_secret()) as u128);
    if let Ok(t) = std::fs::read_to_string(
        config_dir
            .join("enhancedgroups")
            .join("persistent-groups.txt"),
    ) {
        restore_persistent(&mut inner.groups, &t);
    }
    if let Ok(t) = std::fs::read_to_string(config_dir.join("enhancedgroups").join("auto-join.txt"))
    {
        inner.eg = EnhancedState::parse_auto_join(&t);
    }
    if !inner.cfg.enabled {
        eprintln!("[voicechat] disabled in config");
        return;
    }
    let port = if inner.cfg.port < 0 {
        DEFAULT_PORT
    } else {
        inner.cfg.port as u16
    };
    let bind = if inner.cfg.bind_address.is_empty() || inner.cfg.bind_address == "*" {
        format!("0.0.0.0:{port}")
    } else {
        format!("{}:{port}", inner.cfg.bind_address)
    };
    match UdpSocket::bind(&bind) {
        Ok(sock) => {
            let sock = Arc::new(sock);
            inner.socket = Some(sock.clone());
            RUNNING.store(true, Ordering::Relaxed);
            std::thread::spawn(move || udp_loop(sock));
            eprintln!("[voicechat] voice server listening on UDP {bind}");
        }
        Err(e) => {
            eprintln!("[voicechat] could not bind UDP {bind}: {e}");
        }
    }
    let _ = game;
}

fn udp_loop(socket: Arc<UdpSocket>) {
    let mut buf = [0u8; 4096];
    while RUNNING.load(Ordering::Relaxed) {
        let (n, from) = match socket.recv_from(&mut buf) {
            Ok(v) => v,
            Err(_) => {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        };
        let data = buf[..n].to_vec();
        // Unauthenticated external ping (allow_pings): echo same-size reply.
        if let Some(ts) = decode_external_ping(&data) {
            let arc = state();
            let allowed = {
                let inner = arc.lock().unwrap();
                inner.cfg.enabled && inner.cfg.allow_pings
            };
            if allowed {
                let _ = socket.send_to(&encode_external_ping(ts), from);
            }
            continue;
        }
        let arc = state();
        // Resolve secret + snapshot under lock, send outside it.
        let mut sends: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
        {
            let mut inner = arc.lock().unwrap();
            let secrets: HashMap<Uuid, [u8; 16]> = inner
                .players
                .iter()
                .filter_map(|(u, p)| p.secret.map(|s| (*u, s)))
                .collect();
            let Some((sender, packet)) =
                decode_client_datagram(&data, |u| secrets.get(&u).copied())
            else {
                continue;
            };
            let cfg = inner.cfg.clone();
            if !cfg.enabled {
                continue;
            }
            if let Some(p) = inner.players.get_mut(&sender) {
                p.addr = Some(from);
                p.last_seen = Instant::now();
            }
            let secret_of = |inner: &Inner, u: Uuid| inner.players.get(&u).and_then(|p| p.secret);
            match packet {
                VoicePacket::Authenticate => {
                    if let Some(secret) = secret_of(&inner, sender) {
                        sends.push((
                            from,
                            encode_datagram(&secret, None, nonce(), &VoicePacket::AuthenticateAck),
                        ));
                    }
                }
                VoicePacket::ConnectionCheck => {
                    if let Some(secret) = secret_of(&inner, sender) {
                        sends.push((
                            from,
                            encode_datagram(
                                &secret,
                                None,
                                nonce(),
                                &VoicePacket::ConnectionCheckAck,
                            ),
                        ));
                    }
                }
                VoicePacket::Ping { ts } => {
                    if cfg.allow_pings {
                        if let Some(secret) = secret_of(&inner, sender) {
                            sends.push((
                                from,
                                encode_datagram(
                                    &secret,
                                    None,
                                    nonce(),
                                    &VoicePacket::Ping { ts },
                                ),
                            ));
                        }
                    }
                }
                VoicePacket::KeepAlive => {}
                VoicePacket::Mic {
                    seq,
                    whisper,
                    opus,
                } => {
                    // Simple rate limit: 100 mic packets/s per player.
                    let now = Instant::now();
                    let mut allowed = true;
                    if let Some(p) = inner.players.get_mut(&sender) {
                        if now.duration_since(p.mic_window_start) > Duration::from_secs(1) {
                            p.mic_window_start = now;
                            p.mic_count = 0;
                        }
                        p.mic_count += 1;
                        allowed = p.mic_count <= 100;
                    }
                    if !allowed || opus.len() > cfg.mtu_size.max(64) as usize {
                        continue;
                    }
                    let snapshot = inner.snapshot.clone();
                    let Some(speaker) = snapshot.iter().find(|p| p.uuid == sender).cloned()
                    else {
                        continue;
                    };
                    for (target, route) in
                        receivers(&speaker, whisper, &snapshot, &inner.groups, &cfg)
                    {
                        let (Some(secret), Some(addr)) = (
                            secret_of(&inner, target),
                            inner.players.get(&target).and_then(|p| p.addr),
                        ) else {
                            continue;
                        };
                        let packet = match route {
                            Route::Group => VoicePacket::GroupSound {
                                group: speaker.group.unwrap_or(ZERO_UUID),
                                speaker: sender,
                                seq,
                                opus: opus.clone(),
                            },
                            Route::Proximity => VoicePacket::PlayerSound {
                                speaker: sender,
                                seq,
                                distance: if whisper {
                                    cfg.whisper_distance
                                } else {
                                    cfg.max_voice_distance
                                },
                                opus: opus.clone(),
                            },
                        };
                        sends.push((addr, encode_datagram(&secret, None, nonce(), &packet)));
                    }
                }
                VoicePacket::LocationSound { at, seq, opus } => {
                    // Addon-style location sound: proximity to a world position.
                    let snapshot = inner.snapshot.clone();
                    let speaker = snapshot.iter().find(|p| p.uuid == sender).cloned();
                    if speaker.as_ref().map(|p| p.spectator).unwrap_or(false)
                        && !cfg.spectator_interaction
                    {
                        continue;
                    }
                    let speaker_dim = speaker.map(|p| p.dimension);
                    let range = if cfg.broadcast_range >= 0.0 {
                        (cfg.max_voice_distance as f64).max(cfg.broadcast_range as f64)
                    } else {
                        cfg.max_voice_distance as f64
                    };
                    for p in &snapshot {
                        if p.uuid == sender || p.disabled {
                            continue;
                        }
                        if p.spectator && !cfg.spectator_player_possession {
                            continue;
                        }
                        if Some(&p.dimension) != speaker_dim.as_ref() {
                            continue;
                        }
                        if voicechat_core::groups::dist(p.position, at) > range {
                            continue;
                        }
                        if let (Some(secret), Some(addr)) = (
                            secret_of(&inner, p.uuid),
                            inner.players.get(&p.uuid).and_then(|x| x.addr),
                        ) {
                            let packet = VoicePacket::LocationSound {
                                at,
                                seq,
                                opus: opus.clone(),
                            };
                            sends.push((addr, encode_datagram(&secret, None, nonce(), &packet)));
                        }
                    }
                }
                _ => {}
            }
        }
        for (addr, bytes) in sends {
            let _ = socket.send_to(&bytes, addr);
        }
    }
}

pub(crate) fn shutdown() {
    RUNNING.store(false, Ordering::Relaxed);
    let arc = state();
    if let Ok(inner) = arc.lock() {
        save_eg_stores(&inner);
    };
}

pub(crate) fn tick(game: &mut Game) {
    init(game);
    let arc = state();
    let players = game.native_server_players();
    let mut kicks: Vec<Uuid> = Vec::new();
    let mut summaries: Vec<(Uuid, Vec<String>)> = Vec::new();
    let mut keep_alives: Vec<(Arc<UdpSocket>, SocketAddr, Vec<u8>)> = Vec::new();
    {
        let mut inner = arc.lock().unwrap();
        if !inner.cfg.enabled {
            return;
        }
        // Refresh snapshot + player records.
        let mut snapshot = Vec::new();
        for p in &players {
            let entry = inner.players.entry(p.uuid).or_insert_with(|| VoicePlayer {
                name: p.name.clone(),
                secret: None,
                addr: None,
                muted: false,
                disabled: false,
                has_client: false,
                joined: Instant::now(),
                last_seen: Instant::now(),
                permission: p.permission,
                mic_window_start: Instant::now(),
                mic_count: 0,
                tcp_window_start: Instant::now(),
                tcp_count: 0,
                force_kicked: false,
            });
            entry.name = p.name.clone();
            entry.permission = p.permission;
            let (muted, disabled) = (entry.muted, entry.disabled);
            snapshot.push(PlayerInfo {
                uuid: p.uuid,
                name: p.name.clone(),
                dimension: p.dimension.clone(),
                position: p.position,
                group: inner.groups.group_of(p.uuid),
                muted,
                disabled,
                spectator: p.game_mode == 3,
                permission: p.permission,
            });
        }
        inner.snapshot = snapshot;
        // force_voice_chat: kick players without a voice client after timeout.
        if inner.cfg.force_voice_chat {
            let timeout = Duration::from_millis(inner.cfg.login_timeout.max(0) as u64);
            for p in &players {
                let kick = inner
                    .players
                    .get(&p.uuid)
                    .map(|vp| {
                        !vp.has_client && !vp.force_kicked && vp.joined.elapsed() > timeout
                    })
                    .unwrap_or(false);
                if kick {
                    if let Some(vp) = inner.players.get_mut(&p.uuid) {
                        vp.force_kicked = true; // kick once, not every tick
                    }
                    kicks.push(p.uuid);
                }
            }
        }
        // Server keep-alive to connected voice clients (keep_alive ms).
        if inner.cfg.keep_alive > 0
            && inner.last_keep_alive.elapsed()
                >= Duration::from_millis(inner.cfg.keep_alive as u64)
        {
            inner.last_keep_alive = Instant::now();
            if let Some(sock) = inner.socket.clone() {
                for vp in inner.players.values() {
                    if let (true, Some(secret), Some(addr)) =
                        (vp.has_client, vp.secret, vp.addr)
                    {
                        keep_alives.push((
                            sock.clone(),
                            addr,
                            encode_datagram(&secret, None, nonce(), &VoicePacket::KeepAlive),
                        ));
                    }
                }
            }
        }
        // Group summary for players who just connected voice.
        let pending = std::mem::take(&mut inner.summary_pending);
        if inner.eg_cfg.group_summary {
            for uuid in pending {
                let lines = group_summary(&inner.groups, &inner.snapshot.clone());
                if !lines.is_empty() {
                    summaries.push((uuid, lines));
                }
            }
        }
    }
    for (sock, addr, bytes) in keep_alives {
        let _ = sock.send_to(&bytes, addr);
    }
    for uuid in kicks {
        game.native_kick(
            uuid,
            &text("You need Simple Voice Chat to play on this server", RED),
        );
    }
    for (uuid, lines) in summaries {
        for line in lines {
            tell(game, uuid, line, GRAY);
        }
    }
}

pub(crate) fn on_logged_in(_game: &mut Game, player: Uuid, name: &str) {
    let arc = state();
    let mut inner = arc.lock().unwrap();
    inner.players.insert(
        player,
        VoicePlayer {
            name: name.to_owned(),
            secret: None,
            addr: None,
            muted: false,
            disabled: false,
            has_client: false,
            joined: Instant::now(),
            last_seen: Instant::now(),
            permission: 0,
            mic_window_start: Instant::now(),
            mic_count: 0,
            tcp_window_start: Instant::now(),
            tcp_count: 0,
            force_kicked: false,
        },
    );
}

pub(crate) fn on_logged_out(game: &mut Game, player: Uuid) {
    let arc = state();
    let mut inner = arc.lock().unwrap();
    let left_group = inner.groups.leave(player);
    inner.players.remove(&player);
    inner.invites.remove(&player);
    if let Some(gid) = left_group {
        if inner.groups.get(gid).is_none() {
            broadcast_remove_group(game, &inner, gid);
        }
    }
    // Tell remaining clients this player disconnected.
    let st = PlayerState {
        player,
        name: String::new(),
        muted: false,
        disabled: true,
        group: ZERO_UUID,
        disconnected: true,
    };
    let data = st.encode();
    let targets: Vec<Uuid> = inner
        .players
        .iter()
        .filter(|(_, p)| p.has_client)
        .map(|(u, _)| *u)
        .collect();
    for t in targets {
        send_payload(game, t, CH_PLAYER_STATE, &data);
    }
}

fn join_group_internal(
    game: &mut Game,
    inner: &mut Inner,
    player: Uuid,
    group: Uuid,
    password: &str,
    bypass: bool,
) -> Result<(), &'static str> {
    let old = inner.groups.join(player, group, password, bypass)?;
    if let Some(old_id) = old {
        if inner.groups.get(old_id).is_none() {
            broadcast_remove_group(game, inner, old_id);
        }
    }
    broadcast_group(game, inner, group);
    send_joined(game, inner, player);
    broadcast_state(game, inner, player);
    Ok(())
}

fn leave_group_internal(game: &mut Game, inner: &mut Inner, player: Uuid) {
    if let Some(old_id) = inner.groups.leave(player) {
        if inner.groups.get(old_id).is_none() {
            broadcast_remove_group(game, inner, old_id);
        }
    }
    send_joined(game, inner, player);
    broadcast_state(game, inner, player);
}

pub(crate) fn on_payload(game: &mut Game, player: Uuid, channel: &str, data: &[u8]) {
    if !channel.starts_with("voicechat:") {
        return;
    }
    init(game);
    let arc = state();
    let mut inner = arc.lock().unwrap();
    if !inner.cfg.enabled {
        return;
    }
    // tcp_rate_limit: max control-plane (TCP/plugin-channel) packets per
    // second per player; <= 0 means unlimited.
    {
        let limit = inner.cfg.tcp_rate_limit;
        if limit > 0 {
            let now = Instant::now();
            let mut over = false;
            if let Some(p) = inner.players.get_mut(&player) {
                if now.duration_since(p.tcp_window_start) > Duration::from_secs(1) {
                    p.tcp_window_start = now;
                    p.tcp_count = 0;
                }
                p.tcp_count += 1;
                over = p.tcp_count > limit as u32;
            }
            if over {
                return;
            }
        }
    }
    match channel {
        CH_REQUEST_SECRET => {
            if decode_request_secret(data).is_none() {
                return;
            }
            let secret = random_secret();
            let name = game
                .native_server_players()
                .into_iter()
                .find(|p| p.uuid == player)
                .map(|p| p.name)
                .unwrap_or_default();
            let entry = inner.players.entry(player).or_insert_with(|| VoicePlayer {
                name: name.clone(),
                secret: None,
                addr: None,
                muted: false,
                disabled: false,
                has_client: false,
                joined: Instant::now(),
                last_seen: Instant::now(),
                permission: 0,
                mic_window_start: Instant::now(),
                mic_count: 0,
                tcp_window_start: Instant::now(),
                tcp_count: 0,
                force_kicked: false,
            });
            entry.secret = Some(secret);
            entry.has_client = true;
            entry.name = name;
            let cfg = inner.cfg.clone();
            let (host, port) = cfg.client_voice_host();
            let msg = Secret {
                secret,
                port,
                player,
                codec: cfg.codec,
                mtu: cfg.mtu_size.clamp(64, 65535) as u16,
                max_distance: cfg.max_voice_distance,
                keep_alive_ms: cfg.keep_alive.max(0) as u32,
                groups_enabled: cfg.enable_groups,
                voice_host: host,
                allow_recording: cfg.allow_recording,
                whisper_distance: cfg.whisper_distance,
            };
            send_payload(game, player, CH_SECRET, &msg.encode());
            // Existing groups + player states.
            for info in inner.groups.visible_infos() {
                send_payload(game, player, CH_ADD_GROUP, &info.encode());
            }
            let states: Vec<PlayerState> = inner
                .players
                .keys()
                .filter_map(|u| player_state_for(&inner, *u, player))
                .collect();
            send_payload(game, player, CH_PLAYER_STATES, &PlayerState::encode_list(&states));
            broadcast_state(game, &inner, player);
            // Enhanced Groups: auto-join + summary on voice connect.
            if inner.groups.group_of(player).is_none() {
                if let Some(aj) = inner.eg.auto_join_for(player).cloned() {
                    if let Some(g) =
                        inner.groups.find_by_name(&aj.group_name).map(|g| g.id)
                    {
                        let _ =
                            join_group_internal(game, &mut inner, player, g, &aj.password, false);
                    }
                }
            }
            if !inner.summary_pending.contains(&player) {
                inner.summary_pending.push(player);
            }
        }
        CH_UPDATE_STATE => {
            if let Some((muted, disabled)) = decode_update_state(data) {
                if let Some(p) = inner.players.get_mut(&player) {
                    p.muted = muted;
                    p.disabled = disabled;
                }
                broadcast_state(game, &inner, player);
            }
        }
        CH_CREATE_GROUP => {
            if !inner.cfg.enable_groups {
                return;
            }
            if let Some((name, password, kind)) = decode_create_group(data) {
                let kind = forced_kind(&inner, kind);
                let gid = inner.groups.create(
                    &name,
                    kind,
                    if password.is_empty() { None } else { Some(password) },
                    false,
                    false,
                );
                let _ = join_group_internal(game, &mut inner, player, gid, "", true);
            }
        }
        CH_SET_GROUP => {
            if !inner.cfg.enable_groups {
                return;
            }
            if let Some((group, password)) = decode_set_group(data) {
                let invited = inner
                    .invites
                    .get(&player)
                    .map(|(g, when)| *g == group && when.elapsed() < Duration::from_secs(120))
                    .unwrap_or(false);
                match join_group_internal(game, &mut inner, player, group, &password, invited) {
                    Ok(()) => {
                        inner.invites.remove(&player);
                    }
                    Err(reason) => tell(game, player, reason, RED),
                }
            }
        }
        CH_LEAVE_GROUP => leave_group_internal(game, &mut inner, player),
        _ => {}
    }
}

/// force_group_type applies only to GUI-created groups (CH_CREATE_GROUP).
/// Persistent/instant groups keep their explicitly chosen/default type.
fn forced_kind(inner: &Inner, kind: GroupType) -> GroupType {
    match inner.eg_cfg.force_group_type.to_ascii_uppercase().as_str() {
        "NORMAL" => GroupType::Normal,
        "OPEN" => GroupType::Open,
        "ISOLATED" => GroupType::Isolated,
        _ => kind,
    }
}

pub(crate) fn register_commands(commands: &mut Vec<horizon_client::mod_api::NativeCommand>) {
    use horizon_client::mod_api::NativeCommand;
    for usage in [
        "voicechat",
        "voicechat help",
        "voicechat test <player:player>",
        "voicechat invite <player:player>",
        "voicechat join <group:word>",
        "voicechat leave",
    ] {
        commands.push(NativeCommand::new(usage));
    }
}

fn feedback(game: &mut Game, s: impl Into<String>, color: u32) {
    game.native_feedback(text(s, color));
}

/// Returns true if the command was ours.
pub(crate) fn perform_command(game: &mut Game, player: Uuid, permission: u8, command: &str) -> bool {
    let parts: Vec<&str> = command.split_whitespace().collect();
    if parts.first() != Some(&"voicechat") {
        return false;
    }
    init(game);
    let arc = state();
    let mut inner = arc.lock().unwrap();
    // voicechat.groups = everyone; voicechat.admin = ops (level >= 2).
    match parts.get(1).copied() {
        None | Some("help") => {
            feedback(game, "Simple Voice Chat commands:", GREEN);
            feedback(game, "/voicechat help - show this help", GRAY);
            feedback(game, "/voicechat test <player> - test a player's voice chat connection", GRAY);
            feedback(game, "/voicechat invite <player> - invite a player to your group", GRAY);
            feedback(game, "/voicechat join <group> - join a group by name or id", GRAY);
            feedback(game, "/voicechat leave - leave your group", GRAY);
        }
        Some("leave") => {
            if inner.groups.group_of(player).is_none() {
                feedback(game, "You are not in a group", RED);
            } else {
                leave_group_internal(game, &mut inner, player);
                feedback(game, "You left the group", GREEN);
            }
        }
        Some("join") => {
            if !inner.cfg.enable_groups {
                feedback(game, "Groups are disabled on this server", RED);
                return true;
            }
            let name = parts[2..].join(" ");
            match inner.groups.find_by_name_or_id(&name).map(|g| (g.id, g.name.clone())) {
                Some((gid, gname)) => {
                    let invited = inner
                        .invites
                        .get(&player)
                        .map(|(g, when)| *g == gid && when.elapsed() < Duration::from_secs(120))
                        .unwrap_or(false);
                    match join_group_internal(game, &mut inner, player, gid, "", invited) {
                        Ok(()) => {
                            inner.invites.remove(&player);
                            feedback(game, format!("Joined group {gname}"), GREEN)
                        }
                        Err(r) => feedback(game, r, RED),
                    }
                }
                None => feedback(game, "Group does not exist", RED),
            }
        }
        Some("invite") => {
            if !inner.cfg.enable_groups {
                feedback(game, "Groups are disabled on this server", RED);
                return true;
            }
            let target_name = parts.get(2).copied().unwrap_or("");
            let target = inner
                .players
                .iter()
                .find(|(_, p)| p.name.eq_ignore_ascii_case(target_name))
                .map(|(u, _)| *u);
            match (inner.groups.group_of(player), target) {
                (Some(_), Some(t)) if t == player => {
                    feedback(game, "You cannot invite yourself", RED)
                }
                (Some(gid), Some(t)) => {
                    inner.invites.insert(t, (gid, Instant::now()));
                    let gname = inner
                        .groups
                        .get(gid)
                        .map(|g| g.name.clone())
                        .unwrap_or_default();
                    let sender = inner
                        .players
                        .get(&player)
                        .map(|p| p.name.clone())
                        .unwrap_or_default();
                    // Original sends a clickable [Accept]; Horizon's Text
                    // API here exposes colored text only (no click event),
                    // so the accept command (by group id, unambiguous for
                    // hidden/password groups) is spelled out instead.
                    tell(
                        game,
                        t,
                        format!(
                            "{sender} invited you to join the voice chat group '{gname}'. [Accept] /voicechat join {}",
                            uuid_string(gid)
                        ),
                        GREEN,
                    );
                    feedback(game, format!("Invited {target_name}"), GREEN);
                }
                (None, _) => feedback(game, "You are not in a group", RED),
                (_, None) => feedback(game, "Player not found", RED),
            }
        }
        Some("test") => {
            // voicechat.admin: ops only.
            if permission < 2 {
                feedback(game, "You do not have permission to use this command", RED);
                return true;
            }
            let target_name = parts.get(2).copied().unwrap_or("");
            let info = inner
                .players
                .iter()
                .find(|(_, p)| p.name.eq_ignore_ascii_case(target_name))
                .map(|(_, p)| (p.has_client, p.addr.is_some(), p.disabled));
            match info {
                Some((true, true, false)) => {
                    feedback(game, format!("{target_name}'s voice chat is connected"), GREEN)
                }
                Some((true, true, true)) => feedback(
                    game,
                    format!("{target_name}'s voice chat is connected but disabled"),
                    RED,
                ),
                Some((true, false, _)) => feedback(
                    game,
                    format!("{target_name} has the mod but no voice connection (UDP port blocked?)"),
                    RED,
                ),
                Some(_) => feedback(game, format!("{target_name} does not have voice chat"), RED),
                None => feedback(game, "Player not found", RED),
            }
        }
        _ => feedback(game, "Unknown subcommand. Use /voicechat help", RED),
    }
    true
}

// ---- Enhanced Groups API (called by the enhancedgroups bundle) -----------

pub(crate) fn eg_register_commands(commands: &mut Vec<horizon_client::mod_api::NativeCommand>) {
    use horizon_client::mod_api::NativeCommand;
    for usage in [
        "instantgroup",
        "instantgroup <range:integer>",
        "persistentgroup list",
        "persistentgroup remove <name:word>",
        "persistentgroup add <name:word>",
        "persistentgroup add <name:word> <type:word>",
        "persistentgroup add <name:word> <type:word> <hidden:boolean>",
        "persistentgroup add <name:word> <type:word> <hidden:boolean> <password:word>",
        "autojoingroup set <group:word>",
        "autojoingroup set <group:word> <password:word>",
        "autojoingroup remove",
        "autojoingroup global set <group:word>",
        "autojoingroup global set <group:word> <password:word>",
        "autojoingroup global remove",
        "autojoingroup global force <force:boolean>",
        "forcejoingroup <player:player>",
    ] {
        commands.push(NativeCommand::new(usage));
    }
}

pub(crate) fn eg_perform_command(
    game: &mut Game,
    player: Uuid,
    permission: u8,
    command: &str,
) -> bool {
    let parts: Vec<&str> = command.split_whitespace().collect();
    let Some(root) = parts.first().copied() else {
        return false;
    };
    if !matches!(
        root,
        "instantgroup" | "persistentgroup" | "autojoingroup" | "forcejoingroup"
    ) {
        return false;
    }
    init(game);
    let arc = state();
    let mut inner = arc.lock().unwrap();
    let cfg = inner.eg_cfg.clone();
    if !inner.cfg.enable_groups {
        feedback(game, "Groups are disabled on this server", RED);
        return true;
    }
    match root {
        "instantgroup" => {
            if !cfg.perm_instantgroup.allows(permission) {
                feedback(game, "You do not have permission to use this command", RED);
                return true;
            }
            let range = match parts.get(1) {
                Some(v) => match v.parse::<i64>() {
                    Ok(r) if r > 0 => r as f64,
                    _ => {
                        feedback(game, "Range must be a positive number", RED);
                        return true;
                    }
                },
                None => cfg.default_instant_group_range as f64,
            };
            let snapshot = inner.snapshot.clone();
            let Some(sender) = snapshot.iter().find(|p| p.uuid == player).cloned() else {
                feedback(game, "You are not in the world", RED);
                return true;
            };
            let members = instant_group_members(&sender, &snapshot, range);
            if members.len() < 2 {
                feedback(game, "No nearby players without a group", RED);
                return true;
            }
            let gid = inner.groups.create(
                &cfg.instant_group_name,
                GroupType::Normal,
                None,
                false,
                false,
            );
            for m in &members {
                let _ = join_group_internal(game, &mut inner, *m, gid, "", true);
            }
            feedback(
                game,
                format!("Created instant group with {} players", members.len()),
                GREEN,
            );
        }
        "persistentgroup" => {
            if !cfg.perm_persistentgroup.allows(permission) {
                feedback(game, "You do not have permission to use this command", RED);
                return true;
            }
            match parts.get(1).copied() {
                Some("list") => {
                    let names: Vec<String> = inner
                        .groups
                        .by_id
                        .values()
                        .filter(|g| g.persistent)
                        .map(|g| {
                            format!(
                                "{} ({}{}, {} members, id {})",
                                g.name,
                                g.kind.name(),
                                if g.hidden { ", hidden" } else { "" },
                                g.members.len(),
                                uuid_string(g.id)
                            )
                        })
                        .collect();
                    if names.is_empty() {
                        feedback(game, "No persistent groups", GRAY);
                    } else {
                        for n in names {
                            feedback(game, n, GRAY);
                        }
                    }
                }
                Some("remove") => {
                    let name = parts.get(2).copied().unwrap_or("");
                    match inner
                        .groups
                        .find_by_name_or_id(name)
                        .filter(|g| g.persistent)
                        .map(|g| g.id)
                    {
                        Some(gid) => {
                            let members: Vec<Uuid> = inner
                                .groups
                                .get(gid)
                                .map(|g| g.members.iter().copied().collect())
                                .unwrap_or_default();
                            inner.groups.remove(gid);
                            broadcast_remove_group(game, &inner, gid);
                            for m in members {
                                send_joined(game, &inner, m);
                                broadcast_state(game, &inner, m);
                            }
                            save_eg_stores(&inner);
                            feedback(game, format!("Removed persistent group {name}"), GREEN);
                        }
                        None => feedback(game, "Persistent group does not exist", RED),
                    }
                }
                Some("add") => {
                    let name = parts.get(2).copied().unwrap_or("");
                    if name.is_empty() || inner.groups.find_by_name(name).is_some() {
                        feedback(game, "A group with that name already exists", RED);
                        return true;
                    }
                    let kind = match parts.get(3) {
                        Some(v) => match GroupType::parse(v) {
                            Some(k) => k,
                            None => {
                                feedback(
                                    game,
                                    "Group type must be normal, open or isolated",
                                    RED,
                                );
                                return true;
                            }
                        },
                        None => GroupType::Normal,
                    };
                    let hidden = match parts.get(4).copied() {
                        None | Some("false") => false,
                        Some("true") => true,
                        Some(_) => {
                            feedback(game, "Hidden must be true or false", RED);
                            return true;
                        }
                    };
                    let password = parts.get(5).map(|v| v.to_string());
                    let gid = inner.groups.create(name, kind, password, true, hidden);
                    broadcast_group(game, &inner, gid);
                    save_eg_stores(&inner);
                    feedback(game, format!("Created persistent group {name}"), GREEN);
                }
                _ => feedback(
                    game,
                    "Usage: /persistentgroup list|remove <name>|add <name> [normal|open|isolated] [hidden] [password]",
                    GRAY,
                ),
            }
        }
        "autojoingroup" => {
            let global = parts.get(1).copied() == Some("global");
            let perm = if global {
                cfg.perm_autojoingroup_global
            } else {
                cfg.perm_autojoingroup
            };
            if !perm.allows(permission) {
                feedback(game, "You do not have permission to use this command", RED);
                return true;
            }
            let idx = if global { 2 } else { 1 };
            match parts.get(idx).copied() {
                Some("set") => {
                    let name = parts.get(idx + 1).copied().unwrap_or("");
                    let password = parts.get(idx + 2).copied().unwrap_or("").to_owned();
                    let canonical = inner
                        .groups
                        .find_by_name_or_id(name)
                        .filter(|g| g.persistent)
                        .map(|g| g.name.clone());
                    let Some(canonical) = canonical else {
                        feedback(game, "Auto join only works with persistent groups", RED);
                        return true;
                    };
                    let aj = AutoJoin {
                        group_name: canonical.clone(),
                        password,
                    };
                    if global {
                        inner.eg.global_auto_join = Some(aj);
                    } else {
                        inner.eg.auto_join.insert(player, aj);
                    }
                    save_eg_stores(&inner);
                    feedback(game, format!("Auto join group set to {canonical}"), GREEN);
                }
                Some("remove") => {
                    if global {
                        inner.eg.global_auto_join = None;
                        inner.eg.global_force = false;
                    } else {
                        inner.eg.auto_join.remove(&player);
                    }
                    save_eg_stores(&inner);
                    feedback(game, "Auto join group removed", GREEN);
                }
                Some("force") if global => {
                    inner.eg.global_force =
                        parts.get(idx + 1).map(|v| *v == "true").unwrap_or(false);
                    save_eg_stores(&inner);
                    feedback(
                        game,
                        format!("Global auto join forced: {}", inner.eg.global_force),
                        GREEN,
                    );
                }
                _ => feedback(
                    game,
                    "Usage: /autojoingroup set <group> [password] | remove | global set|remove|force",
                    GRAY,
                ),
            }
        }
        "forcejoingroup" => {
            if !cfg.perm_forcejoingroup.allows(permission) {
                feedback(game, "You do not have permission to use this command", RED);
                return true;
            }
            let target_name = parts.get(1).copied().unwrap_or("");
            let target = inner
                .players
                .iter()
                .find(|(_, p)| p.name.eq_ignore_ascii_case(target_name))
                .map(|(u, _)| *u);
            match (inner.groups.group_of(player), target) {
                (Some(gid), Some(t)) => {
                    match join_group_internal(game, &mut inner, t, gid, "", true) {
                        Ok(()) => feedback(
                            game,
                            format!("Forced {target_name} into your group"),
                            GREEN,
                        ),
                        Err(r) => feedback(game, r, RED),
                    }
                }
                (None, _) => feedback(game, "You are not in a group", RED),
                (_, None) => feedback(game, "Player not found", RED),
            }
        }
        _ => unreachable!(),
    }
    true
}
