//! Every filesystem change the launcher makes to instance folders.
//!
//! An instance folder is `<data folder>/instances/<slug>-<short id>` and contains a
//! marker file with the instance id. Nothing is opened, copied or removed unless
//! [`verify`] accepts the folder, so a wrong or edited path in the database can never
//! point the launcher at somebody's documents.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::{AppError, IoContext, Result};

const INSTANCES: &str = "instances";
const MARKER: &str = ".frost-instance";
const LOGS: &str = "logs";

/// The folders Minecraft itself uses, created up front so each instance is isolated.
const SUBFOLDERS: [&str; 6] = [
    "mods",
    "config",
    "saves",
    "resourcepacks",
    "shaderpacks",
    LOGS,
];

/// Creates the folder for a new instance and returns its path.
pub fn create(data_dir: &Path, id: &str, name: &str) -> Result<PathBuf> {
    let parent = data_dir.join(INSTANCES);
    fs::create_dir_all(&parent).context("Could not create the instances folder")?;
    let directory = parent.join(format!("{}-{}", slug(name), &id[..8]));
    // create_dir, not create_dir_all: an existing folder must never be adopted.
    fs::create_dir(&directory).context("Could not create the instance folder")?;
    let filled = fill(&directory, id);
    if filled.is_err() {
        discard(&directory);
    }
    filled.map(|()| directory)
}

fn fill(directory: &Path, id: &str) -> Result<()> {
    for subfolder in SUBFOLDERS {
        fs::create_dir(directory.join(subfolder))
            .context(format!("Could not create the {subfolder} folder"))?;
    }
    fs::write(directory.join(MARKER), id).context("Could not mark the instance folder")
}

/// Removes a folder this process created a moment ago, after a later step failed.
pub fn discard(directory: &Path) {
    if let Err(error) = fs::remove_dir_all(directory) {
        log::warn!("could not clean up {}: {error}", directory.display());
    }
}

/// Lowercase ASCII letters, digits and single dashes. Other characters are dropped, so a
/// name can contain anything without reaching the filesystem.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            out.push(character.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() == 32 {
            break;
        }
    }
    let trimmed = out.trim_end_matches('-');
    if trimmed.is_empty() {
        "instance".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Accepts only a real folder that Frost created for this exact instance.
pub fn verify(directory: &Path, id: &str) -> Result<()> {
    let reject = |reason: &str| {
        log::warn!("refused instance folder {}: {reason}", directory.display());
        Err(AppError::Unsafe(format!(
            "Frost did not touch {} because {reason}.",
            directory.display()
        )))
    };
    if !directory.is_absolute()
        || directory
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return reject("the path is not a plain absolute path");
    }
    let in_instances = directory
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name == INSTANCES);
    if !in_instances {
        return reject("it is not inside an instances folder");
    }
    // symlink_metadata also reports Windows junctions as symlinks.
    match fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return reject("it is a link or a file, not a folder"),
        Err(_) => return reject("the folder is missing"),
    }
    let marker = directory.join(MARKER);
    let is_file = fs::symlink_metadata(&marker).is_ok_and(|metadata| metadata.is_file());
    if !is_file || fs::read_to_string(&marker).is_ok_and(|text| text.trim() != id) {
        return reject("it has no Frost marker for this instance");
    }
    Ok(())
}

/// Removes an instance folder with `remove`, after checking it. Returns false when the
/// folder was already gone.
pub fn delete(
    directory: &Path,
    id: &str,
    remove: impl FnOnce(&Path) -> Result<()>,
) -> Result<bool> {
    if matches!(fs::symlink_metadata(directory), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(false);
    }
    verify(directory, id)?;
    remove(directory)?;
    Ok(true)
}

