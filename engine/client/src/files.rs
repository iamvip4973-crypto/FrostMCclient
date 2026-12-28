//! What Minecraft's launcher downloads next to the game: sounds, languages and the letters of most scripts.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use frost_assets::Image;
use serde_json::Value;

use crate::facts::local;

/// A plain folder, or the store of Minecraft's launcher with an index.
#[derive(Clone, Debug)]
pub enum Files {
    Folder(PathBuf),
    Index { objects: PathBuf, hashes: HashMap<String, String> },
}

impl Files {
    /// `folder` is Minecraft's `assets`, `index` the number of the list in it.
    pub fn open(folder: &Path, index: &str) -> Result<Self, String> {
        if folder.join("minecraft/sounds.json").is_file() {
            return Ok(Self::Folder(folder.join("minecraft")));
        }
        let list = crate::facts::read(&folder.join("indexes").join(format!("{index}.json")))?;
        let list: Value = serde_json::from_str(&list).map_err(|e| format!("{index}.json: {e}"))?;
        let entries = list["objects"].as_object().into_iter().flatten();
        let hashes = entries.filter_map(|(name, entry)| {
            // A hash becomes part of a path, so it must be nothing else.
            let hash = entry["hash"].as_str().filter(|h| h.len() == 40 && h.bytes().all(|c| c.is_ascii_hexdigit()))?;
            Some((name.strip_prefix("minecraft/").unwrap_or(name).to_owned(), hash.to_owned()))
        });
        Ok(Self::Index { objects: folder.join("objects"), hashes: hashes.collect() })
    }

    pub fn path(&self, name: &str) -> Option<PathBuf> {
        match self {
            Self::Folder(folder) => (!name.contains("..")).then(|| folder.join(name)),
            Self::Index { objects, hashes } => hashes.get(name).map(|h| objects.join(&h[..2]).join(h)),
        }
    }

    pub fn json(&self, name: &str) -> Option<Value> {
        serde_json::from_slice(&std::fs::read(self.path(name)?).ok()?).ok()
    }

    /// Codes and names of the languages, sorted by name.
    pub fn languages(&self) -> Vec<(String, String)> {
        let about = self.json("pack.mcmeta").unwrap_or_default();
        let entries = about["language"].as_object().into_iter().flatten();
        let mut all: Vec<_> = entries
            .filter_map(|(code, l)| Some((code.clone(), format!("{} ({})", l["name"].as_str()?, l["region"].as_str()?))))
            .collect();
        all.sort_by_cached_key(|l| l.1.to_lowercase());
        all
    }
}

/// A letter of 16 rows. Its highest bit is the column on the left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    rows: [u16; 16],
    left: u8,
    /// Columns that are used.
    pub width: u8,
}

impl Drawn {
    pub fn image(&self) -> Image {
        let width = usize::from(self.width);
        let dot = |i: usize| self.rows[i / width] >> (15 - i % width - usize::from(self.left)) & 1 != 0;
        let rgba = (0..width * 16).map(|i| [255, 255, 255, if dot(i) { 255 } else { 0 }]).collect();
        Image { width, height: 16, rgba }
    }
}

/// GNU Unifont from the player's Minecraft, for all letters that no other font has.
#[derive(Debug, Default)]
pub struct Unifont {
    pub files: Option<Files>,
    /// Read when the first one is needed: about 5 MB.
    letters: OnceCell<HashMap<char, Drawn>>,
}

impl Unifont {
    pub fn new(files: Option<Files>) -> Self {
        Self { files, letters: OnceCell::new() }
    }

    pub fn get(&self, letter: char) -> Option<&Drawn> {
        self.letters.get_or_init(|| self.files.as_ref().map(read).unwrap_or_default()).get(&letter)
    }
}

