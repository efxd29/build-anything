//! Enhanced Groups state (server-only addon): persistent groups, auto-join
//! (personal + global + forced), instant groups, group summary. Pure logic
//! + text persistence formats of this port (original store formats are
//! undocumented; behaviour is what is mirrored).

use crate::groups::{dist, Groups, PlayerInfo};
use crate::proto::GroupType;
use crate::{parse_uuid, uuid_string, Uuid};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutoJoin {
    pub group_name: String,
    pub password: String,
}

#[derive(Clone, Debug, Default)]
pub struct EnhancedState {
    /// player uuid -> auto-join target (persistent groups only)
    pub auto_join: BTreeMap<Uuid, AutoJoin>,
    pub global_auto_join: Option<AutoJoin>,
    pub global_force: bool,
}

impl EnhancedState {
    /// Which group a joining player should auto-join: personal wins unless
    /// global is forced.
    pub fn auto_join_for(&self, player: Uuid) -> Option<&AutoJoin> {
        if self.global_force {
            if let Some(g) = &self.global_auto_join {
                return Some(g);
            }
        }
        self.auto_join
            .get(&player)
            .or(self.global_auto_join.as_ref())
    }

    pub fn serialize_auto_join(&self) -> String {
        let mut out = String::new();
        if let Some(g) = &self.global_auto_join {
            out.push_str(&format!(
                "global\t{}\t{}\t{}\n",
                escape(&g.group_name),
                escape(&g.password),
                self.global_force
            ));
        }
        for (uuid, aj) in &self.auto_join {
            out.push_str(&format!(
                "{}\t{}\t{}\n",
                uuid_string(*uuid),
                escape(&aj.group_name),
                escape(&aj.password)
            ));
        }
        out
    }
    pub fn parse_auto_join(text: &str) -> Self {
        let mut st = Self::default();
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 3 {
                continue;
            }
            if parts[0] == "global" {
                st.global_auto_join = Some(AutoJoin {
                    group_name: unescape(parts[1]),
                    password: unescape(parts[2]),
                });
                st.global_force = parts.get(3).map(|v| *v == "true").unwrap_or(false);
            } else if let Some(uuid) = parse_uuid(parts[0]) {
                st.auto_join.insert(
                    uuid,
                    AutoJoin {
                        group_name: unescape(parts[1]),
                        password: unescape(parts[2]),
                    },
                );
            }
        }
        st
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Persistent groups store: one group per line,
/// name \t type \t hidden \t password (passwords are recoverable-form in
/// the original too, per research; the file lives in the server config dir).
pub fn serialize_persistent(groups: &Groups) -> String {
    let mut out = String::new();
    for g in groups.by_id.values().filter(|g| g.persistent) {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            escape(&g.name),
            g.kind.name(),
            g.hidden,
            escape(g.password.as_deref().unwrap_or(""))
        ));
    }
    out
}

pub fn restore_persistent(groups: &mut Groups, text: &str) -> usize {
    let mut n = 0;
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 4 {
            continue;
        }
        let name = unescape(parts[0]);
        if groups.find_by_name(&name).is_some() {
            continue;
        }
        let kind = GroupType::parse(parts[1]).unwrap_or(GroupType::Normal);
        let hidden = parts[2] == "true";
        let password = unescape(parts[3]);
        groups.create(
            &name,
            kind,
            if password.is_empty() { None } else { Some(password) },
            true,
            hidden,
        );
        n += 1;
    }
    n
}

/// Instant group: nearby ungrouped players (same dimension, within range of
/// the sender), including the sender. Returns member uuids.
pub fn instant_group_members(
    sender: &PlayerInfo,
    players: &[PlayerInfo],
    range: f64,
) -> Vec<Uuid> {
    let mut out = Vec::new();
    for p in players {
        if p.disabled {
            continue;
        }
        if p.uuid == sender.uuid {
            out.push(p.uuid);
            continue;
        }
        if p.group.is_some() || p.dimension != sender.dimension {
            continue;
        }
        if dist(sender.position, p.position) <= range {
            out.push(p.uuid);
        }
    }
    out
}

/// Chat summary lines for join (group_summary). Own wording.
pub fn group_summary(groups: &Groups, players: &[PlayerInfo]) -> Vec<String> {
    let mut lines = Vec::new();
    let visible: Vec<_> = groups.by_id.values().filter(|g| !g.hidden).collect();
    if visible.is_empty() {
        return lines;
    }
    lines.push("Voice chat groups:".to_owned());
    for g in visible {
        let names: Vec<&str> = players
            .iter()
            .filter(|p| g.members.contains(&p.uuid))
            .map(|p| p.name.as_str())
            .collect();
        lines.push(format!(
            "- {} ({}, {} member{}): {}",
            g.name,
            g.kind.name(),
            g.members.len(),
            if g.members.len() == 1 { "" } else { "s" },
            names.join(", ")
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::Groups;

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
    fn auto_join_priority() {
        let mut st = EnhancedState::default();
        st.auto_join.insert(
            1,
            AutoJoin {
                group_name: "mine".into(),
                password: "".into(),
            },
        );
        st.global_auto_join = Some(AutoJoin {
            group_name: "global".into(),
            password: "".into(),
        });
        assert_eq!(st.auto_join_for(1).unwrap().group_name, "mine");
        assert_eq!(st.auto_join_for(2).unwrap().group_name, "global");
        st.global_force = true;
        assert_eq!(st.auto_join_for(1).unwrap().group_name, "global");
        let rt = EnhancedState::parse_auto_join(&st.serialize_auto_join());
        assert_eq!(rt.auto_join_for(1).unwrap().group_name, "global");
        assert!(rt.global_force);
    }

    #[test]
    fn persistent_store_roundtrip() {
        let mut groups = Groups::new();
        groups.create("Base", GroupType::Isolated, Some("pw".into()), true, false);
        groups.create("Temp", GroupType::Normal, None, false, false);
        let text = serialize_persistent(&groups);
        assert!(text.contains("Base"));
        assert!(!text.contains("Temp"));
        let mut restored = Groups::new();
        assert_eq!(restore_persistent(&mut restored, &text), 1);
        let g = restored.find_by_name("base").unwrap();
        assert_eq!(g.kind, GroupType::Isolated);
        assert_eq!(g.password.as_deref(), Some("pw"));
        assert!(g.persistent);
    }

    #[test]
    fn instant_members() {
        let sender = player(1, 0.0, None);
        let players = vec![
            sender.clone(),
            player(2, 50.0, None),
            player(3, 500.0, None),
            player(4, 10.0, Some(99)),
        ];
        assert_eq!(instant_group_members(&sender, &players, 128.0), vec![1, 2]);
    }
}
