//! The files inside Minecraft's jar, the jars of mods and resource packs.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};

use serde_json::Value;
use zip::ZipArchive;

trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}
type Archive = ZipArchive<Box<dyn Source>>;

enum Files {
    Archive(Box<Archive>),
    Folder(PathBuf),
}

struct Layer {
    files: Files,
    /// Folders that take the place of the pack's own one, which is empty. The last one counts most.
    roots: Vec<String>,
    /// Creatures that a resource pack gives models of its own, in the form of OptiFine. Frost does not draw those, and the
    /// pack's pictures of them do not fit Minecraft's models: often the eyes are missing in them.
    models: HashSet<String>,
}

#[derive(Default)]
pub struct Pack {
    /// Minecraft's jar, then the mods and then the resource packs. Later ones may replace files of earlier ones.
    layers: Vec<Layer>,
    /// How many of them are resource packs.
    packs: usize,
}

/// No file of Minecraft's comes near this. It stops a broken archive from filling the memory.
const MAX_FILE: u64 = 64 << 20;

/// Most files of a folder that are looked at.
const MAX_FILES: usize = 1 << 17;

/// Names that are no text are left out: no file that Frost looks for has one.
fn names(jar: &Archive) -> impl Iterator<Item = String> {
    jar.file_names().flatten().map(|n| n.into_owned())
}

fn walk(folder: &Path, before: &str, depth: u32, out: &mut Vec<String>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue };
        let name = format!("{before}{name}");
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && depth < 32 => walk(&entry.path(), &format!("{name}/"), depth + 1, out),
            Ok(kind) if kind.is_file() && out.len() < MAX_FILES => out.push(name),
            _ => {}
        }
    }
}

impl Layer {
    /// Whether a picture belongs to a creature with a model of the pack's own, by its name or that of its folder.
    fn is_for_own_model(&self, path: &str) -> bool {
        let Some((_, picture)) = path.split_once("/textures/entity/").filter(|_| !self.models.is_empty()) else { return false };
        let picture = picture.trim_end_matches(".png").replace("_body/", "_armor/").replace('_', "");
        picture.split('/').any(|part| self.models.contains(part))
    }

    fn names(&self) -> Vec<String> {
        match &self.files {
            Files::Archive(jar) => names(jar).collect(),
            Files::Folder(folder) => {
                let mut out = Vec::new();
                walk(folder, "", 0, &mut out);
                out
            }
        }
    }

    /// `path` from the pack's own folder on.
    fn raw(&mut self, path: &str) -> Option<Vec<u8>> {
        match &mut self.files {
            Files::Archive(jar) => read(jar, path),
            Files::Folder(folder) => {
                // Names of pictures come from the packs, and must not lead out of the folder.
                let good = path.split('/').all(|p| !p.is_empty() && !p.starts_with('.') && !p.contains(['\\', ':']));
                let file = File::open(good.then(|| folder.join(path))?).ok()?;
                let mut bytes = Vec::new();
                file.take(MAX_FILE).read_to_end(&mut bytes).ok()?;
                Some(bytes)
            }
        }
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        (0..self.roots.len()).rev().find_map(|i| {
            let path = format!("{}{path}", self.roots[i]);
            self.raw(&path)
        })
    }
}

/// What a resource pack says about itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    /// Text in the form of Minecraft's messages.
    pub description: Value,
    /// Whether it was made for this version.
    pub fits: bool,
}

/// First and last format of something in `pack.mcmeta`. There are two forms: the old one has a number, a pair or two names.
fn formats(json: &Value) -> Option<[i64; 2]> {
    let major = |v: &Value| v.as_i64().or_else(|| v.as_array()?.first()?.as_i64());
    let new = major(&json["min_format"]).zip(major(&json["max_format"]));
    let old = [&json["supported_formats"], &json["formats"], &json["pack_format"]].into_iter().find(|v| !v.is_null());
    let old = old.and_then(|v| {
        let pair = v.as_array().and_then(|a| Some((a.first()?.as_i64()?, a.get(1)?.as_i64()?)));
        let named = v["min_inclusive"].as_i64().zip(v["max_inclusive"].as_i64());
        pair.or(named).or(v.as_i64().map(|n| (n, n)))
    });
    new.or(old).map(|(a, b)| [a, b])
}

