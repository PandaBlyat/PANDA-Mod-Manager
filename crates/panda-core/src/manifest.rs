use crate::{Error, FileHash, ModId, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Current manifest schema version. Bump when making non-additive changes.
pub const CURRENT_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SchemaVersion(pub u32);

impl Default for SchemaVersion {
    fn default() -> Self {
        Self(CURRENT_SCHEMA)
    }
}

/// Where the mod's archive originally came from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModSource {
    /// User dropped/selected a local archive. We keep just the original
    /// filename for display; the archive itself isn't retained.
    LocalFile { original_filename: String },
    /// Direct download URL (any host). May or may not be a ModDB mirror.
    Url { url: String },
    /// Resolved through a ModDB page. We keep both the page URL and the
    /// resolved mirror URL we actually downloaded from.
    ModDb {
        page_url: String,
        mirror_url: Option<String>,
        moddb_id: Option<String>,
    },
}

/// Per-mod manifest, written to `<library>/mods/<id>/panda.json`.
///
/// Everything PANDA knows about an installed mod lives here. The on-disk
/// `gamedata/` subtree under the same directory is the actual content.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModManifest {
    #[serde(default)]
    pub schema: SchemaVersion,
    pub id: ModId,
    pub display_name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    pub source: ModSource,
    /// SHA-256 of the source archive, for dedup and version-bump detection.
    #[serde(default)]
    pub archive_hash: Option<FileHash>,
    /// Files this mod contributes, keyed by their path *relative to the mod
    /// root* (i.e. starting with `gamedata/`). Value is the file's SHA-256.
    /// Sorted by key (BTreeMap) so manifests diff cleanly in git.
    #[serde(default)]
    pub files: BTreeMap<String, FileHash>,
    /// Unix epoch seconds. Set at install time.
    pub installed_at: u64,
}

impl ModManifest {
    pub const FILE_NAME: &'static str = "panda.json";

    pub fn load(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
        let m: Self = serde_json::from_slice(&bytes)?;
        if m.schema.0 > CURRENT_SCHEMA {
            return Err(Error::UnsupportedSchema {
                found: m.schema.0,
                supported: CURRENT_SCHEMA,
            });
        }
        Ok(m)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let bytes = serde_json::to_vec_pretty(self)?;
        // Best-effort atomic write via tempfile in the same directory.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &bytes).map_err(|e| Error::io(&tmp, e))?;
        fs::rename(&tmp, path).map_err(|e| Error::io(path, e))?;
        Ok(())
    }

    /// Convenience: the manifest path for a given mod root directory.
    pub fn path_in(mod_root: &Path) -> PathBuf {
        mod_root.join(Self::FILE_NAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_through_json() {
        let m = ModManifest {
            schema: SchemaVersion::default(),
            id: ModId::new("test-mod").unwrap(),
            display_name: "Test Mod".into(),
            version: Some("1.0".into()),
            author: Some("anon".into()),
            description: None,
            source: ModSource::LocalFile {
                original_filename: "test.zip".into(),
            },
            archive_hash: None,
            files: BTreeMap::new(),
            installed_at: 0,
        };
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("panda.json");
        m.save(&p).unwrap();
        let loaded = ModManifest::load(&p).unwrap();
        assert_eq!(loaded.id, m.id);
        assert_eq!(loaded.display_name, m.display_name);
    }

    #[test]
    fn rejects_future_schema() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("panda.json");
        fs::write(
            &p,
            br#"{
            "schema": 9999,
            "id": "x",
            "display_name": "X",
            "source": { "kind": "local_file", "original_filename": "x.zip" },
            "installed_at": 0
        }"#,
        )
        .unwrap();
        let err = ModManifest::load(&p).unwrap_err();
        assert!(matches!(err, Error::UnsupportedSchema { .. }));
    }
}