fn read(files: &Files) -> HashMap<char, Drawn> {
    let mut letters = HashMap::new();
    let about = files.json("font/include/unifont.json").unwrap_or_default();
    for provider in about["providers"].as_array().into_iter().flatten() {
        // shortcut: without the forms of Chinese signs that are usual in Japan.
        if provider["filter"]["jp"] == true {
            continue;
        }
        let file = provider["hex_file"].as_str().and_then(|f| std::fs::read(files.path(local(f))?).ok());
        let Some(mut archive) = file.and_then(|f| zip::ZipArchive::new(Cursor::new(f)).ok()) else { continue };
        for i in 0..archive.len() {
            let mut text = String::new();
            let Ok(entry) = archive.by_index(i) else { continue };
            if entry.name().is_ok_and(|n| n.ends_with(".hex")) && entry.take(1 << 24).read_to_string(&mut text).is_ok() {
                text.lines().filter_map(|l| line(l, &provider["size_overrides"])).for_each(|(letter, drawn)| {
                    letters.entry(letter).or_insert(drawn);
                });
            }
        }
    }
    letters
}

/// A line such as `0041:0000000018242442427E424242420000`: 32 digits for a narrow letter, 64 for a wide one.
fn line(line: &str, sizes: &Value) -> Option<(char, Drawn)> {
    let (code, dots) = line.split_once(':')?;
    let letter = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
    let digits = dots.len() / 16;
    if !dots.is_ascii() || !matches!(dots.len(), 32 | 64) {
        return None;
    }
    let mut rows = [0; 16];
    for (i, row) in rows.iter_mut().enumerate() {
        *row = u16::from_str_radix(&dots[i * digits..(i + 1) * digits], 16).ok()? << (16 - 4 * digits);
    }
    let edge = |entry: &Value, key: &str| entry[key].as_str().and_then(|s| s.chars().next());
    let size = sizes.as_array().into_iter().flatten().find(|s| {
        let (from, to) = (edge(s, "from"), edge(s, "to"));
        from.is_some_and(|f| f <= letter) && to.is_some_and(|t| letter <= t)
    });
    let side = |size: &Value, key: &str| size[key].as_u64().map(|v| v.min(15) as u32);
    let used = rows.iter().fold(0, |all, row| all | row);
    let (left, right) = match size.and_then(|s| side(s, "left").zip(side(s, "right"))) {
        Some(sides) => sides,
        None if used == 0 => (0, 7),
        None => (used.leading_zeros(), 15 - used.trailing_zeros()),
    };
    Some((letter, Drawn { rows, left: left as u8, width: (right + 1).checked_sub(left)? as u8 }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_index_leads_to_files_only_by_real_hashes() {
        let folder = std::env::temp_dir().join(format!("frost-files-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("indexes")).unwrap();
        let good = "ab".repeat(20);
        let list = json!({"objects": {
            "minecraft/sounds/a.ogg": {"hash": good}, "minecraft/sounds/b.ogg": {"hash": "../../secret"}
        }});
        std::fs::write(folder.join("indexes/7.json"), list.to_string()).unwrap();
        let files = Files::open(&folder, "7").unwrap();
        assert_eq!(files.path("sounds/a.ogg"), Some(folder.join("objects/ab").join(&good)));
        assert_eq!(files.path("sounds/b.ogg"), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn letters_are_as_wide_as_what_is_drawn() {
        let narrow = format!("0041:{}", "18".repeat(16));
        let (letter, drawn) = line(&narrow, &Value::Null).unwrap();
        assert_eq!((letter, drawn.left, drawn.width), ('A', 3, 2));
        assert!(drawn.image().rgba.iter().all(|p| p[3] == 255));
        let sizes = json!([{"from": "\u{3001}", "to": "\u{30ff}", "left": 0, "right": 15}]);
        let (_, drawn) = line(&format!("3042:{}", "0180".repeat(16)), &sizes).unwrap();
        assert_eq!((drawn.left, drawn.width), (0, 16));
        assert_eq!(drawn.image().rgba.iter().filter(|p| p[3] > 0).count(), 32);
        for broken in ["", "41", "0041:12", "D800:", "0041:zz", &"é".repeat(40), &format!("0041:{}", "é".repeat(16))] {
            assert_eq!(line(broken, &Value::Null), None, "{broken}");
        }
    }
}
