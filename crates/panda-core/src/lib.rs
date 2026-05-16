//! Core types, manifest format, and library/profile state for PANDA.
//!
//! This crate is intentionally pure: no I/O against the network, no GUI, no
//! Tauri. Higher-level crates (`panda-deploy`, `panda-archive`, the Tauri
//! shell) compose it.

pub mod error;
pub mod hash;
pub mod id;
pub mod library;
pub mod manifest;
pub mod paths;
pub mod profile;

pub use error::{Error, Result};
pub use hash::FileHash;
pub use id::ModId;
pub use library::{InstalledMod, Library};
pub use manifest::{ModManifest, ModSource, SchemaVersion};
pub use paths::PandaPaths;
pub use profile::{Profile, ProfileEntry};
