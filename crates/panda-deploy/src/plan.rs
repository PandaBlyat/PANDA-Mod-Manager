use crate::{ConflictMap, DeployedRecord};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One filesystem operation in a deployment plan.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanAction {
    CreateLink { rel_path: String, target: PathBuf },
    RemoveLink { rel_path: String },
}

/// A diff between the current deployed state and the desired state. Apply
/// it with [`crate::Deployer::apply`].
#[derive(Debug, Clone, Serialize)]
pub struct DeployPlan {
    pub anomaly_dir: PathBuf,
    pub actions: Vec<PlanAction>,
    pub conflicts: ConflictMap,
    /// Snapshot of the previous deployed record, used by `apply` to track
    /// orphans and ownership.
    pub previous: DeployedRecord,
}

impl DeployPlan {
    pub fn is_noop(&self) -> bool {
        self.actions.is_empty()
    }
}

/// Accumulates desired links during planning. Diffing against the existing
/// record happens in `finish`.
pub struct PlanBuilder {
    anomaly_dir: PathBuf,
    desired: BTreeMap<String, PathBuf>,
}

impl PlanBuilder {
    pub fn new(anomaly_dir: &Path) -> Self {
        Self {
            anomaly_dir: anomaly_dir.to_path_buf(),
            desired: BTreeMap::new(),
        }
    }

    pub fn add_link(&mut self, rel_path: &str, target: &Path) {
        // Caller (Deployer::plan) guarantees no duplicate keys because the
        // highest-priority mod claims each path first.
        self.desired
            .insert(rel_path.to_string(), target.to_path_buf());
    }

    pub fn finish(self, previous: DeployedRecord, conflicts: ConflictMap) -> DeployPlan {
        let mut actions = Vec::new();

        // Remove links that exist now but aren't desired anymore.
        for rel in previous.links.keys() {
            if !self.desired.contains_key(rel) {
                actions.push(PlanAction::RemoveLink {
                    rel_path: rel.clone(),
                });
            }
        }

        // Create links that are desired and either don't exist or point to a
        // different target.
        for (rel, target) in &self.desired {
            let needs_create = match previous.links.get(rel) {
                Some(existing) => existing != target,
                None => true,
            };
            if needs_create {
                actions.push(PlanAction::CreateLink {
                    rel_path: rel.clone(),
                    target: target.clone(),
                });
            }
        }

        DeployPlan {
            anomaly_dir: self.anomaly_dir,
            actions,
            conflicts,
            previous,
        }
    }
}
