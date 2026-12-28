//! Reads `fabric.mod.json`, `quilt.mod.json`, `mods.toml` and `neoforge.mods.toml`.

use std::io::{Cursor, Read, Seek};
use std::path::Path;

use serde_json::Value;
use zip::ZipArchive;

use crate::{Bond, Loader, ModFile, Need, Side, mixins};

const DESCRIPTIONS: [(Loader, &str); 4] = [
    (Loader::Fabric, "fabric.mod.json"),
    (Loader::Quilt, "quilt.mod.json"),
    (Loader::NeoForge, "META-INF/neoforge.mods.toml"),
    (Loader::Forge, "META-INF/mods.toml"),
];
/// A description, or a jar inside of a jar, that is larger is not read.
const TEXT_LIMIT: u64 = 1 << 20;
const JAR_LIMIT: u64 = 64 << 20;
const DEPTH: usize = 3;

/// Reads a jar from the disk. `prefer` decides for jars that are made for several loaders.
pub fn read_file(path: &Path, prefer: Loader) -> Result<ModFile, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    read(std::io::BufReader::new(file), &path.file_name().unwrap_or_default().to_string_lossy(), prefer)
}

pub fn read(jar: impl Read + Seek, file: &str, prefer: Loader) -> Result<ModFile, String> {
    read_deep(jar, file, prefer, 0)
}

pub(crate) fn bytes<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str, limit: u64) -> Option<Vec<u8>> {
    let mut found = Vec::new();
    zip.by_name(name).ok()?.take(limit + 1).read_to_end(&mut found).ok()?;
    (found.len() as u64 <= limit).then_some(found)
}

fn read_deep(jar: impl Read + Seek, file: &str, prefer: Loader, depth: usize) -> Result<ModFile, String> {
    let mut zip = ZipArchive::new(jar).map_err(|_| "The file is damaged.".to_owned())?;
    let mut loaders: Vec<_> = DESCRIPTIONS.into_iter().filter(|(_, name)| zip.index_for_name(name).is_some()).collect();
    // Quilt's own description counts more there than the one for Fabric.
    loaders.sort_by_key(|(loader, _)| (*loader != prefer, !prefer.runs(*loader)));
    let Some((loader, name)) = loaders.first().copied() else {
        return Err("It is not a mod for Fabric, Quilt, NeoForge or Forge.".to_owned());
    };
    let text = bytes(&mut zip, name, TEXT_LIMIT).ok_or("Its description cannot be read.")?;
    let text = String::from_utf8_lossy(&text);
    let mut nested = Vec::new();
    let broken = |e: String| format!("Its description is damaged: {e}");
    let mut m = match loader {
        Loader::Fabric | Loader::Quilt => {
            // Some mods have line breaks inside of texts, which Fabric allows.
            let facts = serde_json::from_str(&text.replace(char::is_control, " ")).map_err(|e| broken(e.to_string()))?;
            if loader == Loader::Fabric { fabric(&facts, &mut nested) } else { quilt(&facts, &mut nested) }
        }
        _ => {
            let facts: toml::Table = text.parse().map_err(|e: toml::de::Error| broken(e.message().to_owned()))?;
            let facts = serde_json::to_value(facts).map_err(|e| broken(e.to_string()))?;
            let manifest = bytes(&mut zip, "META-INF/MANIFEST.MF", TEXT_LIMIT).unwrap_or_default();
            if let Some(list) = bytes(&mut zip, "META-INF/jarjar/metadata.json", TEXT_LIMIT)
                && let Ok(list) = serde_json::from_slice::<Value>(&list)
            {
                nested.extend(each(&list["jars"]).filter_map(|j| Some(j["path"].as_str()?.to_owned())));
            }
            forge(&facts, &String::from_utf8_lossy(&manifest))
        }
    };
    if m.id.is_empty() {
        return Err("Its description has no id.".to_owned());
    }
    m.file = file.to_owned();
    if m.name.is_empty() {
        m.name.clone_from(&m.id);
    }
    m.loaders = DESCRIPTIONS.iter().map(|(l, _)| *l).filter(|l| loaders.iter().any(|(has, _)| has == l)).collect();
    // shortcut: only of the mod itself, not of those inside of it, which are mostly parts of Fabric API.
    if depth == 0 {
        m.changes = mixins::changes(&mut zip, &m.mixins);
    }
    m.things = zip.file_names().flatten().filter_map(|name| thing(&name)).collect();
    m.things.sort();
    m.things.dedup();
    nested.sort();
    nested.dedup();
    for inner in nested.iter().filter(|_| depth < DEPTH) {
        let Some(jar) = bytes(&mut zip, inner, JAR_LIMIT) else { continue };
        // Libraries without a description are of no interest here.
        if let Ok(inner) = read_deep(Cursor::new(jar), inner, prefer, depth + 1) {
            m.things.extend(inner.things);
            m.brings.push((inner.id, inner.version));
            m.brings.extend(inner.brings);
        }
    }
    Ok(m)
}

