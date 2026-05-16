use crate::ModId;
use std::path::{Path, PathBuf};

/// Canonical directory layout for a PANDA installation.
///
/// ```text
/// <root>/
///   library/
///     mods/
///       <mod-id>/
///         panda.json
///         gamedata/...
///   profiles/
///     <profile-name>.json
///   settings.json
///   logs/
/// ```
#[derive(Debug, Clone)]
pub struct PandaPaths {
    root: PathBuf,
}

impl PandaPaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn library_dir(&self) -> PathBuf {
        self.root.join("library")
    }

    pub fn mods_dir(&self) -> PathBuf {
        self.library_dir().join("mods")
    }

    pub fn mod_dir(&self, id: &ModId) -> PathBuf {
        self.mods_dir().join(id.as_str())
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    pub fn profile_file(&self, name: &str) -> PathBuf {
        self.profiles_dir().join(format!("{name}.json"))
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }
}
