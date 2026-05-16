use crate::{Error, ModId, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// One mod's slot in a profile's load order.
///
/// Order in [`Profile::entries`] *is* the load order: later entries override
/// earlier ones (last-wins, matching how MO2/Anomaly users think about it).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileEntry {
    pub mod_id: ModId,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// Load order, lowest priority first. Last enabled entry wins on conflict.
    #[serde(default)]
    pub entries: Vec<ProfileEntry>,
}

impl Profile {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            entries: Vec::new(),
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let bytes = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &bytes).map_err(|e| Error::io(&tmp, e))?;
        fs::rename(&tmp, path).map_err(|e| Error::io(path, e))?;
        Ok(())
    }

    /// Iterator over enabled entries in deployment order (lowest priority
    /// first).
    pub fn enabled_entries(&self) -> impl Iterator<Item = &ProfileEntry> {
        self.entries.iter().filter(|e| e.enabled)
    }

    pub fn add(&mut self, id: ModId) {
        if self.entries.iter().any(|e| e.mod_id == id) {
            return;
        }
        self.entries.push(ProfileEntry {
            mod_id: id,
            enabled: true,
        });
    }

    pub fn remove(&mut self, id: &ModId) {
        self.entries.retain(|e| e.mod_id != *id);
    }

    pub fn set_enabled(&mut self, id: &ModId, enabled: bool) {
        for e in &mut self.entries {
            if e.mod_id == *id {
                e.enabled = enabled;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_is_idempotent() {
        let mut p = Profile::new("default");
        let id = ModId::new("foo").unwrap();
        p.add(id.clone());
        p.add(id.clone());
        assert_eq!(p.entries.len(), 1);
    }

    #[test]
    fn enabled_filter_works() {
        let mut p = Profile::new("default");
        let a = ModId::new("a").unwrap();
        let b = ModId::new("b").unwrap();
        p.add(a.clone());
        p.add(b.clone());
        p.set_enabled(&a, false);
        let enabled: Vec<_> = p.enabled_entries().map(|e| e.mod_id.clone()).collect();
        assert_eq!(enabled, vec![b]);
    }
}
