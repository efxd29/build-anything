//! Group model + proximity/group routing, mirroring documented behaviour:
//! normal groups: members hear nearby non-members, non-members do not hear
//! members. Open: both ways. Isolated: members only, and nearby non-members
//! are not heard by members. Group voice ignores distance. Proximity voice
//! is same-dimension within max_voice_distance (whisper_distance when
//! whispering). Spectators: heard only with spectator_interaction, hear
//! proximity only with spectator_player_possession (simplified: possession
//! = hear as the possessed player would; here, hear proximity).

use crate::config::ServerConfig;
use crate::proto::{GroupInfo, GroupType};
use crate::{parse_uuid, Uuid, ZERO_UUID};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    pub kind: GroupType,
    pub password: Option<String>,
    pub persistent: bool,
    pub hidden: bool,
    pub members: BTreeSet<Uuid>,
}
impl Group {
    pub fn info(&self) -> GroupInfo {
        GroupInfo {
            id: self.id,
            name: self.name.clone(),
            kind: self.kind,
            has_password: self.password.is_some(),
            persistent: self.persistent,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Groups {
    pub by_id: BTreeMap<Uuid, Group>,
    next: u128,
}
impl Groups {
    pub fn new() -> Self {
        Self {
            by_id: BTreeMap::new(),
            next: 1,
        }
    }
    fn fresh_id(&mut self) -> Uuid {
        // Deterministic ids from a counter mixed with a fixed tag; the server
        // seeds `next` from time/random at startup via `seed`.
        loop {
            self.next = self.next.wrapping_add(1);
            let id = self.next ^ 0x766f_6963_6563_6861_7400_0000_0000_0000u128;
            if id != ZERO_UUID && !self.by_id.contains_key(&id) {
                return id;
            }
        }
    }
    pub fn seed(&mut self, v: u128) {
        self.next = v;
    }
    pub fn create(
        &mut self,
        name: &str,
        kind: GroupType,
        password: Option<String>,
        persistent: bool,
        hidden: bool,
    ) -> Uuid {
        let id = self.fresh_id();
        self.by_id.insert(
            id,
            Group {
                id,
                name: name.to_owned(),
                kind,
                password: password.filter(|p| !p.is_empty()),
                persistent,
                hidden,
                members: BTreeSet::new(),
            },
        );
        id
    }
    pub fn insert(&mut self, g: Group) {
        self.by_id.insert(g.id, g);
    }
    pub fn get(&self, id: Uuid) -> Option<&Group> {
        self.by_id.get(&id)
    }
    pub fn get_mut(&mut self, id: Uuid) -> Option<&mut Group> {
        self.by_id.get_mut(&id)
    }
    pub fn find_by_name(&self, name: &str) -> Option<&Group> {
        self.by_id
            .values()
            .find(|g| g.name.eq_ignore_ascii_case(name))
    }
    /// `/voicechat join <group-name-or-id>`: exact UUID (dashed or not)
    /// first, then case-insensitive name.
    pub fn find_by_name_or_id(&self, name_or_id: &str) -> Option<&Group> {
        if let Some(id) = parse_uuid(name_or_id.trim()) {
            if let Some(g) = self.by_id.get(&id) {
                return Some(g);
            }
        }
        self.find_by_name(name_or_id)
    }
    pub fn group_of(&self, player: Uuid) -> Option<Uuid> {
        self.by_id
            .values()
            .find(|g| g.members.contains(&player))
            .map(|g| g.id)
    }
    /// Join a group. Returns Err(reason) for wrong password / missing group.
    /// `bypass_password` is for invites and force-join.
    pub fn join(
        &mut self,
        player: Uuid,
        group: Uuid,
        password: &str,
        bypass_password: bool,
    ) -> Result<Option<Uuid>, &'static str> {
        let g = self.by_id.get(&group).ok_or("group does not exist")?;
        if !bypass_password {
            if let Some(pw) = &g.password {
                if pw != password {
                    return Err("wrong password");
                }
            }
        }
        let old = self.leave(player);
        if let Some(g) = self.by_id.get_mut(&group) {
            g.members.insert(player);
        }
        Ok(old)
    }
    /// Leave current group; removes the group if it emptied and is not
    /// persistent. Returns the group left, if any.
    pub fn leave(&mut self, player: Uuid) -> Option<Uuid> {
        let gid = self.group_of(player)?;
        let remove = if let Some(g) = self.by_id.get_mut(&gid) {
            g.members.remove(&player);
            g.members.is_empty() && !g.persistent
        } else {
            false
        };
        if remove {
            self.by_id.remove(&gid);
        }
        Some(gid)
    }
    pub fn remove(&mut self, group: Uuid) -> Option<Group> {
        self.by_id.remove(&group)
    }
    pub fn visible_infos(&self) -> Vec<GroupInfo> {
        self.by_id
            .values()
            .filter(|g| !g.hidden)
            .map(|g| g.info())
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct PlayerInfo {
    pub uuid: Uuid,
    pub name: String,
    pub dimension: String,
    pub position: [f64; 3],
    pub group: Option<Uuid>,
    pub muted: bool,
    pub disabled: bool,
    pub spectator: bool,
    pub permission: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Proximity,
    Group,
}

/// Who hears `speaker` (whispering or not), and how. Disabled players
/// neither send nor receive; muted players do not send (checked by caller
/// for the speaker, here for completeness).
pub fn receivers(
    speaker: &PlayerInfo,
    whisper: bool,
    players: &[PlayerInfo],
    groups: &Groups,
    cfg: &ServerConfig,
) -> Vec<(Uuid, Route)> {
    if speaker.disabled || speaker.muted {
        return Vec::new();
    }
    if speaker.spectator && !cfg.spectator_interaction {
        return Vec::new();
    }
    let range = if whisper {
        cfg.whisper_distance as f64
    } else if cfg.broadcast_range >= 0.0 {
        // broadcast_range (>= 0) widens packet delivery beyond audible
        // max_voice_distance; client attenuation still uses max distance.
        // -1 (default) = delivery range is max_voice_distance.
        (cfg.max_voice_distance as f64).max(cfg.broadcast_range as f64)
    } else {
        cfg.max_voice_distance as f64
    };
    let speaker_group = speaker.group.and_then(|id| groups.get(id));
    let mut out = Vec::new();
    for p in players {
        if p.uuid == speaker.uuid || p.disabled {
            continue;
        }
        let same_group = speaker.group.is_some() && p.group == speaker.group;
        if same_group {
            out.push((p.uuid, Route::Group));
            continue;
        }
        // Proximity path.
        if p.spectator && !cfg.spectator_player_possession {
            continue;
        }
        if p.dimension != speaker.dimension {
            continue;
        }
        let d = dist(speaker.position, p.position);
        if d > range {
            continue;
        }
        let heard = match (speaker_group, p.group.and_then(|id| groups.get(id))) {
            // Ungrouped speaker: heard by ungrouped, normal and open members;
            // not by isolated members.
            (None, None) => true,
            (None, Some(g)) => g.kind != GroupType::Isolated,
            // Grouped speaker to outsider: only open groups are heard outside.
            (Some(g), _) => g.kind == GroupType::Open,
        };
        if heard {
            out.push((p.uuid, Route::Proximity));
        }
    }
    out
}

pub fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Linear falloff gain the client applies for proximity voice:
/// 1 at the speaker, 0 at max distance (original curve undocumented;
/// Horizon positional playback uses the same linear shape).
pub fn proximity_gain(distance: f32, max_distance: f32) -> f32 {
    if max_distance <= 0.0 {
        return 0.0;
    }
    (1.0 - distance / max_distance).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(uuid: u128, x: f64, group: Option<Uuid>) -> PlayerInfo {
        PlayerInfo {
            uuid,
            name: format!("p{uuid}"),
            dimension: "minecraft:overworld".into(),
            position: [x, 64.0, 0.0],
            group,
            muted: false,
            disabled: false,
            spectator: false,
            permission: 0,
        }
    }

    #[test]
    fn proximity_and_whisper_range() {
        let cfg = ServerConfig::default();
        let groups = Groups::new();
        let s = player(1, 0.0, None);
        let near = player(2, 10.0, None);
        let far = player(3, 100.0, None);
        let mid = player(4, 30.0, None);
        let all = vec![s.clone(), near, far, mid];
        let r = receivers(&s, false, &all, &groups, &cfg);
        assert_eq!(r.len(), 2); // near + mid
        let r = receivers(&s, true, &all, &groups, &cfg);
        assert_eq!(r.len(), 1); // whisper 24: only near
    }

    #[test]
    fn group_types() {
        let cfg = ServerConfig::default();
        for (kind, outsider_hears_grouped, member_hears_ungrouped) in [
            (GroupType::Normal, false, true),
            (GroupType::Open, true, true),
            (GroupType::Isolated, false, false),
        ] {
            let mut groups = Groups::new();
            let gid = groups.create("g", kind, None, false, false);
            groups.join(1, gid, "", false).unwrap();
            groups.join(2, gid, "", false).unwrap();
            let member = player(1, 0.0, Some(gid));
            let member2 = player(2, 500.0, Some(gid)); // far: group ignores distance
            let outsider = player(3, 5.0, None);
            let all = vec![member.clone(), member2, outsider.clone()];
            let r = receivers(&member, false, &all, &groups, &cfg);
            assert!(r.contains(&(2, Route::Group)), "{kind:?} group member");
            assert_eq!(
                r.iter().any(|(u, _)| *u == 3),
                outsider_hears_grouped,
                "{kind:?} outsider hears grouped"
            );
            let r = receivers(&outsider, false, &all, &groups, &cfg);
            assert_eq!(
                r.iter().any(|(u, _)| *u == 1),
                member_hears_ungrouped,
                "{kind:?} member hears ungrouped"
            );
        }
    }

    #[test]
    fn password_and_lifecycle() {
        let mut groups = Groups::new();
        let gid = groups.create("secret", GroupType::Normal, Some("pw".into()), false, false);
        assert!(groups.join(1, gid, "wrong", false).is_err());
        assert!(groups.join(1, gid, "pw", false).is_ok());
        assert_eq!(groups.group_of(1), Some(gid));
        groups.leave(1);
        assert!(groups.get(gid).is_none(), "non-persistent empty group vanishes");
        let pid = groups.create("keep", GroupType::Open, None, true, false);
        groups.join(1, pid, "", false).unwrap();
        groups.leave(1);
        assert!(groups.get(pid).is_some(), "persistent group survives empty");
    }

    #[test]
    fn broadcast_range_and_join_by_id() {
        let mut cfg = ServerConfig::default();
        let mut groups = Groups::new();
        let gid = groups.create("Base", GroupType::Normal, None, true, false);
        assert_eq!(groups.find_by_name_or_id(&crate::uuid_string(gid)).unwrap().id, gid);
        assert_eq!(groups.find_by_name_or_id("base").unwrap().id, gid);
        assert!(groups.find_by_name_or_id("nope").is_none());
        let s = player(1, 0.0, None);
        let far = player(2, 80.0, None); // beyond 48, within broadcast 100
        let all = vec![s.clone(), far];
        assert!(receivers(&s, false, &all, &groups, &cfg).is_empty());
        cfg.broadcast_range = 100.0;
        assert_eq!(receivers(&s, false, &all, &groups, &cfg).len(), 1);
        // Whisper is not widened by broadcast_range.
        assert!(receivers(&s, true, &all, &groups, &cfg).is_empty());
    }

    #[test]
    fn disabled_muted_spectator() {
        let cfg = ServerConfig::default();
        let groups = Groups::new();
        let mut s = player(1, 0.0, None);
        let other = player(2, 5.0, None);
        s.muted = true;
        assert!(receivers(&s, false, &[s.clone(), other.clone()], &groups, &cfg).is_empty());
        s.muted = false;
        s.spectator = true;
        assert!(receivers(&s, false, &[s.clone(), other.clone()], &groups, &cfg).is_empty());
        let mut cfg2 = cfg.clone();
        cfg2.spectator_interaction = true;
        assert_eq!(
            receivers(&s.clone(), false, &[s, other], &groups, &cfg2).len(),
            1
        );
    }
}
