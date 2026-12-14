//! Horizon-only wire protocol mirroring Simple Voice Chat's shape:
//! control plane on `voicechat:*` plugin channels, voice plane on UDP
//! (default 24454), Opus mono 48 kHz / 20 ms frames, per-player secret,
//! encrypted datagrams, keep-alive, groups. Byte formats are this port's
//! own (not wire-compatible with the Java original).
//!
//! Primitive encodings: strings u16-LE length + UTF-8, UUID 16 bytes
//! big-endian, integers little-endian, bool one byte.

use crate::crypto;
use crate::{Uuid, ZERO_UUID};

pub const PROTOCOL_VERSION: u8 = 1;
pub const DEFAULT_PORT: u16 = 24454;
pub const SAMPLE_RATE: u32 = 48_000;
pub const FRAME_SAMPLES: usize = 960; // 20 ms at 48 kHz
pub const DEFAULT_MTU: u16 = 1275;

pub const CH_REQUEST_SECRET: &str = "voicechat:request_secret";
pub const CH_SECRET: &str = "voicechat:secret";
pub const CH_UPDATE_STATE: &str = "voicechat:update_state";
pub const CH_CREATE_GROUP: &str = "voicechat:create_group";
pub const CH_SET_GROUP: &str = "voicechat:set_group";
pub const CH_LEAVE_GROUP: &str = "voicechat:leave_group";
pub const CH_PLAYER_STATE: &str = "voicechat:player_state";
pub const CH_PLAYER_STATES: &str = "voicechat:player_states";
pub const CH_ADD_GROUP: &str = "voicechat:add_group";
pub const CH_REMOVE_GROUP: &str = "voicechat:remove_group";
pub const CH_JOINED_GROUP: &str = "voicechat:joined_group";
pub const CH_ADD_CATEGORY: &str = "voicechat:add_category";
pub const CH_REMOVE_CATEGORY: &str = "voicechat:remove_category";

/// All channels a voice client registers (minecraft:register).
pub const CLIENT_CHANNELS: &[&str] = &[
    CH_REQUEST_SECRET,
    CH_UPDATE_STATE,
    CH_CREATE_GROUP,
    CH_SET_GROUP,
    CH_LEAVE_GROUP,
    CH_SECRET,
    CH_PLAYER_STATE,
    CH_PLAYER_STATES,
    CH_ADD_GROUP,
    CH_REMOVE_GROUP,
    CH_JOINED_GROUP,
    CH_ADD_CATEGORY,
    CH_REMOVE_CATEGORY,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupType {
    Normal = 0,
    Open = 1,
    Isolated = 2,
}
impl GroupType {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Normal),
            1 => Some(Self::Open),
            2 => Some(Self::Isolated),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Open => "open",
            Self::Isolated => "isolated",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "normal" => Some(Self::Normal),
            "open" => Some(Self::Open),
            "isolated" => Some(Self::Isolated),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Voip = 0,
    Audio = 1,
    RestrictedLowDelay = 2,
}
impl Codec {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Voip),
            1 => Some(Self::Audio),
            2 => Some(Self::RestrictedLowDelay),
            _ => None,
        }
    }
    pub fn parse(s: &str) -> Self {
        match s.to_ascii_uppercase().as_str() {
            "AUDIO" => Self::Audio,
            "RESTRICTED_LOWDELAY" => Self::RestrictedLowDelay,
            _ => Self::Voip,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Voip => "VOIP",
            Self::Audio => "AUDIO",
            Self::RestrictedLowDelay => "RESTRICTED_LOWDELAY",
        }
    }
}

// ---- byte writer/reader -------------------------------------------------

