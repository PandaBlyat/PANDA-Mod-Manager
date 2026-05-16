//! Archive extraction and `gamedata/` structure detection.
//!
//! Anomaly mods come as zip / 7z / rar of varying internal layouts:
//!
//! 1. `gamedata/` at the archive root (cleanest, most common)
//! 2. `My Cool Mod 1.0/gamedata/...` (one wrapper folder)
//! 3. `gamedata/` somewhere deeper, with extra README / fomod / patches
//!    folders alongside
//!
//! The extractor handles 1 and 2 transparently. For 3 we expose the layout
//! to the caller so the UI can ask the user which subfolder to use.
//!
//! RAR is not supported in pure Rust (the format is patent-encumbered for
//! decompression). For now we surface a clear error; the desktop shell can
//! shell out to `7z` if installed, or we can ship `unrar` later.

pub mod detect;
pub mod extract;

pub use detect::{detect_layout, ExtractedLayout};
pub use extract::{extract_to, ArchiveError};
