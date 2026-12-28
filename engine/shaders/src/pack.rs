//! The files of a shader pack, its settings, and the text of its programs as the graphics driver gets it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;

use zip::ZipArchive;

use crate::preprocess::Macros;
use crate::properties::Properties;

/// Together, unpacked. The largest packs that are known take a tenth of it.
const MOST_BYTES: u64 = 512 << 20;
const MOST_FILES: usize = 1 << 14;
/// What one program may grow to through `#include`.
const MOST_TEXT: usize = 32 << 20;

/// Something that the player can choose.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// `true` and `false` for something that is on or off.
    pub values: Vec<String>,
    pub usual: String,
    pub about: String,
}

pub struct ShaderPack {
    /// By their paths below `shaders/`.
    files: BTreeMap<String, Vec<u8>>,
    pub choices: BTreeMap<String, Choice>,
    /// What the player chose, where it is not the usual.
    pub chosen: BTreeMap<String, String>,
    /// What the game says about itself, such as `MC_VERSION`.
    pub macros: Macros,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_program(name: &str) -> bool {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end);
    ["glsl", "vsh", "fsh", "gsh", "csh", "tcs", "tes", "inc", "settings", "h"].contains(&end)
}

/// A line that sets something the player may choose.
struct Setting<'a> {
    name: &'a str,
    /// `None` for something that is only on or off.
    value: Option<&'a str>,
    on: bool,
    /// Behind `//`.
    note: &'a str,
}

fn setting(line: &str) -> Option<Setting<'_>> {
    let line = line.trim();
    let bare = line.trim_start_matches('/').trim_start();
    let on = bare.len() == line.len();
    if let Some(rest) = bare.strip_prefix('#').and_then(|r| r.trim_start().strip_prefix("define")) {
        let rest = rest.strip_prefix([' ', '\t'])?.trim_start();
        let (rest, note) = rest.split_once("//").unwrap_or((rest, ""));
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
        let (name, value) = rest.split_at(end);
        // `name(` takes values and is no setting.
        let value = Some(value.trim()).filter(|v| !v.is_empty());
        let fits = !name.is_empty() && !rest[end..].starts_with('(') && (value.is_none() || on);
        return fits.then_some(Setting { name, value, on, note: note.trim() });
    }
    let (rest, note) = bare.strip_prefix("const ").filter(|_| on)?.split_once(';')?;
    let (kind, rest) = rest.trim().split_once(' ')?;
    let (name, value) = rest.split_once('=')?;
    let note = note.trim().strip_prefix("//")?.trim();
    matches!(kind, "int" | "float" | "bool").then_some(Setting { name: name.trim(), value: Some(value.trim()), on, note })
}

/// `[1 2 3] what it does`.
fn values(note: &str) -> Option<(Vec<String>, String)> {
    let (values, about) = note.strip_prefix('[')?.split_once(']')?;
    Some((values.split_whitespace().map(str::to_owned).collect(), about.trim().to_owned()))
}

/// The way from the folder of a file to another one. `None` if it leads out of the pack.
fn join(folder: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = if path.starts_with('/') { Vec::new() } else { folder.split('/').collect() };
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    parts.retain(|p| !p.is_empty());
    Some(parts.join("/"))
}

impl ShaderPack {
    /// An archive or a folder.
    pub fn open(path: &Path, macros: Macros) -> Result<Self, String> {
        let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let files = if path.is_dir() { from_folder(path) } else { from_archive(path) }.map_err(|e| failed(&e))?;
        if files.is_empty() {
            return Err(failed(&"there is no folder \"shaders\" in it"));
        }
        Ok(Self::new(files, macros))
    }

    fn new(files: BTreeMap<String, Vec<u8>>, macros: Macros) -> Self {
        let mut pack = Self { files, choices: BTreeMap::new(), chosen: BTreeMap::new(), macros };
        pack.choices = pack.find_choices();
        pack
    }

