//! Unpacking native libraries for older Minecraft versions.
//!
//! Versions from before 2022 expect their DLL files in a folder. Newer ones unpack them
//! themselves, so nothing happens here for those.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use super::hash::Hash;
use super::net;
use super::paths::{self, Root};
use crate::error::{AppError, IoContext, Result};

/// Far above any real one (a few MB), far below what would fill a drive.
const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_FILES: usize = 200;

fn too_large<T>() -> Result<T> {
    Err(AppError::Unsafe(
        "An archive with native libraries is unreasonably large.".to_owned(),
    ))
}

/// Unpacks the native libraries of one archive to `folder` in the instance and returns
/// their names there, with hashes.
pub fn extract(
    archive: &Path,
    exclude: &[String],
    instance: &Root,
    folder: &str,
) -> Result<Vec<(String, Hash)>> {
    let damaged = |error: zip::result::ZipError| {
        log::error!("{}: {error}", archive.display());
        AppError::Install("An archive with native libraries can't be read.".to_owned())
    };
    let file = File::open(archive).context("Could not open an archive with native libraries")?;
    let mut zip = zip::ZipArchive::new(file).map_err(damaged)?;
    let mut written = Vec::new();
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(damaged)?;
        let name = entry.name().map_err(damaged)?.into_owned();
        if entry.is_dir() || exclude.iter().any(|prefix| name.starts_with(prefix)) {
            continue;
        }
        // Refused even when it would be skipped: a real archive has no such names.
        paths::relative(&name)?;
        if !is_native(&name) {
            continue;
        }
        if written.len() >= MAX_FILES {
            return too_large();
        }
        let mut bytes = Vec::new();
        // The size in the archive is only a claim, so the limit is applied while reading.
        entry
            .take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .context("Could not unpack a native library")?;
        if bytes.len() as u64 > MAX_FILE {
            return too_large();
        }
        let target = format!("{folder}/{name}");
        net::write(&instance.prepare(&target)?, &bytes)?;
        written.push((target, Hash::of(&bytes)));
    }
    Ok(written)
}

/// Archives also carry text files and signatures, which the game does not need.
fn is_native(name: &str) -> bool {
    let extension = name.rsplit('.').next().unwrap_or_default();
    ["dll", "so", "dylib", "jnilib"].contains(&extension.to_ascii_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;

    fn archive(dir: &Path, entries: &[(&str, &[u8])]) -> std::path::PathBuf {
        let path = dir.join("natives.jar");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for (name, content) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn unpacks_only_native_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let root = Root::open(&dir.path().join("instance")).unwrap();
        let jar = archive(
            dir.path(),
            &[
                ("lwjgl64.dll", b"library"),
                ("META-INF/x.dll", b"excluded"),
                ("readme.txt", b"text"),
            ],
        );
        let written = extract(&jar, &["META-INF/".into()], &root, "natives").unwrap();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].0, "natives/lwjgl64.dll");
        let file = root.join(&written[0].0).unwrap();
        assert!(written[0].1.matches_file(&file).unwrap());
        let folder = std::fs::read_dir(root.path().join("natives")).unwrap();
        assert_eq!(folder.count(), 1);
    }

    #[test]
    fn refuses_archives_that_try_to_escape() {
        for name in [
            "../evil.dll",
            "a/../../evil.dll",
            "/evil.dll",
            "C:/evil.dll",
            "..\\evil.dll",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = Root::open(&dir.path().join("instance")).unwrap();
            let jar = archive(dir.path(), &[(name, b"evil")]);
            assert!(extract(&jar, &[], &root, "natives").is_err(), "{name}");
            assert!(!dir.path().join("evil.dll").exists());
            assert!(!root.path().join("evil.dll").exists());
        }
    }

    #[test]
    fn a_damaged_archive_is_an_error_not_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let root = Root::open(&dir.path().join("instance")).unwrap();
        let jar = dir.path().join("broken.jar");
        std::fs::write(&jar, b"not a zip").unwrap();
        assert!(extract(&jar, &[], &root, "natives").is_err());
    }
}
