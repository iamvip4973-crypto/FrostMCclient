//! Paths that come from downloaded lists and archives.
//!
//! Version files, asset indexes, runtime manifests and zip archives all name files. None of
//! those names is trusted: [`relative`] accepts only plain names below a folder, and
//! [`Root`] refuses to write through a link that leads out of it.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::error::{AppError, IoContext, Result};

/// Turns "a/b/c.jar" into a path, or refuses it.
pub fn relative(text: &str) -> Result<PathBuf> {
    let Some(path) = frost_discover::names::relative(text) else {
        log::error!("refused the file name {text:?}");
        return Err(AppError::Unsafe(
            "A download list contains an unsafe file name, so nothing was written.".to_owned(),
        ));
    };
    Ok(path)
}

/// A folder that files are written into.
pub struct Root {
    path: PathBuf,
    real: PathBuf,
    /// Folders that were already created and checked.
    ready: Mutex<HashSet<PathBuf>>,
}

impl Root {
    pub fn open(path: &Path) -> Result<Self> {
        fs::create_dir_all(path).context(format!("Could not create {}", path.display()))?;
        Ok(Self {
            path: path.to_owned(),
            real: fs::canonicalize(path).context(format!("Could not open {}", path.display()))?,
            ready: Mutex::default(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where `name` is or would be. Creates nothing.
    pub fn join(&self, name: &str) -> Result<PathBuf> {
        Ok(self.path.join(relative(name)?))
    }

    /// Like [`Root::join`], and makes sure the file's folder exists inside this root.
    pub fn prepare(&self, name: &str) -> Result<PathBuf> {
        let file = self.join(name)?;
        let folder = file.parent().unwrap_or(&self.path).to_owned();
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        if !ready.contains(&folder) {
            let context = || format!("Could not create {}", folder.display());
            // Checked from the top down, so nothing is created behind a link either.
            let below = folder.strip_prefix(&self.path).unwrap_or(Path::new(""));
            let mut current = self.path.clone();
            for part in below.components() {
                current.push(part);
                match fs::create_dir(&current) {
                    Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                        return Err(error).context(context());
                    }
                    _ => {}
                }
                let real = fs::canonicalize(&current).context(context())?;
                if !real.starts_with(&self.real) || !real.is_dir() {
                    return Err(AppError::Unsafe(format!(
                        "Frost did not write to {} because it is a file or a link that leads \
                         somewhere else.",
                        current.display()
                    )));
                }
            }
            ready.insert(folder);
        }
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_names_mojang_uses() {
        for name in [
            "com/mojang/jtracy/1.0.37/jtracy-1.0.37-natives-windows.jar",
            "net/fabricmc/sponge-mixin/0.17.5+mixin.0.8.7/sponge-mixin-0.17.5+mixin.0.8.7.jar",
            "legal/java.base/LICENSE",
            "1.14 Pre-Release 1",
            "compile/common.jar",
            "lib/com",
        ] {
            assert!(relative(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn refuses_names_that_could_leave_the_folder() {
        for name in [
            "",
            "..",
            "../evil",
            "a/../../evil",
            "a/./b",
            "a//b",
            "/etc/passwd",
            "\\\\server\\share",
            "C:/Windows/x",
            "C:evil",
            "a\\..\\..\\b",
            "file.txt:stream",
            "a/CON",
            "nul.txt",
            "com1.dll",
            "ends-with-dot.",
            "ends-with-space ",
            "line\nbreak",
            "zero\0byte",
            "what?.jar",
        ] {
            assert!(relative(name).is_err(), "{name:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn refuses_to_write_through_a_junction() {
        let base = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = Root::open(base.path()).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(base.path().join("mods"))
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(made.status.success(), "mklink failed");
        assert!(root.prepare("mods/deeper/x.jar").is_err());
        assert!(!outside.path().join("deeper").exists());
        assert!(root.prepare("other/deeper/x.jar").is_ok());
    }
}
