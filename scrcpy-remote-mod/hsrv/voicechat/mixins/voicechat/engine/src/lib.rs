//! Clean-room behaviour core for a Simple Voice Chat + Enhanced Groups port
//! to Horizon. Implemented from documented behaviour only (see
//! voice-groups-r57/REPORT.md): no original Java code, icons, lang files or
//! assets were copied or translated. Both originals are All Rights Reserved
//! (henkelmax); this is an original Rust implementation with a Horizon-only
//! wire protocol that mirrors the original feature set, config keys/defaults,
//! commands and channel names (functional identifiers).
//!
//! Layout: `crypto` (ChaCha20-Poly1305 AEAD, RFC 8439), `proto` (control
//! payloads + UDP datagrams), `config` (properties files), `groups`
//! (group model + proximity/group routing), `enhanced` (Enhanced Groups
//! state), `audio` (jitter buffer, VAD, gain). Opus lives behind the
//! `opus` feature (`rusty-opus`, pure Rust).

pub mod audio;
pub mod config;
pub mod crypto;
pub mod enhanced;
pub mod groups;
pub mod proto;
pub mod recording;
#[cfg(feature = "opus")]
pub mod opus;

pub type Uuid = u128;
pub const ZERO_UUID: Uuid = 0;

/// Format a UUID the way Minecraft shows it.
pub fn uuid_string(u: Uuid) -> String {
    let b = u.to_be_bytes();
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15]
    )
}

pub fn parse_uuid(s: &str) -> Option<Uuid> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}
