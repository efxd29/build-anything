// ZaRust custom cape relay (server side, R74).
//
// A ZaRust client announces its custom cape's SHA-256 and uploads the container
// (<=512 KiB, cape-layout frames) in 24 KiB chunks on the `zarust:cape` channel.
// This module caches containers by hash (bounded), tells every other player who
// wears what (roster), and serves the cached container to whoever asks (want).
// Clients cache by hash on disk, so a cape crosses the wire once per device.
// Stock Horizon/Java/Bedrock clients never speak this channel: they see the
// profile cape, exactly as without this module. Nothing is persisted to disk;
// a server restart re-learns capes as wearers announce again on join.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

type Game<'a> = crate::game::Game<'a>;

const CHANNEL: &str = "zarust:cape";
const MAX_CONTAINER: usize = 512 * 1024;
const CHUNK_DATA: usize = 24_000;
/// Cached containers at most (32 x 512 KiB worst case = 16 MiB; real capes are far
/// smaller, and the oldest goes first).
const MAX_CACHED: usize = 32;

const MSG_ANNOUNCE: u8 = 0x01;
const MSG_CHUNK_UP: u8 = 0x02;
const MSG_ROSTER: u8 = 0x03;
const MSG_CHUNK_DOWN: u8 = 0x04;
const MSG_WANT: u8 = 0x05;

#[derive(Default)]
struct Inner {
    /// Wearer UUID -> (hash, total) of the cape they announced.
    wearers: HashMap<u128, ([u8; 32], usize)>,
    /// Hash -> container, oldest first for eviction.
    cache: Vec<([u8; 32], Vec<u8>)>,
    /// Uploads still arriving, by wearer.
    parts: HashMap<u128, Assembly>,
}

struct Assembly {
    hash: [u8; 32],
    total: usize,
    parts: Vec<Option<Vec<u8>>>,
    have: usize,
}

static STATE: OnceLock<Mutex<Inner>> = OnceLock::new();

fn state() -> &'static Mutex<Inner> {
    STATE.get_or_init(|| Mutex::new(Inner::default()))
}

fn chunk_count(total: usize) -> usize {
    total.div_ceil(CHUNK_DATA).max(1)
}

fn send(game: &mut Game, uuid: u128, data: &[u8]) {
    let _ = game.native_send_custom_payload_to_player(uuid, CHANNEL, data);
}

fn roster_msg(wearer: u128, hash: &[u8; 32], total: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 16 + 32 + 4);
    out.push(MSG_ROSTER);
    out.extend_from_slice(&wearer.to_be_bytes());
    out.extend_from_slice(hash);
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out
}

/// Tells every online player except `except` about `wearer`'s cape.
fn broadcast_roster(game: &mut Game, wearer: u128, hash: &[u8; 32], total: usize) {
    let msg = roster_msg(wearer, hash, total);
    for player in game.native_server_players() {
        if player.uuid != wearer {
            send(game, player.uuid, &msg);
        }
    }
}

pub fn on_logged_in(game: &mut Game, player: u128) {
    // The joiner learns who already wears a custom cape; containers follow on want
    // (or not at all, when the joiner's disk cache already has the hash).
    let known: Vec<(u128, [u8; 32], usize)> = {
        let inner = state().lock().unwrap();
        inner
            .wearers
            .iter()
            .filter(|(uuid, _)| **uuid != player)
            .map(|(uuid, (hash, total))| (*uuid, *hash, *total))
            .collect()
    };
    for (wearer, hash, total) in known {
        send(game, player, &roster_msg(wearer, &hash, total));
    }
}

pub fn on_logged_out(game: &mut Game, player: u128) {
    let removed = {
        let mut inner = state().lock().unwrap();
        inner.parts.remove(&player);
        inner.wearers.remove(&player)
    };
    if removed.is_some() {
        broadcast_roster(game, player, &[0u8; 32], 0);
    }
}