/// `assets/ores/blockstates/tin.json` is the block `ores:tin`.
fn thing(path: &str) -> Option<String> {
    let (space, rest) = path.strip_prefix("assets/")?.split_once('/')?;
    let name = rest.strip_prefix("blockstates/").or(rest.strip_prefix("items/"))?.strip_suffix(".json")?;
    (space != "minecraft").then(|| format!("{space}:{name}"))
}

fn each(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_owned()
}

fn empty() -> ModFile {
    ModFile {
        file: String::new(),
        id: String::new(),
        name: String::new(),
        version: String::new(),
        about: String::new(),
        loaders: Vec::new(),
        side: Side::Both,
        client_start: false,
        mixins: Vec::new(),
        changes: Vec::new(),
        needs: Vec::new(),
        brings: Vec::new(),
        things: Vec::new(),
    }
}

fn side(name: &Value) -> Side {
    match name.as_str() {
        Some("client") => Side::Client,
        Some("server" | "dedicated_server") => Side::Server,
        _ => Side::Both,
    }
}

/// A text or a list of texts, of which one has to fit.
fn ranges(value: &Value) -> Vec<String> {
    match value {
        Value::String(one) => vec![one.clone()],
        // Quilt's `{"any": […]}`. Its `all` is the same as one text with spaces.
        Value::Object(o) if o.contains_key("any") => each(&value["any"]).flat_map(ranges).collect(),
        Value::Object(o) if o.contains_key("all") => {
            vec![each(&value["all"]).filter_map(Value::as_str).collect::<Vec<_>>().join(" ")]
        }
        _ => each(value).filter_map(Value::as_str).map(str::to_owned).collect(),
    }
}

fn fabric(facts: &Value, nested: &mut Vec<String>) -> ModFile {
    let mut m = empty();
    m.id = text(&facts["id"]);
    m.name = text(&facts["name"]);
    m.version = text(&facts["version"]);
    m.about = text(&facts["description"]);
    m.side = side(&facts["environment"]);
    m.client_start = !facts["entrypoints"]["client"].is_null();
    m.mixins = each(&facts["mixins"]).map(|c| text(if c.is_string() { c } else { &c["config"] })).collect();
    for (key, bond) in [("depends", Bond::Required), ("breaks", Bond::Breaks), ("conflicts", Bond::Discouraged)] {
        for (id, range) in facts[key].as_object().into_iter().flatten() {
            m.needs.push(Need { id: id.clone(), bond, ranges: ranges(range), maven: false });
        }
    }
    m.brings = each(&facts["provides"]).map(|p| (text(p), m.version.clone())).collect();
    nested.extend(each(&facts["jars"]).map(|j| text(&j["file"])));
    m
}

fn quilt(facts: &Value, nested: &mut Vec<String>) -> ModFile {
    let loader = &facts["quilt_loader"];
    let mut m = empty();
    m.id = text(&loader["id"]);
    m.version = text(&loader["version"]);
    m.name = text(&loader["metadata"]["name"]);
    m.about = text(&loader["metadata"]["description"]);
    m.side = side(&facts["minecraft"]["environment"]);
    let starts = &loader["entrypoints"];
    m.client_start = ["client", "client_init"].iter().any(|key| !starts[key].is_null());
    m.mixins = ranges(&facts["mixin"]);
    for (key, bond) in [("depends", Bond::Required), ("breaks", Bond::Breaks)] {
        for need in each(&loader[key]).filter(|need| need["optional"] != true) {
            let id = if need.is_string() { text(need) } else { text(&need["id"]) };
            // `group:id` is allowed, and so is a list of which one is enough, which is left to the loader.
            if let Some(id) = id.rsplit(':').next().filter(|id| !id.is_empty()) {
                m.needs.push(Need { id: id.to_owned(), bond, ranges: ranges(&need["versions"]), maven: false });
            }
        }
    }
    let provides = each(&loader["provides"]).map(|p| if p.is_string() { text(p) } else { text(&p["id"]) });
    m.brings = provides.map(|id| (id, m.version.clone())).collect();
    nested.extend(each(&loader["jars"]).map(text));
    m
}

