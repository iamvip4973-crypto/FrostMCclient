//! Modrinth's form for modpacks (`.mrpack`): a list of files to download, and files that come with it.
//! <https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack> (read 2026-12-25)

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use serde_json::Value;
use zip::ZipArchive;

use crate::names::relative;
use crate::{Problem, Remote, Result};

const INDEX: &str = "modrinth.index.json";
/// The only places that Modrinth allows in a modpack.
const HOSTS: [&str; 4] =
    ["https://cdn.modrinth.com/", "https://github.com/", "https://raw.githubusercontent.com/", "https://gitlab.com/"];
/// Everything that a pack brings with it. Stops an archive that unpacks to more than the drive holds.
const MOST_BYTES: u64 = 4 << 30;
const MOST_FILES: usize = 50_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub name: String,
    pub version: String,
    pub minecraft: String,
    /// `fabric`, `quilt`, `neoforge` or `forge`, and its version.
    pub loader: Option<(String, String)>,
    /// Where each file belongs in the instance.
    pub files: Vec<(String, Remote)>,
}

fn refused<T>(text: &str) -> Result<T> {
    Err(Problem::Refused(text.to_owned()))
}

fn open(archive: &Path) -> Result<ZipArchive<File>> {
    let file = File::open(archive).map_err(|e| Problem::Disk(format!("The modpack could not be opened: {e}")))?;
    ZipArchive::new(file).or_else(|_| refused("The modpack is damaged."))
}

/// A place in the instance. Frost's own files are not for modpacks.
fn place(path: &str) -> Result<String> {
    let first = path.split('/').next().unwrap_or_default().to_ascii_lowercase();
    if relative(path).is_none() || first.starts_with(".frost") || first == "frost-native.exe" {
        return Err(Problem::Refused(format!("The modpack wants to write to {path:?}, so it was not installed.")));
    }
    Ok(path.to_owned())
}

pub fn read_pack(archive: &Path) -> Result<Pack> {
    let mut zip = open(archive)?;
    let mut text = String::new();
    let index = zip.by_name(INDEX).ok().map(|file| file.take(16 << 20).read_to_string(&mut text));
    if !matches!(index, Some(Ok(_))) {
        return refused("This file is not a modpack of Modrinth.");
    }
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return refused("The modpack is damaged.") };
    if v["formatVersion"] != 1 || v["game"] != "minecraft" {
        return refused("This modpack has a form that Frost does not know.");
    }
    let mut pack = Pack {
        name: v["name"].as_str().unwrap_or("Modpack").chars().filter(|c| !c.is_control()).take(48).collect(),
        version: v["versionId"].as_str().unwrap_or_default().to_owned(),
        minecraft: String::new(),
        loader: None,
        files: Vec::new(),
    };
    for (id, version) in v["dependencies"].as_object().into_iter().flatten() {
        let version = version.as_str().unwrap_or_default().to_owned();
        match id.as_str() {
            "minecraft" => pack.minecraft = version,
            "fabric-loader" | "quilt-loader" | "neoforge" | "forge" => {
                pack.loader = Some((id.trim_end_matches("-loader").to_owned(), version));
            }
            _ => return Err(Problem::Refused(format!("The modpack needs {id}, which Frost does not know."))),
        }
    }
    if pack.minecraft.is_empty() {
        return refused("The modpack does not say its version of Minecraft.");
    }
    for file in v["files"].as_array().into_iter().flatten().filter(|f| f["env"]["client"] != "unsupported") {
        let path = place(file["path"].as_str().unwrap_or_default())?;
        let urls = file["downloads"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let Some(url) = urls.into_iter().find(|url| HOSTS.iter().any(|host| url.starts_with(host))) else {
            return Err(Problem::Refused(format!("The modpack takes {path} from a place that is not allowed.")));
        };
        let sha512 = file["hashes"]["sha512"].as_str().unwrap_or_default().to_ascii_lowercase();
        if sha512.len() != 128 || !sha512.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Problem::Refused(format!("The modpack has no checksum for {path}.")));
        }
        let size = file["fileSize"].as_u64().unwrap_or(0);
        pack.files.push((path, Remote { url: url.to_owned(), name: String::new(), sha512, size }));
    }
    if pack.files.len() > MOST_FILES {
        return refused("The modpack has far too many files.");
    }
    Ok(pack)
}

/// Writes the files that come with the pack into a folder. Returns their names there and their places in the instance.
pub fn unpack(pack: &Pack, archive: &Path, into: &Path) -> Result<Vec<(String, String)>> {
    let mut zip = open(archive)?;
    let mut placed: Vec<(String, String)> = Vec::new();
    let mut left = MOST_BYTES;
    if zip.len() > MOST_FILES {
        return refused("The modpack has far too many files.");
    }
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).or_else(|_| refused("The modpack is damaged."))?;
        let name = file.name().map_or_else(|_| String::new(), |n| n.replace('\\', "/"));
        let of_client = name.strip_prefix("client-overrides/");
        let Some(path) = of_client.or(name.strip_prefix("overrides/")) else { continue };
        if file.is_dir() || path.is_empty() || path.ends_with('/') {
            continue;
        }
        let to = place(path)?;
        let from = format!("o{i}");
        let failed = |e: io::Error| Problem::Disk(format!("{} could not be unpacked: {e}", pack.name));
        let mut out = File::create(into.join(&from)).map_err(failed)?;
        let written = io::copy(&mut (&mut file).take(left + 1), &mut out).map_err(failed)?;
        if written > left {
            return refused("The modpack is far too large.");
        }
        left -= written;
        // What is only for the client counts more, wherever it stands in the archive.
        match placed.iter_mut().find(|(_, old)| old.eq_ignore_ascii_case(&to)) {
            Some(old) if of_client.is_some() => *old = (from, to),
            Some(_) => {}
            None => placed.push((from, to)),
        }
    }
    Ok(placed)
}