pub fn on_payload(game: &mut Game, player: u128, channel: &str, data: &[u8]) {
    if channel != CHANNEL {
        return;
    }
    let Some((&kind, rest)) = data.split_first() else {
        return;
    };
    match kind {
        MSG_ANNOUNCE if rest.len() == 32 + 4 => {
            let hash: [u8; 32] = rest[0..32].try_into().unwrap();
            let total = u32::from_le_bytes(rest[32..36].try_into().unwrap()) as usize;
            if total == 0 {
                let removed = {
                    let mut inner = state().lock().unwrap();
                    inner.parts.remove(&player);
                    inner.wearers.remove(&player)
                };
                if removed.is_some() {
                    broadcast_roster(game, player, &[0u8; 32], 0);
                }
                return;
            }
            if total > MAX_CONTAINER {
                return;
            }
            let cached = {
                let mut inner = state().lock().unwrap();
                inner.wearers.insert(player, (hash, total));
                let cached = inner.cache.iter().any(|(h, _)| *h == hash);
                if !cached {
                    inner.parts.insert(
                        player,
                        Assembly {
                            hash,
                            total,
                            parts: vec![None; chunk_count(total)],
                            have: 0,
                        },
                    );
                }
                cached
            };
            // Roster goes out at once; receivers with the hash cached show the cape
            // immediately, the rest ask (want) and get chunks when the upload lands
            // or from cache right away.
            broadcast_roster(game, player, &hash, total);
            let _ = cached;
        }
        MSG_CHUNK_UP if rest.len() >= 32 + 2 + 2 => {
            let hash: [u8; 32] = rest[0..32].try_into().unwrap();
            let index = u16::from_le_bytes(rest[32..34].try_into().unwrap()) as usize;
            let count = u16::from_le_bytes(rest[34..36].try_into().unwrap()) as usize;
            let chunk = &rest[36..];
            let complete = {
                let mut inner = state().lock().unwrap();
                let Some(assembly) = inner.parts.get_mut(&player) else {
                    return;
                };
                if assembly.hash != hash
                    || count != assembly.parts.len()
                    || index >= count
                    || chunk.len() > CHUNK_DATA
                {
                    return;
                }
                let expected = if index + 1 == count {
                    assembly.total - index * CHUNK_DATA
                } else {
                    CHUNK_DATA
                };
                if chunk.len() != expected {
                    return;
                }
                if assembly.parts[index].is_none() {
                    assembly.have += 1;
                }
                assembly.parts[index] = Some(chunk.to_vec());
                if assembly.have < count {
                    None
                } else {
                    let mut whole = Vec::with_capacity(assembly.total);
                    for part in assembly.parts.iter() {
                        whole.extend_from_slice(part.as_ref().unwrap());
                    }
                    inner.parts.remove(&player);
                    // The hash gates everything: a container that is not what was
                    // announced is dropped, never relayed.
                    if sha256(&whole) != hash {
                        inner.wearers.remove(&player);
                        None
                    } else {
                        inner.cache.retain(|(h, _)| *h != hash);
                        inner.cache.push((hash, whole));
                        while inner.cache.len() > MAX_CACHED {
                            inner.cache.remove(0);
                        }
                        Some(hash)
                    }
                }
            };
            if let Some(hash) = complete {
                // Upload landed: re-announce so wanters ask again and get served.
                let total = {
                    let inner = state().lock().unwrap();
                    inner.wearers.get(&player).map(|(_, t)| *t).unwrap_or(0)
                };
                if total > 0 {
                    broadcast_roster(game, player, &hash, total);
                }
            }
        }
        MSG_WANT if rest.len() == 32 => {
            let hash: [u8; 32] = rest[0..32].try_into().unwrap();
            let found = {
                let inner = state().lock().unwrap();
                let wearer = inner
                    .wearers
                    .iter()
                    .find(|(_, (h, _))| *h == hash)
                    .map(|(uuid, _)| *uuid);
                let container = inner
                    .cache
                    .iter()
                    .find(|(h, _)| *h == hash)
                    .map(|(_, bytes)| bytes.clone());
                wearer.zip(container)
            };
            if let Some((wearer, container)) = found {
                let count = chunk_count(container.len());
                for index in 0..count {
                    let start = index * CHUNK_DATA;
                    let end = (start + CHUNK_DATA).min(container.len());
                    let mut out = Vec::with_capacity(1 + 16 + 32 + 2 + 2 + (end - start));
                    out.push(MSG_CHUNK_DOWN);
                    out.extend_from_slice(&wearer.to_be_bytes());
                    out.extend_from_slice(&hash);
                    out.extend_from_slice(&(index as u16).to_le_bytes());
                    out.extend_from_slice(&(count as u16).to_le_bytes());
                    out.extend_from_slice(&container[start..end]);
                    send(game, player, &out);
                }
            }
        }
        _ => {}
    }
}

/// SHA-256 (FIPS 180-4), small and dependency-free so the server bundle shares it.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(v);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}
