use panda_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Where the per-install ownership record lives, relative to the Anomaly
/// directory.
pub const DEPLOY_RECORD_PATH: &str = "_panda/deployed.json";

/// Persistent record of every link PANDA has created in the user's
/// `gamedata/`. Used to (a) un-deploy cleanly, (b) detect orphans on the
/// next plan, and (c) avoid touching files PANDA doesn't own.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeployedRecord {
    /// Relative path under `gamedata/` -> absolute target the link points
    /// to (the file inside the mod library).
    #[serde(default)]
    pub links: BTreeMap<String, PathBuf>,
}

impl DeployedRecord {
    pub fn load_or_default(anomaly_dir: &Path) -> Result<Self> {
        let path = anomaly_dir.join(DEPLOY_RECORD_PATH);
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = fs::read(&path).map_err(|e| Error::io(&path, e))?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn save(&self, anomaly_dir: &Path) -> Result<()> {
        let path = anomaly_dir.join(DEPLOY_RECORD_PATH);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let bytes = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &bytes).map_err(|e| Error::io(&tmp, e))?;
        fs::rename(&tmp, &path).map_err(|e| Error::io(&path, e))?;
        Ok(())
    }

    pub fn owns(&self, rel_path: &str) -> bool {
        self.links.contains_key(rel_path)
    }

    pub fn insert(&mut self, rel_path: String, target: PathBuf) {
        self.links.insert(rel_path, target);
    }

    pub fn remove(&mut self, rel_path: &str) {
        self.links.remove(rel_path);
    }
}
