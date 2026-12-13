//! Properties-file configs with the original keys and defaults.
//! Server: `config/voicechat/voicechat-server.properties` and
//! `config/enhancedgroups/enhancedgroups.properties` (beside
//! server.properties, via Horizon's native_config_dir). Client:
//! `config/voicechat/voicechat-client.properties` equivalents as a struct.

use crate::proto::Codec;
use std::collections::BTreeMap;

pub fn parse_properties(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            out.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }
    out
}

fn get<'a>(m: &'a BTreeMap<String, String>, k: &str) -> Option<&'a str> {
    m.get(k).map(|s| s.as_str())
}
fn bool_of(m: &BTreeMap<String, String>, k: &str, d: bool) -> bool {
    get(m, k).map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(d)
}
fn f32_of(m: &BTreeMap<String, String>, k: &str, d: f32) -> f32 {
    get(m, k).and_then(|v| v.parse().ok()).unwrap_or(d)
}
fn i64_of(m: &BTreeMap<String, String>, k: &str, d: i64) -> i64 {
    get(m, k).and_then(|v| v.parse().ok()).unwrap_or(d)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerConfig {
    pub port: i64, // -1 = reuse game port (discouraged upstream; supported)
    pub bind_address: String,
    pub max_voice_distance: f32,
    pub whisper_distance: f32,
    pub codec: Codec,
    pub mtu_size: i64,
    pub tcp_rate_limit: i64,
    pub keep_alive: i64,
    pub enable_groups: bool,
    pub voice_host: String,
    pub allow_recording: bool,
    pub spectator_interaction: bool,
    pub spectator_player_possession: bool,
    pub force_voice_chat: bool,
    pub login_timeout: i64,
    pub broadcast_range: f32,
    pub allow_pings: bool,
    pub use_natives: bool,
    /// Port addition (not upstream): master switch so one engine binary can
    /// ship TabTPS+voice+groups with voice off if wanted.
    pub enabled: bool,
}
impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: 24454,
            bind_address: String::new(),
            max_voice_distance: 48.0,
            whisper_distance: 24.0,
            codec: Codec::Voip,
            mtu_size: 1275,
            tcp_rate_limit: 16,
            keep_alive: 1000,
            enable_groups: true,
            voice_host: String::new(),
            allow_recording: true,
            spectator_interaction: false,
            spectator_player_possession: false,
            force_voice_chat: false,
            login_timeout: 10000,
            broadcast_range: -1.0,
            allow_pings: true,
            use_natives: true,
            enabled: true,
        }
    }
}
impl ServerConfig {
    pub fn parse(text: &str) -> Self {
        let m = parse_properties(text);
        let d = Self::default();
        Self {
            port: i64_of(&m, "port", d.port),
            bind_address: get(&m, "bind_address").unwrap_or("").to_owned(),
            max_voice_distance: f32_of(&m, "max_voice_distance", d.max_voice_distance),
            whisper_distance: f32_of(&m, "whisper_distance", d.whisper_distance),
            codec: get(&m, "codec").map(Codec::parse).unwrap_or(d.codec),
            mtu_size: i64_of(&m, "mtu_size", d.mtu_size),
            tcp_rate_limit: i64_of(&m, "tcp_rate_limit", d.tcp_rate_limit),
            keep_alive: i64_of(&m, "keep_alive", d.keep_alive),
            enable_groups: bool_of(&m, "enable_groups", d.enable_groups),
            voice_host: get(&m, "voice_host").unwrap_or("").to_owned(),
            allow_recording: bool_of(&m, "allow_recording", d.allow_recording),
            spectator_interaction: bool_of(&m, "spectator_interaction", false),
            spectator_player_possession: bool_of(&m, "spectator_player_possession", false),
            force_voice_chat: bool_of(&m, "force_voice_chat", false),
            login_timeout: i64_of(&m, "login_timeout", d.login_timeout),
            broadcast_range: f32_of(&m, "broadcast_range", d.broadcast_range),
            allow_pings: bool_of(&m, "allow_pings", true),
            use_natives: bool_of(&m, "use_natives", true),
            enabled: bool_of(&m, "enabled", true),
        }
    }
    pub fn to_properties(&self) -> String {
        format!(
            "# Simple Voice Chat server config (Horizon port, clean-room)\n\
             port={}\nbind_address={}\nmax_voice_distance={}\nwhisper_distance={}\ncodec={}\nmtu_size={}\ntcp_rate_limit={}\nkeep_alive={}\nenable_groups={}\nvoice_host={}\nallow_recording={}\nspectator_interaction={}\nspectator_player_possession={}\nforce_voice_chat={}\nlogin_timeout={}\nbroadcast_range={}\nallow_pings={}\nuse_natives={}\n",
            self.port,
            self.bind_address,
            self.max_voice_distance,
            self.whisper_distance,
            self.codec.name(),
            self.mtu_size,
            self.tcp_rate_limit,
            self.keep_alive,
            self.enable_groups,
            self.voice_host,
            self.allow_recording,
            self.spectator_interaction,
            self.spectator_player_possession,
            self.force_voice_chat,
            self.login_timeout,
            self.broadcast_range,
            self.allow_pings,
            self.use_natives,
        )
    }
    /// Host[:port] the client should dial, from voice_host override.
    pub fn client_voice_host(&self) -> (String, u16) {
        let port = if self.port < 0 { 24454 } else { self.port as u16 };
        if self.voice_host.is_empty() {
            return (String::new(), port);
        }
        if let Some((h, p)) = self.voice_host.rsplit_once(':') {
            if let Ok(p) = p.parse::<u16>() {
                return (h.to_owned(), p);
            }
        }
        (self.voice_host.clone(), port)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionType {
    Everyone,
    Ops,
    NoOne,
}
impl PermissionType {
    pub fn parse(s: &str, d: Self) -> Self {
        match s.to_ascii_uppercase().as_str() {
            "EVERYONE" => Self::Everyone,
            "OPS" => Self::Ops,
            "NOONE" => Self::NoOne,
            _ => d,
        }
    }
    pub fn allows(self, permission_level: u8) -> bool {
        match self {
            Self::Everyone => true,
            Self::Ops => permission_level >= 2,
            Self::NoOne => false,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Everyone => "EVERYONE",
            Self::Ops => "OPS",
            Self::NoOne => "NOONE",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnhancedGroupsConfig {
    pub default_instant_group_range: i64,
    pub instant_group_name: String,
    pub group_summary: bool,
    pub force_group_type: String, // OFF/NORMAL/OPEN/ISOLATED
    pub perm_instantgroup: PermissionType,
    pub perm_persistentgroup: PermissionType,
    pub perm_autojoingroup: PermissionType,
    pub perm_autojoingroup_global: PermissionType,
    pub perm_forcejoingroup: PermissionType,
}
impl Default for EnhancedGroupsConfig {
    fn default() -> Self {
        Self {
            default_instant_group_range: 128,
            instant_group_name: "Instant Group".into(),
            group_summary: true,
            force_group_type: "OFF".into(),
            perm_instantgroup: PermissionType::Everyone,
            perm_persistentgroup: PermissionType::Ops,
            perm_autojoingroup: PermissionType::Everyone,
            perm_autojoingroup_global: PermissionType::Ops,
            perm_forcejoingroup: PermissionType::Ops,
        }
    }
}
impl EnhancedGroupsConfig {
    pub fn parse(text: &str) -> Self {
        let m = parse_properties(text);
        let d = Self::default();
        let perm = |k: &str, dv: PermissionType| {
            get(&m, k).map(|v| PermissionType::parse(v, dv)).unwrap_or(dv)
        };
        Self {
            default_instant_group_range: i64_of(
                &m,
                "default_instant_group_range",
                d.default_instant_group_range,
            ),
            instant_group_name: get(&m, "instant_group_name")
                .unwrap_or("Instant Group")
                .to_owned(),
            group_summary: bool_of(&m, "group_summary", true),
            force_group_type: get(&m, "force_group_type").unwrap_or("OFF").to_owned(),
            perm_instantgroup: perm("instantgroup_permission_type", d.perm_instantgroup),
            perm_persistentgroup: perm("persistentgroup_permission_type", d.perm_persistentgroup),
            perm_autojoingroup: perm("autojoingroup_permission_type", d.perm_autojoingroup),
            perm_autojoingroup_global: perm(
                "autojoingroup_global_permission_type",
                d.perm_autojoingroup_global,
            ),
            perm_forcejoingroup: perm("forcejoingroup_permission_type", d.perm_forcejoingroup),
        }
    }
    pub fn to_properties(&self) -> String {
        format!(
            "# Enhanced Groups config (Horizon port, clean-room)\n\
             default_instant_group_range={}\ninstant_group_name={}\ngroup_summary={}\nforce_group_type={}\n\
             instantgroup_permission_type={}\npersistentgroup_permission_type={}\nautojoingroup_permission_type={}\n\
             autojoingroup_global_permission_type={}\nforcejoingroup_permission_type={}\n",
            self.default_instant_group_range,
            self.instant_group_name,
            self.group_summary,
            self.force_group_type,
            self.perm_instantgroup.name(),
            self.perm_persistentgroup.name(),
            self.perm_autojoingroup.name(),
            self.perm_autojoingroup_global.name(),
            self.perm_forcejoingroup.name(),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationType {
    PushToTalk,
    Voice,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClientConfig {
    pub voice_chat_volume: f32,
    pub voice_activation_threshold: f32, // dB
    pub voice_activity_detection: bool,
    pub microphone_gain: f32,
    pub activation: ActivationType,
    pub output_buffer_size: i64, // packets
    pub audio_packet_threshold: i64,
    pub voice_deactivation_delay: i64, // packets
    pub ptt_deactivation_delay: i64,
    pub muted: bool,
    pub disabled: bool,
    pub hide_icons: bool,
    pub denoiser: bool,
    pub run_local_server: bool,
}
impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            voice_chat_volume: 1.0,
            voice_activation_threshold: -50.0,
            voice_activity_detection: true,
            microphone_gain: 0.0,
            activation: ActivationType::PushToTalk,
            output_buffer_size: 5,
            audio_packet_threshold: 3,
            voice_deactivation_delay: 25,
            ptt_deactivation_delay: 5,
            muted: true,
            disabled: false,
            hide_icons: false,
            denoiser: false,
            run_local_server: true,
        }
    }
}
impl ClientConfig {
    pub fn parse(text: &str) -> Self {
        let m = parse_properties(text);
        let d = Self::default();
        Self {
            voice_chat_volume: f32_of(&m, "voice_chat_volume", d.voice_chat_volume),
            voice_activation_threshold: f32_of(
                &m,
                "voice_activation_threshold",
                d.voice_activation_threshold,
            ),
            voice_activity_detection: bool_of(&m, "voice_activity_detection", true),
            microphone_gain: f32_of(&m, "microphone_gain", 0.0),
            activation: match get(&m, "microphone_activation_type") {
                Some(v) if v.eq_ignore_ascii_case("VOICE") => ActivationType::Voice,
                _ => ActivationType::PushToTalk,
            },
            output_buffer_size: i64_of(&m, "output_buffer_size", 5),
            audio_packet_threshold: i64_of(&m, "audio_packet_threshold", 3),
            voice_deactivation_delay: i64_of(&m, "voice_deactivation_delay", 25),
            ptt_deactivation_delay: i64_of(&m, "ptt_deactivation_delay", 5),
            muted: bool_of(&m, "muted", true),
            disabled: bool_of(&m, "disabled", false),
            hide_icons: bool_of(&m, "hide_icons", false),
            denoiser: bool_of(&m, "denoiser", false),
            run_local_server: bool_of(&m, "run_local_server", true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_defaults_and_parse() {
        let d = ServerConfig::default();
        assert_eq!(d.port, 24454);
        assert_eq!(d.max_voice_distance, 48.0);
        assert_eq!(d.whisper_distance, 24.0);
        assert_eq!(d.mtu_size, 1275);
        assert!(!d.force_voice_chat);
        let c = ServerConfig::parse("port=24455\nvoice_host=100.64.0.2:24455\nforce_voice_chat=true\n# comment\n");
        assert_eq!(c.port, 24455);
        assert!(c.force_voice_chat);
        assert_eq!(c.client_voice_host(), ("100.64.0.2".into(), 24455));
        let rt = ServerConfig::parse(&d.to_properties());
        assert_eq!(rt.port, d.port);
        assert_eq!(rt.codec, d.codec);
    }

    #[test]
    fn enhanced_defaults() {
        let d = EnhancedGroupsConfig::default();
        assert_eq!(d.default_instant_group_range, 128);
        assert_eq!(d.instant_group_name, "Instant Group");
        assert!(d.perm_instantgroup.allows(0));
        assert!(!d.perm_persistentgroup.allows(0));
        assert!(d.perm_persistentgroup.allows(2));
        let rt = EnhancedGroupsConfig::parse(&d.to_properties());
        assert_eq!(rt, d);
    }

    #[test]
    fn client_defaults() {
        let d = ClientConfig::default();
        assert!(d.muted);
        assert_eq!(d.activation, ActivationType::PushToTalk);
        assert_eq!(d.voice_activation_threshold, -50.0);
    }
}
