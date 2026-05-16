use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;
use tracing::warn;

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("7z error: {0}")]
    SevenZ(String),
    #[error("rar archives are not supported in this build")]
    RarUnsupported,
    #[error("unrecognized archive format: {0}")]
    Unknown(String),
    #[error("archive entry path escapes extraction root: {0}")]
    Traversal(PathBuf),
}

impl ArchiveError {
    fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Extract `archive` into `dest_dir`, dispatching on file extension.
/// `dest_dir` must already exist and be empty (or the caller is OK with
/// overwriting).
pub fn extract_to(archive: &Path, dest_dir: &Path) -> Result<(), ArchiveError> {
    let ext = archive
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());

    match ext.as_deref() {
        Some("zip") => extract_zip(archive, dest_dir),
        Some("7z") => extract_7z(archive, dest_dir),
        Some("rar") => Err(ArchiveError::RarUnsupported),
        Some(other) => Err(ArchiveError::Unknown(other.to_string())),
        None => Err(ArchiveError::Unknown("(no extension)".into())),
    }
}

fn extract_zip(archive: &Path, dest_dir: &Path) -> Result<(), ArchiveError> {
    let f = File::open(archive).map_err(|e| ArchiveError::io(archive, e))?;
    let mut zip = zip::ZipArchive::new(f)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let raw_name = match entry.enclosed_name() {
            Some(n) => n.to_path_buf(),
            None => {
                warn!(name = entry.name(), "skipping zip entry with unsafe path");
                continue;
            }
        };
        let dest = safe_join(dest_dir, &raw_name)?;
        if entry.is_dir() {
            fs::create_dir_all(&dest).map_err(|e| ArchiveError::io(&dest, e))?;
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| ArchiveError::io(parent, e))?;
            }
            let mut out = File::create(&dest).map_err(|e| ArchiveError::io(&dest, e))?;
            io::copy(&mut entry, &mut out).map_err(|e| ArchiveError::io(&dest, e))?;
        }
    }
    Ok(())
}

fn extract_7z(archive: &Path, dest_dir: &Path) -> Result<(), ArchiveError> {
    sevenz_rust2::decompress_file(archive, dest_dir)
        .map_err(|e| ArchiveError::SevenZ(e.to_string()))
}

/// Join `base` with `rel`, refusing any component that would escape `base`.
fn safe_join(base: &Path, rel: &Path) -> Result<PathBuf, ArchiveError> {
    let mut out = base.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(c) => out.push(c),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::Traversal(rel.to_path_buf()));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let f = File::create(path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, body) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(body).unwrap();
        }
        zw.finish().unwrap();
    }

    #[test]
    fn extracts_simple_zip() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        make_zip(
            &archive,
            &[("gamedata/configs/x.ltx", b"[section]\nkey = value\n")],
        );
        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        extract_to(&archive, &out).unwrap();
        let body = fs::read(out.join("gamedata/configs/x.ltx")).unwrap();
        assert_eq!(body, b"[section]\nkey = value\n");
    }

    #[test]
    fn refuses_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let target = safe_join(dir.path(), Path::new("../escape"));
        assert!(target.is_err());
    }
}