    pub fn bytes(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path.trim_start_matches('/')).map(Vec::as_slice)
    }

    pub fn text(&self, path: &str) -> Option<std::borrow::Cow<'_, str>> {
        self.bytes(path).map(String::from_utf8_lossy)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    fn find_choices(&self) -> BTreeMap<String, Choice> {
        let mut found = BTreeMap::new();
        let mut switches = BTreeMap::new();
        let mut asked = BTreeSet::new();
        for (_, bytes) in self.files.iter().filter(|(name, _)| is_program(name)) {
            for line in String::from_utf8_lossy(bytes).lines() {
                if let Some(name) = line.trim_start().strip_prefix("#if") {
                    let name = name.strip_prefix("n").unwrap_or(name).strip_prefix("def").map(str::trim_start);
                    asked.extend(name.map(|n| n.split(|c| !is_word(c)).next().unwrap_or_default().to_owned()));
                }
                let Some(Setting { name, value, on, note }) = setting(line) else { continue };
                if let Some(value) = value {
                    let (mut values, about) = values(note).unwrap_or_default();
                    if values.is_empty() && matches!(value, "true" | "false") {
                        values = vec!["true".into(), "false".into()];
                    }
                    if values.len() > 1 {
                        found.entry(name.to_owned()).or_insert(Choice { values, usual: value.to_owned(), about });
                    }
                } else {
                    let values = vec!["true".into(), "false".into()];
                    switches.entry(name.to_owned()).or_insert(Choice { values, usual: on.to_string(), about: note.to_owned() });
                }
            }
        }
        found.extend(switches.into_iter().filter(|(name, _)| asked.contains(name)));
        found
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        let choice = self.choices.get(name)?;
        let chosen = self.chosen.get(name).filter(|v| choice.values.contains(v));
        Some(chosen.unwrap_or(&choice.usual))
    }

    /// Reads what the player chose from lines with `name=value`.
    pub fn choose(&mut self, text: &str) {
        let lines = text.lines().filter_map(|l| l.trim().split_once('='));
        self.chosen = lines.map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned())).collect();
        self.chosen.retain(|name, value| self.choices.get(name).is_some_and(|c| c.values.contains(value) && c.usual != *value));
    }

    /// The names that conditions in `.properties` files may ask for.
    pub fn known(&self) -> Macros {
        let mut known = self.macros.clone();
        for name in self.choices.keys() {
            match self.value(name) {
                Some("true") => known.insert(name.clone(), String::new()),
                Some("false") | None => None,
                Some(value) => known.insert(name.clone(), value.to_owned()),
            };
        }
        known
    }

    pub fn properties(&self, name: &str) -> Properties {
        Properties::read(&self.text(name).unwrap_or_default(), &self.known())
    }

    /// Where the programs for a dimension are, with a `/` at the end if it is not the pack's own folder.
    pub fn folder(&self, dimension: &str) -> String {
        let exists = |folder: &str| {
            let folder = format!("{folder}/");
            self.files.range(folder.clone()..).next().is_some_and(|(name, _)| name.starts_with(&folder)).then_some(folder)
        };
        if self.files.contains_key("dimension.properties") {
            let all = self.properties("dimension.properties");
            let fits = |name: &str| {
                let names = |v: &str| v.split_whitespace().any(|v| v == name || format!("minecraft:{v}") == name);
                all.below("dimension.").find(|(_, v)| names(v)).and_then(|(folder, _)| exists(folder))
            };
            return fits(dimension).or_else(|| fits("*")).unwrap_or_default();
        }
        let number = match dimension {
            "minecraft:the_nether" => "world-1",
            "minecraft:the_end" => "world1",
            _ => "world0",
        };
        exists(number).unwrap_or_default()
    }

    /// The text of a program, with everything it includes and the player's choices. `path` from `shaders/` on.
    pub fn program(&self, path: &str) -> Option<String> {
        let mut text = String::new();
        self.include(path, &mut Vec::new(), &mut text)?;
        let (version, rest) = match text.find("#version") {
            Some(at) => {
                let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
                (text[at..end].trim_end().to_owned(), format!("{}{}", &text[..at], &text[end..]))
            }
            None => ("#version 120".to_owned(), text),
        };
        let mut macros: Vec<_> = self.macros.iter().collect();
        macros.sort();
        let macros: String = macros.into_iter().map(|(name, value)| format!("#define {name} {value}\n")).collect();
        Some(format!("{version}\n{macros}{rest}"))
    }

    fn include(&self, path: &str, inside: &mut Vec<String>, out: &mut String) -> Option<()> {
        let text = self.text(path)?;
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        inside.push(path.to_owned());
        for line in text.trim_start_matches('\u{feff}').lines() {
            let included = line.trim_start().strip_prefix("#include").map(|p| p.trim().trim_matches(['"', '<', '>']));
            if let Some(included) = included {
                let included = join(folder, included.split('"').next()?).filter(|p| !inside.contains(p));
                if included.is_none_or(|p| self.include(&p, inside, out).is_none()) {
                    // The driver says what is missing, if it is missed.
                    out.push_str(&format!("// not found: {}\n", line.trim()));
                }
            } else {
                self.set(line, out);
                out.push('\n');
            }
            if out.len() > MOST_TEXT {
                break;
            }
        }
        inside.pop();
        Some(())
    }

    /// A line as the player's choices want it.
    fn set(&self, line: &str, out: &mut String) {
        let changed = setting(line).and_then(|s| Some((s, self.chosen.get(s_name(line)?)?)));
        match changed {
            Some((Setting { name, value: None, .. }, chosen)) if self.choices.contains_key(name) => {
                out.push_str(&format!("{}#define {name}", if chosen == "true" { "" } else { "//" }));
            }
            Some((Setting { name, value: Some(value), .. }, chosen)) if self.choices.contains_key(name) => {
                let (before, after) = line.split_once(name).unwrap_or_default();
                out.push_str(&format!("{before}{name}{}", after.replacen(value, chosen, 1)));
            }
            _ => out.push_str(line),
        }
    }
}

