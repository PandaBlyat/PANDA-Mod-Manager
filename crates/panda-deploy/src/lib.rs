//! Symlink-based deployment engine.
//!
//! Given a profile (ordered list of mods) and an Anomaly install directory,
//! computes the set of symlinks that must exist inside `gamedata/` and
//! diffs against what's currently on disk. Apply the diff and the user's
//! install matches the profile.
//!
//! Conflict policy: profile order is "lowest-priority first." When two
//! enabled mods both ship the same relative path under `gamedata/`, the
//! later entry wins. The earlier entry's file is skipped (and the conflict
//! is reported in the deployment plan so the UI can show it).
//!
//! Safety: PANDA only ever touches links it created. We track ownership via
//! a sidecar manifest at `<anomaly>/_panda/deployed.json`. Files in
//! `gamedata/` that PANDA didn't create are moved to `_panda/backup/` on
//! first deployment so the user's pre-existing files aren't lost.

pub mod conflict;
pub mod deployed;
pub mod plan;
pub mod symlink;

pub use conflict::{Conflict, ConflictMap};
pub use deployed::{DeployedRecord, DEPLOY_RECORD_PATH};
pub use plan::{DeployPlan, PlanAction, PlanBuilder};
pub use symlink::SymlinkKind;

use panda_core::{Error, InstalledMod, ModId, Profile, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn};

/// Top-level deployment driver. Stateless wrapper around the planner +
/// executor.
pub struct Deployer<'a> {
    pub anomaly_dir: &'a Path,
}

impl<'a> Deployer<'a> {
    pub fn new(anomaly_dir: &'a Path) -> Self {
        Self { anomaly_dir }
    }

    /// Build a plan from a profile + the library snapshot, without touching
    /// the filesystem. Pure function (modulo file existence checks for the
    /// mods being indexed).
    pub fn plan(&self, profile: &Profile, library: &[InstalledMod]) -> Result<DeployPlan> {
        let by_id: HashMap<&ModId, &InstalledMod> = library.iter().map(|m| (m.id(), m)).collect();
        let mut builder = PlanBuilder::new(self.anomaly_dir);

        // Profile order is lowest-priority-first; we iterate in reverse so
        // the highest-priority mod claims each path first and we know the
        // earlier ones are losing the conflict.
        let mut chosen: HashMap<String, ModId> = HashMap::new();
        let mut conflicts = ConflictMap::default();

        for entry in profile.enabled_entries().collect::<Vec<_>>().iter().rev() {
            let installed = match by_id.get(&entry.mod_id) {
                Some(m) => *m,
                None => {
                    warn!(mod_id = %entry.mod_id, "profile references missing mod; skipping");
                    continue;
                }
            };
            for rel in walk_gamedata(&installed.gamedata_dir())? {
                if let Some(winner) = chosen.get(&rel) {
                    conflicts.add(rel.clone(), winner.clone(), entry.mod_id.clone());
                } else {
                    chosen.insert(rel.clone(), entry.mod_id.clone());
                    builder.add_link(&rel, &installed.gamedata_dir().join(&rel));
                }
            }
        }

        let existing = DeployedRecord::load_or_default(self.anomaly_dir)?;
        let plan = builder.finish(existing, conflicts);
        Ok(plan)
    }

    /// Execute a previously-built plan. Idempotent: re-running with the same
    /// inputs is a no-op.
    pub fn apply(&self, plan: &DeployPlan) -> Result<DeployedRecord> {
        info!(actions = plan.actions.len(), "applying deployment plan");
        let gamedata = self.anomaly_dir.join("gamedata");
        std::fs::create_dir_all(&gamedata).map_err(|e| Error::io(&gamedata, e))?;

        let backup_root = self.anomaly_dir.join("_panda").join("backup");

        let mut record = plan.previous.clone();

        for action in &plan.actions {
            match action {
                PlanAction::CreateLink { rel_path, target } => {
                    let dest = gamedata.join(rel_path);
                    if let Some(parent) = dest.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
                    }
                    // If something else exists at the path and we don't own
                    // it, back it up.
                    if dest.exists() && !record.owns(rel_path) {
                        backup_existing(&dest, rel_path, &backup_root)?;
                    } else if dest.exists() {
                        // We own it — remove the old link before recreating.
                        symlink::remove(&dest)?;
                    }
                    symlink::create_file(target, &dest)?;
                    record.insert(rel_path.clone(), target.clone());
                    debug!(?rel_path, "linked");
                }
                PlanAction::RemoveLink { rel_path } => {
                    let dest = gamedata.join(rel_path);
                    if dest.exists() {
                        symlink::remove(&dest)?;
                    }
                    record.remove(rel_path);
                    debug!(?rel_path, "unlinked");
                }
            }
        }

        // Best-effort: prune now-empty directories under gamedata/ that we
        // created. We don't recurse into directories that contain user
        // data; rmdir just fails on non-empty dirs, which is fine.
        prune_empty_dirs(&gamedata);

        record.save(self.anomaly_dir)?;
        Ok(record)
    }
}

fn walk_gamedata(root: &Path) -> Result<Vec<String>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let entry = entry.map_err(|e| {
            Error::io(
                e.path()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| root.to_path_buf()),
                e.into_io_error()
                    .unwrap_or_else(|| std::io::Error::other("walkdir error")),
            )
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .expect("walked child is under root");
        // Use forward slashes for the canonical path key so plans are
        // comparable across platforms (matters once we import .panda
        // packs created on different OSes).
        let s = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        out.push(s);
    }
    Ok(out)
}

fn backup_existing(src: &Path, rel_path: &str, backup_root: &Path) -> Result<()> {
    let dest = backup_root.join(rel_path);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
    }
    // If a backup already exists, keep the older one — the user's vanilla
    // file is more valuable than an intermediate state PANDA produced.
    if dest.exists() {
        symlink::remove(src)?;
        return Ok(());
    }
    std::fs::rename(src, &dest).map_err(|e| Error::io(src, e))?;
    Ok(())
}

fn prune_empty_dirs(root: &Path) {
    // Walk depth-first and try rmdir on each directory we encounter.
    // Failures are expected (non-empty) and silently ignored.
    let walker = walkdir::WalkDir::new(root)
        .contents_first(true)
        .follow_links(false);
    for entry in walker.into_iter().flatten() {
        if entry.file_type().is_dir() && entry.path() != root {
            let _ = std::fs::remove_dir(entry.path());
        }
    }
}
