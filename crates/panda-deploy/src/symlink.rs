use panda_core::{Error, Result};
use std::path::Path;

/// What kind of link PANDA prefers, in priority order. On Windows, file
/// symlinks need either admin or Developer Mode; if both are unavailable
/// we fall back to hardlinks for files and junctions for directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymlinkKind {
    Symlink,
    Hardlink,
}

/// Create a file-level link from `src` (the real file in the mod library)
/// to `dest` (the path inside the user's gamedata/).
///
/// Tries a real symlink first; on Windows where that may fail without
/// Developer Mode, falls back to a hardlink. Hardlinks are equivalent for
/// the read-only access pattern Anomaly does, and they don't require any
/// privileges.
pub fn create_file(src: &Path, dest: &Path) -> Result<()> {
    if dest.exists() {
        remove(dest)?;
    }

    #[cfg(windows)]
    {
        match std::os::windows::fs::symlink_file(src, dest) {
            Ok(()) => return Ok(()),
            Err(e) => {
                tracing::debug!(?e, "symlink_file failed, trying hardlink");
                std::fs::hard_link(src, dest).map_err(|e| Error::io(dest, e))?;
                return Ok(());
            }
        }
    }

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dest).map_err(|e| Error::io(dest, e))?;
        Ok(())
    }
}

/// Remove a link (symlink or hardlink — both look like files for removal).
pub fn remove(path: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| Error::io(path, e))?;
    if meta.file_type().is_dir() {
        std::fs::remove_dir(path).map_err(|e| Error::io(path, e))
    } else {
        std::fs::remove_file(path).map_err(|e| Error::io(path, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn create_and_remove_file_link() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.txt");
        let dest = dir.path().join("nested").join("dest.txt");
        fs::write(&src, b"hello").unwrap();
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        create_file(&src, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"hello");

        // Mutate source — link should reflect the change for symlinks; for
        // hardlinks the inode is shared so mutation also propagates.
        let mut f = fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&src)
            .unwrap();
        f.write_all(b"world").unwrap();
        drop(f);
        assert_eq!(fs::read(&dest).unwrap(), b"world");

        remove(&dest).unwrap();
        assert!(!dest.exists());
        // Source must still exist.
        assert!(src.exists());
    }
}
