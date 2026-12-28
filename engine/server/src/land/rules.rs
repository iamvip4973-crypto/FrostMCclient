//! The data files of the player's own Minecraft.

use std::cell::RefCell;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use zip::ZipArchive;

pub struct Rules(RefCell<ZipArchive<File>>, PathBuf);

impl Rules {
    /// `jar` is Minecraft's client.
    pub fn open(jar: &Path) -> Result<Self, String> {
        let failed = |e: String| format!("{}: {e}", jar.display());
        let file = File::open(jar).map_err(|e| failed(e.to_string()))?;
        Ok(Self(RefCell::new(ZipArchive::new(file).map_err(|e| failed(e.to_string()))?), jar.to_owned()))
    }

    /// The same once more, for another thread.
    pub fn again(&self) -> Result<Self, String> {
        Self::open(&self.1)
    }

    /// The names of all files of a kind, without `minecraft:`.
    pub fn list(&self, kind: &str) -> Vec<String> {
        let start = format!("data/minecraft/{kind}/");
        let archive = self.0.borrow();
        let names = archive.file_names().filter_map(|n| Some(n.ok()?.strip_prefix(&start)?.strip_suffix(".json")?.to_owned()));
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }

    /// For example `worldgen/noise` and `minecraft:surface`.
    pub fn read(&self, kind: &str, name: &str) -> Result<Value, String> {
        let bytes = self.bytes(kind, &format!("{}.json", name.strip_prefix("minecraft:").unwrap_or(name)))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("{kind}/{name}: {e}"))
    }

    /// The contents of a file, by its kind and its name.
    pub fn bytes(&self, kind: &str, name: &str) -> Result<Vec<u8>, String> {
        let path = format!("data/minecraft/{kind}/{name}");
        let mut bytes = Vec::new();
        let mut archive = self.0.borrow_mut();
        let mut file = archive.by_name(&path).map_err(|e| format!("{path}: {e}"))?;
        file.read_to_end(&mut bytes).map_err(|e| format!("{path}: {e}"))?;
        Ok(bytes)
    }
}