#[derive(Default)]
pub struct Writer(pub Vec<u8>);
impl Writer {
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub fn bool(&mut self, v: bool) {
        self.0.push(v as u8);
    }
    pub fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn uuid(&mut self, v: Uuid) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    pub fn bytes(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
    pub fn string(&mut self, v: &str) {
        let b = v.as_bytes();
        let n = b.len().min(u16::MAX as usize);
        self.u16(n as u16);
        self.0.extend_from_slice(&b[..n]);
    }
}

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.remaining() < n {
            return None;
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Some(s)
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    pub fn bool(&mut self) -> Option<bool> {
        self.u8().map(|v| v != 0)
    }
    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn u64(&mut self) -> Option<u64> {
        self.take(8).map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn f32(&mut self) -> Option<f32> {
        self.take(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn f64(&mut self) -> Option<f64> {
        self.take(8).map(|b| f64::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn uuid(&mut self) -> Option<Uuid> {
        self.take(16).map(|b| u128::from_be_bytes(b.try_into().unwrap()))
    }
    pub fn string(&mut self) -> Option<String> {
        let n = self.u16()? as usize;
        let b = self.take(n)?;
        Some(String::from_utf8_lossy(b).into_owned())
    }
    pub fn rest(&mut self) -> &'a [u8] {
        let s = &self.data[self.pos..];
        self.pos = self.data.len();
        s
    }
}

// ---- control payloads ---------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Secret {
    pub secret: [u8; 16],
    pub port: u16,
    pub player: Uuid,
    pub codec: Codec,
    pub mtu: u16,
    pub max_distance: f32,
    pub keep_alive_ms: u32,
    pub groups_enabled: bool,
    pub voice_host: String,
    pub allow_recording: bool,
    pub whisper_distance: f32,
}
impl Secret {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.u8(PROTOCOL_VERSION);
        w.bytes(&self.secret);
        w.u16(self.port);
        w.uuid(self.player);
        w.u8(self.codec as u8);
        w.u16(self.mtu);
        w.f32(self.max_distance);
        w.u32(self.keep_alive_ms);
        w.bool(self.groups_enabled);
        w.string(&self.voice_host);
        w.bool(self.allow_recording);
        w.f32(self.whisper_distance);
        w.0
    }
    pub fn decode(data: &[u8]) -> Option<Self> {
        let mut r = Reader::new(data);
        if r.u8()? != PROTOCOL_VERSION {
            return None;
        }
        let secret: [u8; 16] = r.take(16)?.try_into().ok()?;
        Some(Self {
            secret,
            port: r.u16()?,
            player: r.uuid()?,
            codec: Codec::from_u8(r.u8()?)?,
            mtu: r.u16()?,
            max_distance: r.f32()?,
            keep_alive_ms: r.u32()?,
            groups_enabled: r.bool()?,
            voice_host: r.string()?,
            allow_recording: r.bool()?,
            whisper_distance: r.f32()?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerState {
    pub player: Uuid,
    pub name: String,
    pub muted: bool,
    pub disabled: bool,
    pub group: Uuid, // ZERO_UUID = none
    pub disconnected: bool,
}
impl PlayerState {
    fn write(&self, w: &mut Writer) {
        w.uuid(self.player);
        w.string(&self.name);
        w.bool(self.muted);
        w.bool(self.disabled);
        w.uuid(self.group);
        w.bool(self.disconnected);
    }
    fn read(r: &mut Reader) -> Option<Self> {
        Some(Self {
            player: r.uuid()?,
            name: r.string()?,
            muted: r.bool()?,
            disabled: r.bool()?,
            group: r.uuid()?,
            disconnected: r.bool()?,
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        self.write(&mut w);
        w.0
    }
    pub fn decode(data: &[u8]) -> Option<Self> {
        Self::read(&mut Reader::new(data))
    }
    pub fn encode_list(states: &[PlayerState]) -> Vec<u8> {
        let mut w = Writer::default();
        w.u16(states.len().min(u16::MAX as usize) as u16);
        for s in states {
            s.write(&mut w);
        }
        w.0
    }
    pub fn decode_list(data: &[u8]) -> Option<Vec<PlayerState>> {
        let mut r = Reader::new(data);
        let n = r.u16()? as usize;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(Self::read(&mut r)?);
        }
        Some(out)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupInfo {
    pub id: Uuid,
    pub name: String,
    pub kind: GroupType,
    pub has_password: bool,
    pub persistent: bool,
}
impl GroupInfo {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.uuid(self.id);
        w.string(&self.name);
        w.u8(self.kind as u8);
        w.bool(self.has_password);
        w.bool(self.persistent);
        w.0
    }
    pub fn decode(data: &[u8]) -> Option<Self> {
        let mut r = Reader::new(data);
        Some(Self {
            id: r.uuid()?,
            name: r.string()?,
            kind: GroupType::from_u8(r.u8()?)?,
            has_password: r.bool()?,
            persistent: r.bool()?,
        })
    }
}

pub fn encode_request_secret() -> Vec<u8> {
    vec![PROTOCOL_VERSION]
}
pub fn decode_request_secret(data: &[u8]) -> Option<()> {
    (data.first() == Some(&PROTOCOL_VERSION)).then_some(())
}
pub fn encode_update_state(muted: bool, disabled: bool) -> Vec<u8> {
    vec![muted as u8, disabled as u8]
}
pub fn decode_update_state(data: &[u8]) -> Option<(bool, bool)> {
    Some((*data.first()? != 0, *data.get(1)? != 0))
}
pub fn encode_create_group(name: &str, password: &str, kind: GroupType) -> Vec<u8> {
    let mut w = Writer::default();
    w.string(name);
    w.string(password);
    w.u8(kind as u8);
    w.0
}
pub fn decode_create_group(data: &[u8]) -> Option<(String, String, GroupType)> {
    let mut r = Reader::new(data);
    Some((r.string()?, r.string()?, GroupType::from_u8(r.u8()?)?))
}
pub fn encode_set_group(group: Uuid, password: &str) -> Vec<u8> {
    let mut w = Writer::default();
    w.uuid(group);
    w.string(password);
    w.0
}
pub fn decode_set_group(data: &[u8]) -> Option<(Uuid, String)> {
    let mut r = Reader::new(data);
    Some((r.uuid()?, r.string()?))
}
pub fn encode_uuid(u: Uuid) -> Vec<u8> {
    u.to_be_bytes().to_vec()
}
pub fn decode_uuid(data: &[u8]) -> Option<Uuid> {
    (data.len() >= 16).then(|| u128::from_be_bytes(data[..16].try_into().unwrap()))
}

// ---- UDP datagrams ------------------------------------------------------

pub const MAGIC: [u8; 2] = [0x56, 0x43]; // "VC"

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketType {
    Mic = 1,
    PlayerSound = 2,
    GroupSound = 3,
    LocationSound = 4,
    Authenticate = 5,
    AuthenticateAck = 6,
    Ping = 7,
    KeepAlive = 8,
    ConnectionCheck = 9,
    ConnectionCheckAck = 10,
}
impl PacketType {
    pub fn from_u8(v: u8) -> Option<Self> {
        use PacketType::*;
        Some(match v {
            1 => Mic,
            2 => PlayerSound,
            3 => GroupSound,
            4 => LocationSound,
            5 => Authenticate,
            6 => AuthenticateAck,
            7 => Ping,
            8 => KeepAlive,
            9 => ConnectionCheck,
            10 => ConnectionCheckAck,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VoicePacket {
    Mic {
        seq: u64,
        whisper: bool,
        opus: Vec<u8>,
    },
    PlayerSound {
        speaker: Uuid,
        seq: u64,
        distance: f32,
        opus: Vec<u8>,
    },
    GroupSound {
        group: Uuid,
        speaker: Uuid,
        seq: u64,
        opus: Vec<u8>,
    },
    LocationSound {
        at: [f64; 3],
        seq: u64,
        opus: Vec<u8>,
    },
    Authenticate,
    AuthenticateAck,
    Ping {
        ts: u64,
    },
    KeepAlive,
    ConnectionCheck,
    ConnectionCheckAck,
}
impl VoicePacket {
    pub fn kind(&self) -> PacketType {
        use VoicePacket::*;
        match self {
            Mic { .. } => PacketType::Mic,
            PlayerSound { .. } => PacketType::PlayerSound,
            GroupSound { .. } => PacketType::GroupSound,
            LocationSound { .. } => PacketType::LocationSound,
            Authenticate => PacketType::Authenticate,
            AuthenticateAck => PacketType::AuthenticateAck,
            Ping { .. } => PacketType::Ping,
            KeepAlive => PacketType::KeepAlive,
            ConnectionCheck => PacketType::ConnectionCheck,
            ConnectionCheckAck => PacketType::ConnectionCheckAck,
        }
    }
    fn body(&self) -> Vec<u8> {
        let mut w = Writer::default();
        match self {
            VoicePacket::Mic { seq, whisper, opus } => {
                w.u64(*seq);
                w.bool(*whisper);
                w.bytes(opus);
            }
            VoicePacket::PlayerSound {
                speaker,
                seq,
                distance,
                opus,
            } => {
                w.uuid(*speaker);
                w.u64(*seq);
                w.f32(*distance);
                w.bytes(opus);
            }
            VoicePacket::GroupSound {
                group,
                speaker,
                seq,
                opus,
            } => {
                w.uuid(*group);
                w.uuid(*speaker);
                w.u64(*seq);
                w.bytes(opus);
            }
            VoicePacket::LocationSound { at, seq, opus } => {
                for v in at {
                    w.f64(*v);
                }
                w.u64(*seq);
                w.bytes(opus);
            }
            VoicePacket::Ping { ts } => w.u64(*ts),
            _ => {}
        }
        w.0
    }
    fn from_body(kind: PacketType, body: &[u8]) -> Option<Self> {
        let mut r = Reader::new(body);
        Some(match kind {
            PacketType::Mic => VoicePacket::Mic {
                seq: r.u64()?,
                whisper: r.bool()?,
                opus: r.rest().to_vec(),
            },
            PacketType::PlayerSound => VoicePacket::PlayerSound {
                speaker: r.uuid()?,
                seq: r.u64()?,
                distance: r.f32()?,
                opus: r.rest().to_vec(),
            },
            PacketType::GroupSound => VoicePacket::GroupSound {
                group: r.uuid()?,
                speaker: r.uuid()?,
                seq: r.u64()?,
                opus: r.rest().to_vec(),
            },
            PacketType::LocationSound => VoicePacket::LocationSound {
                at: [r.f64()?, r.f64()?, r.f64()?],
                seq: r.u64()?,
                opus: r.rest().to_vec(),
            },
            PacketType::Authenticate => VoicePacket::Authenticate,
            PacketType::AuthenticateAck => VoicePacket::AuthenticateAck,
            PacketType::Ping => VoicePacket::Ping { ts: r.u64()? },
            PacketType::KeepAlive => VoicePacket::KeepAlive,
            PacketType::ConnectionCheck => VoicePacket::ConnectionCheck,
            PacketType::ConnectionCheckAck => VoicePacket::ConnectionCheckAck,
        })
    }
}

/// Header length: magic2 + ver1 + type1 + [sender uuid16 c2s] + nonce12.
pub fn encode_datagram(
    secret: &[u8; 16],
    sender: Option<Uuid>,
    nonce: [u8; 12],
    packet: &VoicePacket,
) -> Vec<u8> {
    let mut header = Vec::with_capacity(32);
    header.extend_from_slice(&MAGIC);
    header.push(PROTOCOL_VERSION);
    header.push(packet.kind() as u8);
    if let Some(u) = sender {
        header.extend_from_slice(&u.to_be_bytes());
    }
    header.extend_from_slice(&nonce);
    let key = crypto::key_from_secret(secret);
    let sealed = crypto::seal(&key, &nonce, &header, &packet.body());
    header.extend_from_slice(&sealed);
    header
}

/// Decode a client->server datagram. The sender UUID is in clear (as in the
/// original) so the server can find the secret; authentication is the AEAD
/// tag. `secret_for` resolves the claimed sender's secret.
pub fn decode_client_datagram(
    data: &[u8],
    secret_for: impl Fn(Uuid) -> Option<[u8; 16]>,
) -> Option<(Uuid, VoicePacket)> {
    if data.len() < 2 + 1 + 1 + 16 + 12 + 16 || data[..2] != MAGIC {
        return None;
    }
    if data[2] != PROTOCOL_VERSION {
        return None;
    }
    let kind = PacketType::from_u8(data[3])?;
    let sender = u128::from_be_bytes(data[4..20].try_into().ok()?);
    let secret = secret_for(sender)?;
    let nonce: [u8; 12] = data[20..32].try_into().ok()?;
    let key = crypto::key_from_secret(&secret);
    let body = crypto::open(&key, &nonce, &data[..32], &data[32..])?;
    Some((sender, VoicePacket::from_body(kind, &body)?))
}

/// Decode a server->client datagram with this client's own secret.
pub fn decode_server_datagram(secret: &[u8; 16], data: &[u8]) -> Option<VoicePacket> {
    if data.len() < 2 + 1 + 1 + 12 + 16 || data[..2] != MAGIC {
        return None;
    }
    if data[2] != PROTOCOL_VERSION {
        return None;
    }
    let kind = PacketType::from_u8(data[3])?;
    let nonce: [u8; 12] = data[4..16].try_into().ok()?;
    let key = crypto::key_from_secret(secret);
    let body = crypto::open(&key, &nonce, &data[..16], &data[16..])?;
    VoicePacket::from_body(kind, &body)
}

/// Unauthenticated external ping (`allow_pings`): MAGIC + version +
/// PacketType::Ping + u64-LE timestamp, echoed verbatim by the server.
/// Horizon-only format (not wire-compatible with the Java original's ping);
/// same-size reply, so no amplification.
pub fn encode_external_ping(ts: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(12);
    out.extend_from_slice(&MAGIC);
    out.push(PROTOCOL_VERSION);
    out.push(PacketType::Ping as u8);
    out.extend_from_slice(&ts.to_le_bytes());
    out
}
pub fn decode_external_ping(data: &[u8]) -> Option<u64> {
    if data.len() != 12 || data[..2] != MAGIC || data[2] != PROTOCOL_VERSION {
        return None;
    }
    if PacketType::from_u8(data[3])? != PacketType::Ping {
        return None;
    }
    Some(u64::from_le_bytes(data[4..12].try_into().ok()?))
}

pub fn is_zero(u: Uuid) -> bool {
    u == ZERO_UUID
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_roundtrip() {
        let s = Secret {
            secret: [5u8; 16],
            port: 24454,
            player: 0x1234,
            codec: Codec::Voip,
            mtu: 1275,
            max_distance: 48.0,
            keep_alive_ms: 1000,
            groups_enabled: true,
            voice_host: "100.64.0.2".into(),
            allow_recording: true,
            whisper_distance: 24.0,
        };
        assert_eq!(Secret::decode(&s.encode()).unwrap(), s);
    }

    #[test]
    fn states_and_groups_roundtrip() {
        let st = PlayerState {
            player: 9,
            name: "BendolFRA".into(),
            muted: true,
            disabled: false,
            group: 7,
            disconnected: false,
        };
        assert_eq!(PlayerState::decode(&st.encode()).unwrap(), st);
        let list = vec![st.clone(), st];
        assert_eq!(PlayerState::decode_list(&PlayerState::encode_list(&list)).unwrap(), list);
        let g = GroupInfo {
            id: 7,
            name: "Instant Group".into(),
            kind: GroupType::Isolated,
            has_password: true,
            persistent: true,
        };
        assert_eq!(GroupInfo::decode(&g.encode()).unwrap(), g);
        let (n, p, k) = decode_create_group(&encode_create_group("a", "b", GroupType::Open)).unwrap();
        assert_eq!((n.as_str(), p.as_str(), k), ("a", "b", GroupType::Open));
    }

    #[test]
    fn external_ping_roundtrip() {
        assert_eq!(decode_external_ping(&encode_external_ping(42)), Some(42));
        assert_eq!(decode_external_ping(&[0u8; 12]), None);
        assert_eq!(decode_external_ping(&encode_external_ping(1)[..11]), None);
    }

    #[test]
    fn datagram_roundtrip_and_auth() {
        let secret = [11u8; 16];
        let pkt = VoicePacket::Mic {
            seq: 42,
            whisper: true,
            opus: vec![1, 2, 3, 4],
        };
        let d = encode_datagram(&secret, Some(0xabc), [2u8; 12], &pkt);
        let (sender, got) = decode_client_datagram(&d, |u| (u == 0xabc).then_some(secret)).unwrap();
        assert_eq!(sender, 0xabc);
        assert_eq!(got, pkt);
        // wrong secret / unknown sender / tamper all rejected
        assert!(decode_client_datagram(&d, |_| Some([0u8; 16])).is_none());
        assert!(decode_client_datagram(&d, |_| None).is_none());
        let mut bad = d.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(decode_client_datagram(&bad, |_| Some(secret)).is_none());
        // server->client
        let pkt2 = VoicePacket::GroupSound {
            group: 7,
            speaker: 9,
            seq: 3,
            opus: vec![9; 40],
        };
        let d2 = encode_datagram(&secret, None, [4u8; 12], &pkt2);
        assert_eq!(decode_server_datagram(&secret, &d2).unwrap(), pkt2);
        assert!(decode_server_datagram(&[0u8; 16], &d2).is_none());
    }
}