fn s_name(line: &str) -> Option<&str> {
    setting(line).map(|s| s.name)
}

fn from_archive(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let mut files = BTreeMap::new();
    let mut left = MOST_BYTES;
    for i in 0..archive.len().min(MOST_FILES) {
        let file = archive.by_index(i).map_err(|e| e.to_string())?;
        // Some archives have the pack in a folder of its own.
        let name = file.name().map_err(|e| e.to_string())?.replace('\\', "/");
        let place = name.strip_prefix("shaders/").or_else(|| name.split_once("/shaders/").map(|(_, rest)| rest));
        let Some(place) = place.filter(|p| !p.is_empty() && !p.ends_with('/')) else { continue };
        let place = place.to_owned();
        let mut bytes = Vec::new();
        file.take(left + 1).read_to_end(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
        left = left.checked_sub(bytes.len() as u64).ok_or("it is too large")?;
        files.insert(place, bytes);
    }
    Ok(files)
}

fn from_folder(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let root = path.join("shaders");
    let mut files = BTreeMap::new();
    let mut folders = vec![String::new()];
    let mut left = MOST_BYTES;
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root.join(&folder)).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            let name = format!("{folder}{name}");
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && name.split('/').count() < 32 {
                folders.push(format!("{name}/"));
            } else if kind.is_file() && files.len() < MOST_FILES {
                let size = entry.metadata().map_or(0, |m| m.len());
                left = left.checked_sub(size).ok_or("it is too large")?;
                files.insert(name, fs::read(entry.path()).map_err(|e| e.to_string())?);
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(files: &[(&str, &str)]) -> ShaderPack {
        let files = files.iter().map(|(name, text)| ((*name).to_owned(), text.as_bytes().to_vec())).collect();
        ShaderPack::new(files, Macros::from([("MC_VERSION".into(), "260401".into())]))
    }

    #[test]
    fn programs_get_what_they_include_and_what_was_chosen() {
        let settings = "#define GLOW 2 // [1 2 3] How much\n#define SHADOWS\n//#define FAST // Less of all\n#define PI 3.14\n\
            #define GUARD\n#define F(x) x\nconst int shadowMapResolution = 1024; // [512 1024 2048]\nconst bool on = true;\n";
        let mut pack = pack(&[
            ("world0/final.fsh", "\n#version 330 compatibility\n#include \"/lib/a.glsl\"\nvoid main() {}"),
            ("lib/a.glsl", "#include \"settings.glsl\"\n#include \"a.glsl\"\n#ifdef SHADOWS\n#endif\n#ifndef FAST\n#endif"),
            ("lib/settings.glsl", settings),
        ]);
        assert_eq!(pack.choices.keys().collect::<Vec<_>>(), ["FAST", "GLOW", "SHADOWS", "shadowMapResolution"]);
        assert_eq!(pack.choices["GLOW"].about, "How much");
        pack.choose("GLOW=3\nSHADOWS=false\nFAST=true\nshadowMapResolution=2048\nno=1\n");
        let text = pack.program("world0/final.fsh").unwrap();
        assert!(text.starts_with("#version 330 compatibility\n#define MC_VERSION 260401\n"), "{text}");
        for line in [
            "\n#define GLOW 3 // [1 2 3] How much\n",
            "\n//#define SHADOWS\n",
            "\n#define FAST\n",
            "= 2048;",
            "\n// not found: #include \"a.glsl\"\n",
        ] {
            assert!(text.contains(line), "{line} in {text}");
        }
        assert_eq!(pack.known().get("GLOW").map(String::as_str), Some("3"));
        assert!(!pack.known().contains_key("SHADOWS") && pack.known().contains_key("FAST"));
        pack.choose("GLOW=2\nSHADOWS=maybe");
        assert!(pack.chosen.is_empty(), "the usual and nonsense are not kept");
    }

    #[test]
    fn each_dimension_has_its_folder() {
        let old = pack(&[("world-1/final.fsh", ""), ("final.fsh", "")]);
        assert_eq!([old.folder("minecraft:the_nether"), old.folder("minecraft:overworld")], ["world-1/", ""]);
        let text = "dimension.hell = the_nether\ndimension.all = *";
        let new = pack(&[("dimension.properties", text), ("hell/a.fsh", ""), ("all/a.fsh", "")]);
        assert_eq!([new.folder("minecraft:the_nether"), new.folder("some:where")], ["hell/", "all/"]);
        assert_eq!(join("a/b", "../c.glsl"), Some("a/c.glsl".into()));
        assert_eq!(join("a", "../../c.glsl"), None);
    }
}