fn forge(facts: &Value, manifest: &str) -> ModFile {
    let mut m = empty();
    let mut mods = each(&facts["mods"]);
    let first = mods.next().unwrap_or(&Value::Null);
    let version = |of: &Value| {
        let said = text(&of["version"]);
        if said.contains("${file.jarVersion}") {
            let line = manifest.lines().find_map(|l| l.strip_prefix("Implementation-Version:"));
            return line.unwrap_or_default().trim().to_owned();
        }
        said
    };
    m.id = text(&first["modId"]);
    m.name = text(&first["displayName"]);
    m.version = version(first);
    m.about = text(&first["description"]).split_whitespace().collect::<Vec<_>>().join(" ");
    m.mixins = each(&facts["mixins"]).map(|c| text(&c["config"])).collect();
    // Forge names them here.
    let named = manifest.lines().find_map(|l| l.strip_prefix("MixinConfigs:"));
    m.mixins.extend(named.into_iter().flat_map(|l| l.split(',')).map(|c| c.trim().to_owned()));
    // Both start one class for both sides, so nothing says whether the client has something to do.
    m.client_start = true;
    m.side = if facts["clientSideOnly"] == true { Side::Client } else { Side::Both };
    m.brings = mods.map(|other| (text(&other["modId"]), version(other))).collect();
    for need in each(&facts["dependencies"][&m.id]) {
        let bond = match need["type"].as_str().map(str::to_lowercase).as_deref() {
            Some("incompatible") => Bond::Breaks,
            Some("discouraged") => Bond::Discouraged,
            Some("optional") => continue,
            None if need["mandatory"] == false => continue,
            _ => Bond::Required,
        };
        let range = text(&need["versionRange"]);
        let ranges = if range.is_empty() { Vec::new() } else { vec![range] };
        m.needs.push(Need { id: text(&need["modId"]), bond, ranges, maven: true });
    }
    m
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn jar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn look(files: &[(&str, &[u8])], prefer: Loader) -> Result<ModFile, String> {
        read(Cursor::new(jar(files)), "a.jar", prefer)
    }

    #[test]
    fn a_fabric_mod_with_another_inside() {
        let inner = jar(&[("fabric.mod.json", br#"{"id": "inner", "version": "3", "provides": ["old-inner"]}"#)]);
        let facts = b"{\"id\": \"map\", \"name\": \"Map\", \"version\": \"1.2\", \"description\": \"two\nlines\", \
            \"environment\": \"client\", \"entrypoints\": {\"client\": [\"a.B\"]}, \"mixins\": [\"a.json\"], \
            \"depends\": {\"minecraft\": [\"26.4\", \"26.4.1\"]}, \"breaks\": {\"x\": \"<2\"}, \"jars\": [{\"file\": \"in/i.jar\"}]}";
        let m = look(
            &[
                ("fabric.mod.json", facts),
                ("in/i.jar", &inner),
                ("assets/ores/blockstates/tin.json", b"{}"),
                ("assets/ores/items/tin.json", b"{}"),
            ],
            Loader::Fabric,
        )
        .unwrap();
        assert_eq!(
            (m.id.as_str(), m.about.as_str(), m.side, m.client_start, m.mixins.len()),
            ("map", "two lines", Side::Client, true, 1)
        );
        assert_eq!(m.brings, [("inner".to_owned(), "3".to_owned()), ("old-inner".to_owned(), "3".to_owned())]);
        assert_eq!(m.things, ["ores:tin"]);
        assert_eq!((m.needs.len(), m.needs[0].ranges.len(), m.needs[1].bond), (2, 2, Bond::Breaks));
    }

    #[test]
    fn a_jar_for_two_loaders_is_read_for_the_wanted_one() {
        let quilt = br#"{"quilt_loader": {"id": "q", "version": "1", "metadata": {"name": "Q"},
            "depends": ["a", {"id": "g:b", "versions": {"any": ["1", "2"]}}, {"id": "c", "optional": true}]}}"#;
        let neoforge = br#"
            [[mods]]
            modId = "n"
            version = "${file.jarVersion}"
            displayName = "N"
            description = '''many
              lines'''
            [[dependencies.n]]
            modId = "minecraft"
            type = "required"
            versionRange = "[26.4,)"
            [[dependencies.n]]
            modId = "bad"
            type = "incompatible"
            [[dependencies.n]]
            modId = "nice"
            type = "optional"
        "#;
        let files: [(&str, &[u8]); 3] = [
            ("quilt.mod.json", quilt),
            ("META-INF/neoforge.mods.toml", neoforge),
            ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\nImplementation-Version: 4.5\r\n"),
        ];
        let q = look(&files, Loader::Quilt).unwrap();
        let ids: Vec<_> = q.needs.iter().map(|n| (n.id.as_str(), n.ranges.len())).collect();
        assert_eq!((q.id.as_str(), ids), ("q", vec![("a", 0), ("b", 2)]));
        let n = look(&files, Loader::NeoForge).unwrap();
        assert_eq!((n.id.as_str(), n.version.as_str(), n.about.as_str()), ("n", "4.5", "many lines"));
        let bonds: Vec<_> = n.needs.iter().map(|n| (n.id.as_str(), n.bond, n.maven)).collect();
        assert_eq!(bonds, [("minecraft", Bond::Required, true), ("bad", Bond::Breaks, true)]);
        assert_eq!(n.loaders, [Loader::Quilt, Loader::NeoForge]);
    }

    #[test]
    fn damaged_files_are_refused_with_a_reason() {
        assert!(read(Cursor::new(b"no zip".to_vec()), "a.jar", Loader::Fabric).is_err());
        assert!(look(&[("a.txt", b"")], Loader::Fabric).unwrap_err().contains("not a mod"));
        assert!(look(&[("fabric.mod.json", b"{")], Loader::Fabric).unwrap_err().contains("damaged"));
        assert!(look(&[("fabric.mod.json", b"{}")], Loader::Fabric).unwrap_err().contains("no id"));
    }
}
