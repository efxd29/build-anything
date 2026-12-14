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
/// Original properties files write floats with a decimal point (48.0, -1.0).
fn fmt_f32(v: f32) -> String {
    if v == v.trunc() && v.is_finite() {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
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
    /// Original key. Default false on mod servers (true only on some
    /// plugin servers). Horizon is single-threaded for game logic, so this
    /// is parsed/written for parity and otherwise a no-op (runtime logs if
    /// set true).
    pub threaded_server_support: bool,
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
            threaded_server_support: false,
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
            threaded_server_support: bool_of(&m, "threaded_server_support", false),
            // Non-original master switch: read if present, never written
            // back by to_properties (see below).
            enabled: bool_of(&m, "enabled", true),
        }
    }
    pub fn to_properties(&self) -> String {
        format!(
            "# Simple Voice Chat server config (Horizon port, clean-room)\n\
             port={}\nbind_address={}\nmax_voice_distance={}\nwhisper_distance={}\ncodec={}\nmtu_size={}\ntcp_rate_limit={}\nkeep_alive={}\nenable_groups={}\nvoice_host={}\nallow_recording={}\nspectator_interaction={}\nspectator_player_possession={}\nforce_voice_chat={}\nlogin_timeout={}\nbroadcast_range={}\nallow_pings={}\nuse_natives={}\nthreaded_server_support={}\n",
            self.port,
            self.bind_address,
            fmt_f32(self.max_voice_distance),
            fmt_f32(self.whisper_distance),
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
            fmt_f32(self.broadcast_range),
            self.allow_pings,
            self.use_natives,
            self.threaded_server_support,
            // NOTE: `enabled` deliberately not written: not an original key.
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
        // Original key names; the pre-parity port names are accepted as a
        // read-only fallback so existing server files keep working. Writing
        // always uses the original names.
        let perm = |k: &str, old: &str, dv: PermissionType| {
            get(&m, k)
                .or_else(|| get(&m, old))
                .map(|v| PermissionType::parse(v, dv))
                .unwrap_or(dv)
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
            force_group_type: match get(&m, "force_group_type")
                .unwrap_or("OFF")
                .to_ascii_uppercase()
                .as_str()
            {
                v @ ("NORMAL" | "OPEN" | "ISOLATED") => v.to_owned(),
                _ => "OFF".to_owned(),
            },
            perm_instantgroup: perm(
                "instant_group_command_permission_type",
                "instantgroup_permission_type",
                d.perm_instantgroup,
            ),
            perm_persistentgroup: perm(
                "persistent_group_command_permission_type",
                "persistentgroup_permission_type",
                d.perm_persistentgroup,
            ),
            perm_autojoingroup: perm(
                "auto_join_group_command_permission_type",
                "autojoingroup_permission_type",
                d.perm_autojoingroup,
            ),
            perm_autojoingroup_global: perm(
                "auto_join_group_global_command_permission_type",
                "autojoingroup_global_permission_type",
                d.perm_autojoingroup_global,
            ),
            perm_forcejoingroup: perm(
                "force_join_group_command_permission_type",
                "forcejoingroup_permission_type",
                d.perm_forcejoingroup,
            ),
        }
    }
    pub fn to_properties(&self) -> String {
        format!(
            "# Enhanced Groups config (Horizon port, clean-room)\n\
             default_instant_group_range={}\ninstant_group_name={}\n\
             instant_group_command_permission_type={}\npersistent_group_command_permission_type={}\n\
             auto_join_group_command_permission_type={}\nauto_join_group_global_command_permission_type={}\n\
             force_join_group_command_permission_type={}\ngroup_summary={}\nforce_group_type={}\n",
            self.default_instant_group_range,
            self.instant_group_name,
            self.perm_instantgroup.name(),
            self.perm_persistentgroup.name(),
            self.perm_autojoingroup.name(),
            self.perm_autojoingroup_global.name(),
            self.perm_forcejoingroup.name(),
            self.group_summary,
            self.force_group_type,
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
    // Remaining original client keys (parity r64). Enum-like values are kept
    // as normalized strings so any original value round-trips losslessly.
    pub onboarding_finished: bool,
    pub microphone: String,
    pub speaker: String,
    pub show_nametag_icons: bool,
    pub show_hud_icons: bool,
    pub show_group_hud: bool,
    pub show_own_group_icon: bool,
    pub group_hud_icon_scale: f32,
    /// VERTICAL / HORIZONTAL
    pub group_player_icon_orientation: String,
    pub group_player_icon_pos_x: i64,
    pub group_player_icon_pos_y: i64,
    pub hud_icon_pos_x: i64,
    pub hud_icon_pos_y: i64,
    pub hud_icon_scale: f32,
    pub recording_destination: String,
    pub recording_quality: i64,
    /// NORMAL (original also defines a reduced-bandwidth mode)
    pub audio_type: String,
    pub mute_on_join: bool,
    pub offline_player_volume_adjustment: bool,
    pub show_fake_players_disconnected: bool,
    /// CAMERA / ...
    pub freecam_mode: String,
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
            onboarding_finished: false,
            microphone: String::new(),
            speaker: String::new(),
            show_nametag_icons: true,
            show_hud_icons: true,
            show_group_hud: true,
            show_own_group_icon: true,
            group_hud_icon_scale: 2.0,
            group_player_icon_orientation: "VERTICAL".into(),
            group_player_icon_pos_x: 4,
            group_player_icon_pos_y: 4,
            hud_icon_pos_x: 16,
            hud_icon_pos_y: -16,
            hud_icon_scale: 1.0,
            recording_destination: String::new(),
            recording_quality: 2,
            audio_type: "NORMAL".into(),
            mute_on_join: false,
            offline_player_volume_adjustment: false,
            show_fake_players_disconnected: false,
            freecam_mode: "CAMERA".into(),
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
            onboarding_finished: bool_of(&m, "onboarding_finished", false),
            microphone: get(&m, "microphone").unwrap_or("").to_owned(),
            speaker: get(&m, "speaker").unwrap_or("").to_owned(),
            show_nametag_icons: bool_of(&m, "show_nametag_icons", true),
            show_hud_icons: bool_of(&m, "show_hud_icons", true),
            show_group_hud: bool_of(&m, "show_group_hud", true),
            show_own_group_icon: bool_of(&m, "show_own_group_icon", true),
            group_hud_icon_scale: f32_of(&m, "group_hud_icon_scale", 2.0),
            group_player_icon_orientation: get(&m, "group_player_icon_orientation")
                .unwrap_or("VERTICAL")
                .to_ascii_uppercase(),
            group_player_icon_pos_x: i64_of(&m, "group_player_icon_pos_x", 4),
            group_player_icon_pos_y: i64_of(&m, "group_player_icon_pos_y", 4),
            hud_icon_pos_x: i64_of(&m, "hud_icon_pos_x", 16),
            hud_icon_pos_y: i64_of(&m, "hud_icon_pos_y", -16),
            hud_icon_scale: f32_of(&m, "hud_icon_scale", 1.0),
            recording_destination: get(&m, "recording_destination")
                .unwrap_or("")
                .to_owned(),
            recording_quality: i64_of(&m, "recording_quality", 2),
            audio_type: get(&m, "audio_type")
                .unwrap_or("NORMAL")
                .to_ascii_uppercase(),
            mute_on_join: bool_of(&m, "mute_on_join", false),
            offline_player_volume_adjustment: bool_of(
                &m,
                "offline_player_volume_adjustment",
                false,
            ),
            show_fake_players_disconnected: bool_of(
                &m,
                "show_fake_players_disconnected",
                false,
            ),
            freecam_mode: get(&m, "freecam_mode")
                .unwrap_or("CAMERA")
                .to_ascii_uppercase(),
        }
    }
    pub fn to_properties(&self) -> String {
        let activation = match self.activation {
            ActivationType::PushToTalk => "PTT",
            ActivationType::Voice => "VOICE",
        };
        format!(
            "# Simple Voice Chat client config (Horizon port, clean-room)\n\
             voice_chat_volume={}\nvoice_activation_threshold={}\nvoice_activity_detection={}\n\
             microphone_gain={}\nmicrophone_activation_type={}\noutput_buffer_size={}\n\
             audio_packet_threshold={}\nvoice_deactivation_delay={}\nptt_deactivation_delay={}\n\
             muted={}\ndisabled={}\nhide_icons={}\ndenoiser={}\nrun_local_server={}\n\
             onboarding_finished={}\nmicrophone={}\nspeaker={}\nshow_nametag_icons={}\n\
             show_hud_icons={}\nshow_group_hud={}\nshow_own_group_icon={}\ngroup_hud_icon_scale={}\n\
             group_player_icon_orientation={}\ngroup_player_icon_pos_x={}\ngroup_player_icon_pos_y={}\n\
             hud_icon_pos_x={}\nhud_icon_pos_y={}\nhud_icon_scale={}\nrecording_destination={}\n\
             recording_quality={}\naudio_type={}\nmute_on_join={}\n\
             offline_player_volume_adjustment={}\nshow_fake_players_disconnected={}\nfreecam_mode={}\n",
            fmt_f32(self.voice_chat_volume),
            fmt_f32(self.voice_activation_threshold),
            self.voice_activity_detection,
            fmt_f32(self.microphone_gain),
            activation,
            self.output_buffer_size,
            self.audio_packet_threshold,
            self.voice_deactivation_delay,
            self.ptt_deactivation_delay,
            self.muted,
            self.disabled,
            self.hide_icons,
            self.denoiser,
            self.run_local_server,
            self.onboarding_finished,
            self.microphone,
            self.speaker,
            self.show_nametag_icons,
            self.show_hud_icons,
            self.show_group_hud,
            self.show_own_group_icon,
            fmt_f32(self.group_hud_icon_scale),
            self.group_player_icon_orientation,
            self.group_player_icon_pos_x,
            self.group_player_icon_pos_y,
            self.hud_icon_pos_x,
            self.hud_icon_pos_y,
            fmt_f32(self.hud_icon_scale),
            self.recording_destination,
            self.recording_quality,
            self.audio_type,
            self.mute_on_join,
            self.offline_player_volume_adjustment,
            self.show_fake_players_disconnected,
            self.freecam_mode,
        )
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
    fn server_all_original_defaults_exact() {
        let d = ServerConfig::default();
        assert_eq!(d.bind_address, "");
        assert_eq!(d.codec, Codec::Voip);
        assert_eq!(d.tcp_rate_limit, 16);
        assert_eq!(d.keep_alive, 1000);
        assert!(d.enable_groups);
        assert_eq!(d.voice_host, "");
        assert!(d.allow_recording);
        assert!(!d.spectator_interaction && !d.spectator_player_possession);
        assert_eq!(d.login_timeout, 10000);
        assert_eq!(d.broadcast_range, -1.0);
        assert!(d.allow_pings && d.use_natives);
        assert!(!d.threaded_server_support);
        let props = d.to_properties();
        for k in [
            "port=24454", "bind_address=", "max_voice_distance=48.0",
            "whisper_distance=24.0", "codec=VOIP", "mtu_size=1275",
            "tcp_rate_limit=16", "keep_alive=1000", "enable_groups=true",
            "voice_host=", "allow_recording=true", "spectator_interaction=false",
            "spectator_player_possession=false", "force_voice_chat=false",
            "login_timeout=10000", "broadcast_range=-1.0", "allow_pings=true",
            "use_natives=true", "threaded_server_support=false",
        ] {
            assert!(props.lines().any(|l| l == k), "missing {k} in:\n{props}");
        }
        // Non-original master switch is never written.
        assert!(!props.lines().any(|l| l.starts_with("enabled=")));
        let mut off = d.clone();
        off.enabled = false;
        assert!(!off.to_properties().lines().any(|l| l.starts_with("enabled=")));
        assert_eq!(ServerConfig::parse(&props), d);
        assert!(ServerConfig::parse("threaded_server_support=true").threaded_server_support);
    }

    #[test]
    fn enhanced_original_key_names_and_old_fallback() {
        let props = EnhancedGroupsConfig::default().to_properties();
        for k in [
            "default_instant_group_range=128", "instant_group_name=Instant Group",
            "instant_group_command_permission_type=EVERYONE",
            "persistent_group_command_permission_type=OPS",
            "auto_join_group_command_permission_type=EVERYONE",
            "auto_join_group_global_command_permission_type=OPS",
            "force_join_group_command_permission_type=OPS",
            "group_summary=true", "force_group_type=OFF",
        ] {
            assert!(props.lines().any(|l| l == k), "missing {k} in:\n{props}");
        }
        assert!(!props.contains("instantgroup_permission_type"));
        // Old (wrong) names still read as fallback; original wins if both.
        let old = EnhancedGroupsConfig::parse(
            "instantgroup_permission_type=OPS\nforcejoingroup_permission_type=NOONE\n",
        );
        assert_eq!(old.perm_instantgroup, PermissionType::Ops);
        assert_eq!(old.perm_forcejoingroup, PermissionType::NoOne);
        let both = EnhancedGroupsConfig::parse(
            "instantgroup_permission_type=OPS\ninstant_group_command_permission_type=EVERYONE\n",
        );
        assert_eq!(both.perm_instantgroup, PermissionType::Everyone);
    }

    #[test]
    fn client_defaults() {
        let d = ClientConfig::default();
        assert!(d.muted);
        assert_eq!(d.activation, ActivationType::PushToTalk);
        assert_eq!(d.voice_activation_threshold, -50.0);
        // Remaining original keys/defaults.
        assert!(!d.onboarding_finished);
        assert_eq!(d.microphone, "");
        assert_eq!(d.speaker, "");
        assert!(d.show_nametag_icons && d.show_hud_icons && d.show_group_hud);
        assert!(d.show_own_group_icon);
        assert_eq!(d.group_hud_icon_scale, 2.0);
        assert_eq!(d.group_player_icon_orientation, "VERTICAL");
        assert_eq!((d.group_player_icon_pos_x, d.group_player_icon_pos_y), (4, 4));
        assert_eq!((d.hud_icon_pos_x, d.hud_icon_pos_y), (16, -16));
        assert_eq!(d.hud_icon_scale, 1.0);
        assert_eq!(d.recording_destination, "");
        assert_eq!(d.recording_quality, 2);
        assert_eq!(d.audio_type, "NORMAL");
        assert!(!d.mute_on_join && !d.offline_player_volume_adjustment);
        assert!(!d.show_fake_players_disconnected);
        assert_eq!(d.freecam_mode, "CAMERA");
        let props = d.to_properties();
        for k in [
            "onboarding_finished=false", "microphone=", "speaker=",
            "show_nametag_icons=true", "show_hud_icons=true", "show_group_hud=true",
            "show_own_group_icon=true", "group_hud_icon_scale=2.0",
            "group_player_icon_orientation=VERTICAL", "group_player_icon_pos_x=4",
            "group_player_icon_pos_y=4", "hud_icon_pos_x=16", "hud_icon_pos_y=-16",
            "hud_icon_scale=1.0", "recording_destination=", "recording_quality=2",
            "audio_type=NORMAL", "mute_on_join=false",
            "offline_player_volume_adjustment=false",
            "show_fake_players_disconnected=false", "freecam_mode=CAMERA",
        ] {
            assert!(props.lines().any(|l| l == k), "missing {k} in:\n{props}");
        }
        assert_eq!(ClientConfig::parse(&props), d);
        let c = ClientConfig::parse("microphone=mic1\nhud_icon_pos_y=8\nfreecam_mode=camera\n");
        assert_eq!(c.microphone, "mic1");
        assert_eq!(c.hud_icon_pos_y, 8);
        assert_eq!(c.freecam_mode, "CAMERA");
    }
}