/// Copies the contents of one instance into another, freshly created one. Logs stay
/// behind, and links are skipped because they could lead outside the instance.
pub fn copy_contents(from: &Path, from_id: &str, to: &Path, to_id: &str) -> Result<()> {
    verify(from, from_id)?;
    verify(to, to_id)?;
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let source = from.join(&relative);
        for entry in
            fs::read_dir(&source).context(format!("Could not read {}", source.display()))?
        {
            let entry = entry.context(format!("Could not read {}", source.display()))?;
            let path = relative.join(entry.file_name());
            if path == Path::new(MARKER) || path == Path::new(LOGS) {
                continue;
            }
            let kind = entry
                .file_type()
                .context(format!("Could not read {}", entry.path().display()))?;
            let target = to.join(&path);
            if kind.is_dir() {
                fs::create_dir_all(&target)
                    .context(format!("Could not create {}", target.display()))?;
                pending.push(path);
            } else if kind.is_file() {
                fs::copy(entry.path(), &target)
                    .context(format!("Could not copy {}", path.display()))?;
            } else {
                log::warn!("skipped link {} while duplicating", entry.path().display());
            }
        }
    }
    Ok(())
}

/// Checks a folder the user wants to keep launcher data in, creating it if needed.
pub fn check_data_dir(path: &Path) -> Result<()> {
    let reject = |message: &str| Err(AppError::invalid("data_dir", message));
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return reject("Choose a full folder path, such as D:\\Games\\Frost.");
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let local_drive = matches!(
            path.components().next(),
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
        );
        if !local_drive {
            return reject("Choose a folder on a drive of this PC, not a network path.");
        }
    }
    if path.parent().is_none() {
        return reject("Choose a folder, not a whole drive.");
    }
    let protected = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
    ];
    for variable in protected {
        if let Some(root) = std::env::var_os(variable)
            && starts_with_ignoring_case(path, Path::new(&root))
        {
            return reject(
                "Windows protects that folder. Choose one outside Windows and Program Files.",
            );
        }
    }
    if path.ancestors().any(|folder| folder.join(MARKER).exists()) {
        return reject("That folder belongs to an instance. Choose one outside it.");
    }
    let writable = fs::create_dir_all(path).and_then(|()| {
        let probe = path.join(format!(".frost-write-test-{}", std::process::id()));
        fs::write(&probe, b"").and_then(|()| fs::remove_file(&probe))
    });
    match writable {
        Ok(()) => Ok(()),
        Err(error) => Err(AppError::invalid(
            "data_dir",
            format!("Frost can't write to that folder: {error}"),
        )),
    }
}

