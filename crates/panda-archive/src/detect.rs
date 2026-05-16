use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// What we found inside an extracted archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractedLayout {
    /// A `gamedata/` directory was found. Its parent is the "mod root" we
    /// should treat as the source for deployment.
    GamedataAt {
        /// Absolute path to the directory that *contains* `gamedata/`.
        mod_root: PathBuf,
    },
    /// No `gamedata/` directory found. Caller decides what to do (manual
    /// pick, treat as fomod, reject).
    NoGamedata,
    /// Multiple `gamedata/` directories at incompatible depths. Caller
    /// must disambiguate.
    Ambiguous { candidates: Vec<PathBuf> },
}

/// Walk `extracted_dir` and identify the canonical mod root.
///
/// Heuristic:
/// - Find every directory literally named `gamedata` (case-insensitive).
/// - If exactly one, return its parent as the mod root.
/// - If several share the same parent (i.e. `gamedata/` sits next to
///   `optional/gamedata/`), prefer the *shallowest* one.
/// - If shallowest is unique, return it; otherwise mark ambiguous.
pub fn detect_layout(extracted_dir: &Path) -> ExtractedLayout {
    let mut candidates: Vec<(usize, PathBuf)> = Vec::new();
    for entry in WalkDir::new(extracted_dir)
        .max_depth(6) // Don't descend forever in pathological archives.
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name == "gamedata" {
            let depth = entry.depth();
            candidates.push((depth, entry.into_path()));
        }
    }

    if candidates.is_empty() {
        return ExtractedLayout::NoGamedata;
    }

    candidates.sort_by_key(|(d, _)| *d);
    let min_depth = candidates[0].0;
    let shallowest: Vec<_> = candidates
        .iter()
        .filter(|(d, _)| *d == min_depth)
        .map(|(_, p)| p.clone())
        .collect();

    if shallowest.len() == 1 {
        let gamedata = shallowest.into_iter().next().unwrap();
        let mod_root = gamedata.parent().unwrap_or(extracted_dir).to_path_buf();
        ExtractedLayout::GamedataAt { mod_root }
    } else {
        ExtractedLayout::Ambiguous {
            candidates: shallowest,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn detects_root_gamedata() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("gamedata/configs")).unwrap();
        match detect_layout(dir.path()) {
            ExtractedLayout::GamedataAt { mod_root } => assert_eq!(mod_root, dir.path()),
            other => panic!("expected GamedataAt, got {other:?}"),
        }
    }

    #[test]
    fn detects_wrapper_folder() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("My Mod 1.0/gamedata/configs")).unwrap();
        match detect_layout(dir.path()) {
            ExtractedLayout::GamedataAt { mod_root } => {
                assert_eq!(mod_root, dir.path().join("My Mod 1.0"));
            }
            other => panic!("expected GamedataAt, got {other:?}"),
        }
    }

    #[test]
    fn handles_no_gamedata() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("docs")).unwrap();
        assert_eq!(detect_layout(dir.path()), ExtractedLayout::NoGamedata);
    }

    #[test]
    fn flags_ambiguous_at_same_depth() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("variant_a/gamedata/x")).unwrap();
        fs::create_dir_all(dir.path().join("variant_b/gamedata/y")).unwrap();
        match detect_layout(dir.path()) {
            ExtractedLayout::Ambiguous { candidates } => assert_eq!(candidates.len(), 2),
            other => panic!("expected Ambiguous, got {other:?}"),
        }
    }
}
