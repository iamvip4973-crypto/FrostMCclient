//! Which mods were really used in Frost Native, and what came out of it. An entry needs a test that is described in
//! docs/PROGRESS.md; a mod without one is untested.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::{Backend, ModFile, Place, resolve};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// This version was used in Frost Native, and what it is there for works.
    Verified,
    /// This version works in part or was only tried in part, or another version of it was tried.
    Experimental,
    Untested,
    Incompatible,
}

#[derive(Deserialize)]
struct Known {
    /// Mods for Minecraft's own drawing of the world.
    drawing: Vec<Name>,
    tried: Vec<Entry>,
}

#[derive(Deserialize)]
struct Name {
    id: String,
    /// Its project on Modrinth.
    modrinth: String,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    modrinth: String,
    version: String,
    minecraft: String,
    status: Status,
    note: String,
}

static KNOWN: LazyLock<Known> = LazyLock::new(|| serde_json::from_str(include_str!("evidence.json")).expect("checked by a test"));

const DRAWS: &str = "It changes how Minecraft draws the world. Frost Native draws it itself.";
const NEVER_TRIED: &str = "Nobody has tried it in Frost Native.";

pub fn is_for_drawing(id: &str) -> bool {
    KNOWN.drawing.iter().any(|name| name.id == id)
}

/// The same as [`status`] for a project on Modrinth of which no file is there yet.
pub fn status_of_project(modrinth: &str) -> (Status, String) {
    if KNOWN.drawing.iter().any(|name| name.modrinth == modrinth) {
        return (Status::Incompatible, DRAWS.to_owned());
    }
    match KNOWN.tried.iter().find(|e| e.modrinth == modrinth) {
        Some(e) => (e.status, format!("Version {} on {}: {}", e.version, e.minecraft, e.note)),
        None => (Status::Untested, NEVER_TRIED.to_owned()),
    }
}

/// The status of a mod in Frost Native, and the reason in a sentence.
pub fn status(m: &ModFile, place: &Place) -> (Status, String) {
    // Dependencies can still be installed; the version of Minecraft and the loader cannot be changed.
    let own = resolve(std::slice::from_ref(m), place);
    if let Some(stop) = own.into_iter().find(|f| f.level == crate::Level::Stop && f.missing.is_none()) {
        return (Status::Incompatible, stop.what);
    }
    if m.backend() == Backend::NotNeeded {
        return (Status::Incompatible, DRAWS.to_owned());
    }
    let known = || KNOWN.tried.iter().filter(|e| e.id == m.id);
    if let Some(entry) = known().find(|e| e.version == m.version && e.minecraft == place.minecraft) {
        return (entry.status, entry.note.clone());
    }
    match known().next() {
        Some(e) if e.status != Status::Incompatible => {
            (Status::Experimental, format!("Version {} was tried on {}, not this one.", e.version, e.minecraft))
        }
        _ => (Status::Untested, NEVER_TRIED.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Loader, Side};

    #[test]
    fn only_a_test_of_this_version_counts() {
        let place = Place { minecraft: "26.4.1".to_owned(), loader: Loader::Fabric, loader_version: None, native: true };
        let mut m = ModFile {
            file: "jade.jar".to_owned(),
            id: "jade".to_owned(),
            name: "Jade".to_owned(),
            version: "26.4.3+fabric".to_owned(),
            about: String::new(),
            loaders: vec![Loader::Fabric],
            side: Side::Both,
            client_start: true,
            mixins: Vec::new(),
            changes: Vec::new(),
            needs: Vec::new(),
            brings: Vec::new(),
            things: Vec::new(),
        };
        assert!(status(&m, &place).1.contains("block"));
        m.version = "99".to_owned();
        assert_eq!(status(&m, &place).0, Status::Experimental);
        m.id = "other".to_owned();
        assert_eq!(status(&m, &place).0, Status::Untested);
        m.loaders = vec![Loader::Forge];
        assert_eq!(status(&m, &place).0, Status::Incompatible);
    }
}