fn starts_with_ignoring_case(path: &Path, root: &Path) -> bool {
    let lower = |value: &Path| PathBuf::from(value.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-4333-8444-555555555555";
    const OTHER: &str = "99999999-2222-4333-8444-555555555555";

    fn erase(path: &Path) -> Result<()> {
        fs::remove_dir_all(path).context("test")
    }

    fn never(_: &Path) -> Result<()> {
        panic!("the folder must not be removed");
    }

    #[test]
    fn creates_isolated_folders() {
        let data = tempfile::tempdir().unwrap();
        let directory = create(data.path(), ID, "My World: PvP!").unwrap();
        assert_eq!(directory.file_name().unwrap(), "my-world-pvp-11111111");
        for subfolder in SUBFOLDERS {
            assert!(directory.join(subfolder).is_dir());
        }
        verify(&directory, ID).unwrap();
    }

    #[test]
    fn hostile_names_cannot_leave_the_instances_folder() {
        let data = tempfile::tempdir().unwrap();
        for (index, name) in [
            "..\\..\\evil",
            "../../evil",
            "C:\\Windows",
            "CON",
            "❄❄",
            "a/b\0c",
        ]
        .iter()
        .enumerate()
        {
            let id = format!("{index}{}", &ID[1..]);
            let directory = create(data.path(), &id, name).unwrap();
            assert_eq!(directory.parent().unwrap(), data.path().join("instances"));
            assert!(directory.is_dir());
        }
    }

    #[test]
    fn never_adopts_an_existing_folder() {
        let data = tempfile::tempdir().unwrap();
        let directory = create(data.path(), ID, "One").unwrap();
        fs::write(directory.join("saves").join("world"), "keep").unwrap();
        assert!(create(data.path(), ID, "One").is_err());
        assert!(directory.join("saves").join("world").exists());
    }

    #[test]
    fn delete_refuses_everything_that_is_not_this_instance() {
        let data = tempfile::tempdir().unwrap();
        let directory = create(data.path(), ID, "One").unwrap();
        let instances = data.path().join("instances");

        assert!(delete(&directory, OTHER, never).is_err(), "other id");
        assert!(delete(data.path(), ID, never).is_err(), "data folder");
        assert!(delete(&instances, ID, never).is_err(), "instances folder");
        assert!(
            delete(&directory.join("saves"), ID, never).is_err(),
            "subfolder"
        );
        let dotted = instances
            .join("..")
            .join("instances")
            .join(directory.file_name().unwrap());
        assert!(delete(&dotted, ID, never).is_err(), "path with ..");

        let unmarked = instances.join("documents");
        fs::create_dir(&unmarked).unwrap();
        assert!(delete(&unmarked, ID, never).is_err(), "no marker");
        assert!(directory.is_dir() && unmarked.is_dir());
    }

    #[test]
    fn delete_removes_only_the_instance() {
        let data = tempfile::tempdir().unwrap();
        let one = create(data.path(), ID, "One").unwrap();
        let two = create(data.path(), OTHER, "Two").unwrap();
        assert!(delete(&one, ID, erase).unwrap());
        assert!(!one.exists() && two.is_dir());
        assert!(!delete(&one, ID, never).unwrap(), "already gone");
    }

    #[cfg(windows)]
    #[test]
    fn delete_refuses_a_junction() {
        let data = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join(MARKER), ID).unwrap();
        fs::create_dir(data.path().join(INSTANCES)).unwrap();
        let link = data.path().join(INSTANCES).join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(made.status.success(), "mklink failed");
        assert!(delete(&link, ID, never).is_err());
        assert!(outside.path().join(MARKER).exists());
    }

    #[test]
    fn duplicate_copies_content_but_not_logs_or_the_marker() {
        let data = tempfile::tempdir().unwrap();
        let from = create(data.path(), ID, "One").unwrap();
        let to = create(data.path(), OTHER, "Two").unwrap();
        fs::create_dir_all(from.join("saves/world/region")).unwrap();
        fs::write(from.join("saves/world/region/r.mca"), "chunk").unwrap();
        fs::write(from.join("options.txt"), "fov:90").unwrap();
        fs::write(from.join("logs/latest.log"), "log").unwrap();
        copy_contents(&from, ID, &to, OTHER).unwrap();
        assert_eq!(
            fs::read_to_string(to.join("saves/world/region/r.mca")).unwrap(),
            "chunk"
        );
        assert!(to.join("options.txt").exists());
        assert!(!to.join("logs/latest.log").exists());
        verify(&to, OTHER).unwrap();
    }

    #[test]
    fn data_folder_checks() {
        let base = tempfile::tempdir().unwrap();
        assert!(check_data_dir(&base.path().join("new").join("folder")).is_ok());
        assert!(check_data_dir(Path::new("relative")).is_err());
        assert!(check_data_dir(&base.path().join("..").join("x")).is_err());
        let instance = create(base.path(), ID, "One").unwrap();
        assert!(check_data_dir(&instance.join("saves")).is_err());
        let file = base.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(check_data_dir(&file).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn data_folder_rejects_system_and_network_locations() {
        for path in [
            "C:\\",
            "C:\\Windows\\Frost",
            "c:\\program files\\Frost",
            "\\\\server\\share\\x",
        ] {
            assert!(check_data_dir(Path::new(path)).is_err(), "{path}");
        }
    }
}