fn read(jar: &mut Archive, path: &str) -> Option<Vec<u8>> {
    let file = jar.by_name(path).ok()?;
    let mut bytes = Vec::with_capacity(file.size().min(MAX_FILE) as usize);
    file.take(MAX_FILE).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// `models/block/stone.json` is Minecraft's, `models/some_mod:block/stone.json` belongs to a mod.
fn place(path: &str) -> String {
    let Some((before, rest)) = path.split_once(':') else {
        return format!("assets/minecraft/{path}");
    };
    let (folder, space) = before.rsplit_once('/').unwrap_or(("", before));
    format!("assets/{space}/{folder}{}{rest}", if folder.is_empty() { "" } else { "/" })
}

impl Pack {
    pub fn open(jar: &Path, mods: &[PathBuf]) -> Result<Self, String> {
        let mut pack = Self { layers: Vec::new(), packs: 0 };
        for path in std::iter::once(jar).chain(mods.iter().map(PathBuf::as_path)) {
            let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
            pack.add(Box::new(BufReader::new(file)), 0).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(pack)
    }

    /// Adds an archive and the mods inside it.
    fn add(&mut self, source: Box<dyn Source>, depth: u32) -> Result<(), String> {
        let mut jar = ZipArchive::new(source).map_err(|e| e.to_string())?;
        // Fabric's place and that of NeoForge and Forge.
        let is_place = |n: &str| n.starts_with("META-INF/jars/") || n.starts_with("META-INF/jarjar/");
        let inner = |n: &String| depth < 4 && is_place(n) && n.ends_with(".jar");
        for name in names(&jar).filter(inner).collect::<Vec<_>>() {
            if let Some(bytes) = read(&mut jar, &name) {
                self.add(Box::new(Cursor::new(bytes)), depth + 1).map_err(|e| format!("{name}: {e}"))?;
            }
        }
        if depth == 0 || names(&jar).any(|n| n.starts_with("assets/")) {
            self.layers.push(Layer { files: Files::Archive(Box::new(jar)), roots: vec![String::new()], models: HashSet::new() });
        }
        Ok(())
    }

    /// The number of the form that resource packs have in this version of Minecraft.
    fn format(&mut self) -> i64 {
        let version = self.layers.first_mut().and_then(|l| l.raw("version.json"));
        let version: Value = version.and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        version["pack_version"]["resource_major"].as_i64().unwrap_or(0)
    }

    /// Puts a resource pack above everything else: an archive or a folder.
    pub fn put_on(&mut self, path: &Path) -> Result<About, String> {
        let failed = |e: String| format!("{}: {e}", path.display());
        let files = if path.is_dir() {
            Files::Folder(path.to_owned())
        } else {
            let file: Box<dyn Source> = Box::new(BufReader::new(File::open(path).map_err(|e| failed(e.to_string()))?));
            Files::Archive(Box::new(ZipArchive::new(file).map_err(|e| failed(e.to_string()))?))
        };
        let mut layer = Layer { files, roots: vec![String::new()], models: HashSet::new() };
        let about = layer.raw("pack.mcmeta").ok_or_else(|| failed("there is no pack.mcmeta in it".into()))?;
        let about = about.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&about);
        let about: Value = read_json(about).map_err(|e| failed(format!("pack.mcmeta: {e}")))?;
        let own = self.format();
        let fits = |json: &Value| formats(json).is_some_and(|[first, last]| (first..=last).contains(&own));
        for overlay in about["overlays"]["entries"].as_array().into_iter().flatten().filter(|o| fits(o)) {
            layer.roots.extend(overlay["directory"].as_str().map(|d| format!("{d}/")));
        }
        let model = |n: String| Some(n.split_once("/optifine/cem/")?.1.strip_suffix(".jem")?.replace('_', ""));
        layer.models = layer.names().into_iter().filter_map(model).collect();
        self.layers.push(layer);
        self.packs += 1;
        Ok(About { description: about["pack"]["description"].clone(), fits: fits(&about["pack"]) })
    }

    /// Width of a picture as Minecraft has it, if a resource pack may have replaced it.
    pub fn usual_width(&mut self, path: &str) -> Option<usize> {
        let below = self.layers.len() - self.packs;
        let path = (self.packs > 0).then(|| place(path))?;
        let png = self.layers[..below].iter_mut().rev().find_map(|l| l.read(&path))?;
        width(&png)
    }

    /// Width of the largest picture of a block in the resource packs. 0 without any.
    pub fn finest_block(&mut self) -> usize {
        let below = self.layers.len() - self.packs;
        let mut widest = 0;
        for layer in &mut self.layers[below..] {
            let blocks = layer.names().into_iter().filter(|n| n.contains("/textures/block/") && n.ends_with(".png"));
            widest = blocks.filter_map(|n| width(&layer.raw(&n)?)).fold(widest, usize::max);
        }
        widest
    }

    /// `path` is below the folder of its namespace in `assets/`. The namespace stands before the name, if it is not Minecraft's.
    pub fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let path = place(path);
        self.layers.iter_mut().rev().filter(|l| !l.is_for_own_model(&path)).find_map(|l| l.read(&path))
    }

    pub fn json(&mut self, path: &str) -> Option<Value> {
        read_json(&self.read(path)?).ok()
    }

    /// The files with this path of all mods, and Minecraft's first.
    pub fn every_json(&mut self, path: &str) -> Vec<Value> {
        self.every_json_of(path).into_iter().map(|f| f.1).collect()
    }

    /// The same with the namespace of each.
    pub fn every_json_of(&mut self, path: &str) -> Vec<(String, Value)> {
        let mut found = Vec::new();
        for layer in &mut self.layers {
            let names = layer.names();
            for root in layer.roots.clone() {
                for name in &names {
                    let space = name.strip_prefix(&root).and_then(|n| n.strip_prefix("assets/"));
                    let space = space.and_then(|n| n.strip_suffix(path)).and_then(|n| n.strip_suffix('/'));
                    let Some(space) = space.filter(|s| !s.contains('/')) else { continue };
                    let json = layer.raw(name).and_then(|b| read_json(&b).ok());
                    found.extend(json.map(|j| (space.to_owned(), j)));
                }
            }
        }
        found
    }

    /// All fonts by their names. Providers of later packs come first.
    pub fn fonts(&mut self) -> BTreeMap<String, Vec<Value>> {
        let mut fonts: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for layer in &mut self.layers {
            let names = layer.names();
            for root in layer.roots.clone() {
                for file in &names {
                    let id = file.strip_prefix(&root).and_then(|n| n.strip_prefix("assets/"));
                    let id = id.and_then(|n| n.strip_suffix(".json")).and_then(|n| n.split_once("/font/"));
                    let Some((space, name)) = id.filter(|(space, _)| !space.contains('/')) else { continue };
                    let json: Option<Value> = layer.raw(file).and_then(|b| read_json(&b).ok());
                    let own = json.and_then(|j| Some(j["providers"].as_array()?.clone())).unwrap_or_default();
                    let id = format!("{space}:{name}");
                    fonts.entry(local(&id).to_owned()).or_default().splice(0..0, own);
                }
            }
        }
        fonts
    }

    /// Whether there are looks of blocks, items or anything else in it that Minecraft keeps a numbered list of.
    // shortcut: a mod may add to such a list without a look. Joining its world then says what is missing.
    pub fn has_things(&self) -> bool {
        let thing = |n: String| {
            let mut parts = n.split('/');
            let in_assets = parts.next() == Some("assets") && parts.next().is_some();
            in_assets
                && match parts.next() {
                    Some("blockstates" | "items" | "particles" | "sounds.json") => true,
                    Some("textures") => parts.next() == Some("mob_effect"),
                    _ => false,
                }
        };
        self.layers.iter().any(|l| l.names().into_iter().any(thing))
    }
}

