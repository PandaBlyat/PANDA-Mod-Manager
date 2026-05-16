use panda_core::ModId;
use serde::Serialize;
use std::collections::BTreeMap;

/// Where two enabled mods both ship the same gamedata path. The winner is
/// the higher-priority mod (later in the profile load order); the losers
/// are the ones that get shadowed.
#[derive(Debug, Clone, Serialize)]
pub struct Conflict {
    pub rel_path: String,
    pub winner: ModId,
    pub losers: Vec<ModId>,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct ConflictMap {
    /// Keyed by relative path so the UI can sort and group.
    pub by_path: BTreeMap<String, Conflict>,
}

impl ConflictMap {
    pub fn add(&mut self, rel_path: String, winner: ModId, loser: ModId) {
        self.by_path
            .entry(rel_path.clone())
            .or_insert_with(|| Conflict {
                rel_path,
                winner,
                losers: Vec::new(),
            })
            .losers
            .push(loser);
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }
}
