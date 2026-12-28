//! Resource packs in Frost's folder: other pictures, models, letters and sounds, in Minecraft's own form.

use std::path::{Path, PathBuf};

use frost_assets::{About, Pack};
use serde::{Deserialize, Serialize};

use crate::settings;

const FOLDER: &str = "resourcepacks";
const CHOICES: &str = "resource-packs.json";

#[derive(Clone, Debug, PartialEq)]
pub struct ResourcePack {
    pub file: PathBuf,
    pub name: String,
    /// Or why it cannot be used.
    pub about: Result<About, String>,
    pub on: bool,
}

/// Names of those that are on. Later ones lie above earlier ones.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Choices {
    on: Vec<String>,
}

fn name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Those that are on come first, the uppermost at the top. `jar` is Minecraft's.
pub fn list(folder: &Path, jar: &Path) -> Vec<ResourcePack> {
    let on = settings::load::<Choices>(folder, CHOICES).on;
    let Ok(mut game) = Pack::open(jar, &[]) else { return Vec::new() };
    let files = std::fs::read_dir(folder.join(FOLDER)).into_iter().flatten().flatten().map(|e| e.path());
    let fits = |p: &PathBuf| p.is_dir() || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let mut packs: Vec<_> = files
        .filter(fits)
        .map(|file| {
            let name = name(&file);
            ResourcePack { about: game.put_on(&file), on: on.contains(&name), name, file }
        })
        .collect();
    let height = |p: &ResourcePack| on.iter().position(|o| *o == p.name);
    packs.sort_by_key(|p| (std::cmp::Reverse(height(p)), p.name.to_lowercase()));
    packs
}

/// The files of those that are on, the lowest first.
pub fn chosen(folder: &Path) -> Vec<PathBuf> {
    let on = settings::load::<Choices>(folder, CHOICES).on;
    // The names are the player's own file, which may have been changed by hand.
    let plain = on.iter().filter(|n| Path::new(n).file_name().is_some_and(|f| f == n.as_str()));
    plain.map(|n| folder.join(FOLDER).join(n)).filter(|p| p.exists()).collect()
}

/// Turns a pack on, above all others, or off.
pub fn switch(folder: &Path, pack: &ResourcePack) -> Result<(), String> {
    change(folder, |on| {
        on.retain(|o| *o != pack.name);
        if !pack.on {
            on.push(pack.name.clone());
        }
    })
}

/// Puts a pack that is on above the next one.
pub fn raise(folder: &Path, pack: &ResourcePack) -> Result<(), String> {
    change(folder, |on| {
        if let Some(at) = on.iter().position(|o| *o == pack.name).filter(|at| at + 1 < on.len()) {
            on.swap(at, at + 1);
        }
    })
}

/// Those that are on stay on under their new names.
pub fn rename(folder: &Path, names: &[(&String, &String)]) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    let mut choices: Choices = settings::load(folder, CHOICES);
    for on in &mut choices.on {
        if let Some((_, new)) = names.iter().find(|(old, _)| *old == on) {
            on.clone_from(new);
        }
    }
    settings::save(folder, CHOICES, &choices)
}

fn change(folder: &Path, what: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
    let mut choices: Choices = settings::load(folder, CHOICES);
    // Those whose files are gone would stand invisibly between the others.
    choices.on.retain(|n| folder.join(FOLDER).join(n).exists());
    what(&mut choices.on);
    settings::save(folder, CHOICES, &choices)
}

/// Shows the folder, so that the player can put packs into it.
pub fn open_folder(folder: &Path) -> Result<(), String> {
    let folder = folder.join(FOLDER);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    crate::system::open_folder(&folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_one_turned_on_is_the_uppermost() {
        let folder = std::env::temp_dir().join(format!("frost-resource-packs-{}", std::process::id()));
        for name in ["a", "b", "c"] {
            std::fs::create_dir_all(folder.join(FOLDER).join(name)).unwrap();
        }
        let pack = |name: &str, on| ResourcePack { file: PathBuf::new(), name: name.into(), about: Err(String::new()), on };
        let names = || chosen(&folder).iter().map(|p| name(p)).collect::<Vec<_>>().concat();
        for name in ["c", "a", "b"] {
            switch(&folder, &pack(name, false)).unwrap();
        }
        assert_eq!(names(), "cab");
        raise(&folder, &pack("c", true)).unwrap();
        raise(&folder, &pack("b", true)).unwrap();
        assert_eq!(names(), "acb");
        switch(&folder, &pack("c", true)).unwrap();
        assert_eq!(names(), "ab");
        std::fs::write(folder.join(CHOICES), r#"{"on": ["../..", "b"]}"#).unwrap();
        assert_eq!(names(), "b");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