/// Some editors put a mark in front of the text, which Minecraft skips too.
fn read_json(bytes: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
}

/// From the head of a PNG file.
fn width(png: &[u8]) -> Option<usize> {
    Some(u32::from_be_bytes(png.get(16..20)?.try_into().ok()?) as usize)
}

/// `minecraft:block/stone` and `block/stone` are the same.
pub(crate) fn local(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn jar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn mods_bring_their_own_files() {
        let folder = std::env::temp_dir().join(format!("frost-pack-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (game, some_mod) = (folder.join("game.jar"), folder.join("mod.jar"));
        let files: [(&str, &[u8]); 2] =
            [("assets/minecraft/items/a.json", b"1"), ("assets/minecraft/lang/en_us.json", b"\"game\"")];
        std::fs::write(&game, jar(&files)).unwrap();
        let inner = jar(&[("assets/x/models/block/b.json", b"2"), ("assets/x/lang/en_us.json", b"\"mod\"")]);
        std::fs::write(
            &some_mod,
            jar(&[("META-INF/jars/inner.jar", &inner), ("assets/minecraft/items/a.json", b"\xEF\xBB\xBF3")]),
        )
        .unwrap();

        let mut pack = Pack::open(&game, &[]).unwrap();
        assert_eq!((pack.json("items/a.json"), pack.json("models/x:block/b.json")), (Some(1.into()), None));
        let mut pack = Pack::open(&game, std::slice::from_ref(&some_mod)).unwrap();
        assert_eq!((pack.json("items/a.json"), pack.json("models/x:block/b.json")), (Some(3.into()), Some(2.into())));
        assert_eq!(pack.every_json("lang/en_us.json"), ["game", "mod"]);
        assert!(pack.has_things());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn pictures_for_models_of_a_pack_are_left_out() {
        let folder = std::env::temp_dir().join(format!("frost-pack-models-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (game, packed) = (folder.join("game.jar"), folder.join("packed.zip"));
        let names = ["bear/polarbear", "cow/cow_cold", "equipment/horse_body/iron", "chest/normal"];
        let names = names.map(|n| format!("assets/minecraft/textures/entity/{n}.png"));
        let mut files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"game"[..])).collect();
        std::fs::write(&game, jar(&files)).unwrap();
        files.iter_mut().for_each(|f| f.1 = b"pack");
        files.push(("pack.mcmeta", br#"{"pack": {"pack_format": 80}}"#));
        for model in ["polar_bear", "cow", "horse_armor"].map(|n| format!("assets/minecraft/optifine/cem/{n}.jem")) {
            files.push((model.leak(), b"{}"));
        }
        std::fs::write(&packed, jar(&files)).unwrap();
        let mut pack = Pack::open(&game, &[]).unwrap();
        pack.put_on(&packed).unwrap();
        let read = ["bear/polarbear", "cow/cow_cold", "equipment/horse_body/iron", "chest/normal"]
            .map(|n| pack.read(&format!("textures/entity/{n}.png")).unwrap());
        assert_eq!(read, [&b"game"[..], b"game", b"game", b"pack"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn resource_packs_lie_above_each_other() {
        let folder = std::env::temp_dir().join(format!("frost-packs-{}", std::process::id()));
        let loose = folder.join("loose");
        std::fs::create_dir_all(loose.join("assets/minecraft/items")).unwrap();
        let (game, packed) = (folder.join("game.jar"), folder.join("packed.zip"));
        let font = |c: &str| format!(r#"{{"providers": ["{c}"]}}"#);
        std::fs::write(
            &game,
            jar(&[
                ("version.json", br#"{"pack_version": {"resource_major": 104}}"#),
                ("assets/minecraft/items/a.json", b"1"),
                ("assets/minecraft/items/b.json", b"1"),
                ("assets/minecraft/font/default.json", font("game").as_bytes()),
            ]),
        )
        .unwrap();
        let about = br#"{"pack": {"pack_format": 80, "supported_formats": [80, 104], "description": "Blue"},
            "overlays": {"entries": [{"directory": "new", "min_format": 100, "max_format": [110, 0]}, {"directory": "old", "formats": 80}]}}"#;
        std::fs::write(
            &packed,
            jar(&[
                ("pack.mcmeta", about),
                ("assets/minecraft/items/a.json", b"2"),
                ("new/assets/minecraft/items/a.json", b"3"),
                ("old/assets/minecraft/items/a.json", b"4"),
                ("assets/minecraft/font/default.json", font("pack").as_bytes()),
                ("new/assets/my/font/icons.json", font("icons").as_bytes()),
            ]),
        )
        .unwrap();
        std::fs::write(loose.join("pack.mcmeta"), r#"{"pack": {"pack_format": 80}}"#).unwrap();
        std::fs::write(loose.join("assets/minecraft/items/b.json"), "5").unwrap();
        std::fs::write(folder.join("secret.json"), "6").unwrap();

        let mut pack = Pack::open(&game, &[]).unwrap();
        assert_eq!(pack.put_on(&packed).unwrap(), About { description: "Blue".into(), fits: true });
        assert!(!pack.put_on(&loose).unwrap().fits);
        assert_eq!((pack.json("items/a.json"), pack.json("items/b.json")), (Some(3.into()), Some(5.into())));
        assert_eq!(pack.json("items/../../../../secret.json"), None);
        let fonts = pack.fonts();
        assert_eq!((fonts["default"].len(), &fonts["default"][0], &fonts["my:icons"][0]), (2, &"pack".into(), &"icons".into()));
        assert!(pack.put_on(&game).is_err(), "it has no pack.mcmeta");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
