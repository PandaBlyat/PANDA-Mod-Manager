use crate::{Error, ModId, ModManifest, PandaPaths, Result};
use std::fs;
use std::path::PathBuf;
use tracing::warn;

/// One installed mod, as discovered on disk.
#[derive(Debug, Clone)]
pub struct InstalledMod {
    pub manifest: ModManifest,
    /// Absolute path to the mod's root directory (containing `panda.json`
    /// and `gamedata/`).
    pub root: PathBuf,
}

impl InstalledMod {
    pub fn gamedata_dir(&self) -> PathBuf {
        self.root.join("gamedata")
    }

    pub fn id(&self) -> &ModId {
        &self.manifest.id
    }
}

/// On-disk view of `<paths.mods_dir()>`.
///
/// Cheap to construct; calling [`Library::scan`] walks the directory once
/// and loads each mod's manifest. The result is owned, so callers can keep
/// it without holding any I/O resources.
pub struct Library {
    paths: PandaPaths,
}

impl Library {
    pub fn new(paths: PandaPaths) -> Self {
        Self { paths }
    }

    pub fn paths(&self) -> &PandaPaths {
        &self.paths
    }

    /// Ensure the standard directory layout exists.
    pub fn ensure_layout(&self) -> Result<()> {
        for dir in [
            self.paths.library_dir(),
            self.paths.mods_dir(),
            self.paths.profiles_dir(),
            self.paths.logs_dir(),
        ] {
            fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
        }
        Ok(())
    }

    /// Scan the mods directory and return every installed mod whose manifest
    /// loads cleanly. Mods with broken manifests are logged and skipped
    /// rather than aborting the whole scan.
    pub fn scan(&self) -> Result<Vec<InstalledMod>> {
        let mods_dir = self.paths.mods_dir();
        let mut out = Vec::new();
        let entries = match fs::read_dir(&mods_dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(Error::io(&mods_dir, e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| Error::io(&mods_dir, e))?;
            let path = entry.path();
            let ft = entry.file_type().map_err(|e| Error::io(&path, e))?;
            if !ft.is_dir() {
                continue;
            }
            let manifest_path = ModManifest::path_in(&path);
            if !manifest_path.exists() {
                continue;
            }
            match ModManifest::load(&manifest_path) {
                Ok(manifest) => out.push(InstalledMod {
                    manifest,
                    root: path,
                }),
                Err(e) => {
                    warn!(?manifest_path, error = ?e, "skipping mod with unreadable manifest")
                }
            }
        }
        out.sort_by(|a, b| a.id().as_str().cmp(b.id().as_str()));
        Ok(out)
    }

    pub fn find(&self, id: &ModId) -> Result<Option<InstalledMod>> {
        let root = self.paths.mod_dir(id);
        let manifest_path = ModManifest::path_in(&root);
        if !manifest_path.exists() {
            return Ok(None);
        }
        Ok(Some(InstalledMod {
            manifest: ModManifest::load(&manifest_path)?,
            root,
        }))
    }

    /// Remove an installed mod's directory entirely. Caller is responsible
    /// for first un-deploying any active symlinks pointing into it.
    pub fn remove(&self, id: &ModId) -> Result<()> {
        let dir = self.paths.mod_dir(id);
        if !dir.exists() {
            return Err(Error::ModNotFound(id.to_string()));
        }
        fs::remove_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ModSource, SchemaVersion};
    use std::collections::BTreeMap;

    fn write_mod(paths: &PandaPaths, id: &str) {
        let mod_id = ModId::new(id).unwrap();
        let root = paths.mod_dir(&mod_id);
        fs::create_dir_all(root.join("gamedata")).unwrap();
        let m = ModManifest {
            schema: SchemaVersion::default(),
            id: mod_id,
            display_name: id.to_string(),
            version: None,
            author: None,
            description: None,
            source: ModSource::LocalFile {
                original_filename: "x.zip".into(),
            },
            archive_hash: None,
            files: BTreeMap::new(),
            installed_at: 0,
        };
        m.save(&ModManifest::path_in(&root)).unwrap();
    }

    #[test]
    fn scan_returns_sorted_mods() {
        let dir = tempfile::tempdir().unwrap();
        let paths = PandaPaths::new(dir.path());
        let lib = Library::new(paths.clone());
        lib.ensure_layout().unwrap();
        write_mod(&paths, "zebra");
        write_mod(&paths, "alpha");
        write_mod(&paths, "mid");
        let mods = lib.scan().unwrap();
        let ids: Vec<_> = mods.iter().map(|m| m.id().as_str().to_string()).collect();
        assert_eq!(ids, vec!["alpha", "mid", "zebra"]);
    }

    #[test]
    fn scan_empty_when_no_mods_dir() {
        let dir = tempfile::tempdir().unwrap();
        let paths = PandaPaths::new(dir.path());
        let lib = Library::new(paths);
        let mods = lib.scan().unwrap();
        assert!(mods.is_empty());
    }
}
