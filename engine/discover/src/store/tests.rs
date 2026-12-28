use std::cell::RefCell;
use std::io::Write;

use serde_json::{Value, json};
use sha2::{Digest, Sha512};

use super::*;
use crate::{Web, read_pack};

fn hash(bytes: &[u8]) -> String {
    Sha512::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for (name, body) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A marketplace in memory.
#[derive(Default)]
struct Fair {
    releases: Vec<Value>,
    files: HashMap<String, Vec<u8>>,
    asked: RefCell<Vec<String>>,
}

impl Fair {
    /// The newest has to be added first, as Modrinth lists them. `facts` goes into the jar.
    fn add(&mut self, project: &str, number: &str, needs: &[&str], facts: &Value) {
        let mut facts = facts.clone();
        facts["id"] = json!(project);
        facts["version"] = json!(number);
        let jar = zip_of(&[("fabric.mod.json", &facts.to_string())]);
        let needs = needs.iter().map(|n| json!({"project_id": n, "dependency_type": "required"}));
        let url = format!("https://cdn.modrinth.com/{project}-{number}");
        self.releases.push(json!({
            "id": format!("{project}{}", number.replace('.', "")), "project_id": project, "name": project, "version_number": number,
            "version_type": "release", "date_published": number, "game_versions": ["26.4.1"], "loaders": ["fabric"],
            "files": [{"url": url, "filename": format!("{project}-{number}.jar"), "size": jar.len(), "primary": true, "hashes": {"sha512": hash(&jar)}}],
            "dependencies": needs.collect::<Vec<_>>(),
        }));
        self.files.insert(url, jar);
    }
}

impl Web for Fair {
    fn ask(&self, url: &str, body: Option<&str>) -> Result<Vec<u8>> {
        self.asked.borrow_mut().push(url.to_owned());
        let body: Value = body.map_or(Value::Null, |b| serde_json::from_str(b).unwrap());
        let hash_of = |r: &Value| r["files"][0]["hashes"]["sha512"].as_str().unwrap().to_owned();
        let known = || {
            let hashes = body["hashes"].as_array().unwrap().iter();
            hashes.filter_map(|h| Some((h.as_str()?.to_owned(), self.releases.iter().find(|r| hash_of(r) == *h)?)))
        };
        let of = |project: &Value| self.releases.iter().filter(|r| r["project_id"] == *project).cloned().collect::<Vec<_>>();
        let path = url.strip_prefix("api/").unwrap();
        let answer = if path == "version_files" {
            Value::Object(known().map(|(h, r)| (h, r.clone())).collect())
        } else if path == "version_files/update" {
            Value::Object(known().map(|(h, r)| (h, of(&r["project_id"])[0].clone())).collect())
        } else if path.starts_with("projects") {
            let ids: HashSet<_> = self.releases.iter().map(|r| r["project_id"].as_str().unwrap()).collect();
            Value::Array(ids.into_iter().map(|id| json!({"id": id, "title": id.to_uppercase()})).collect())
        } else if let Some(id) = path.strip_prefix("version/") {
            self.releases.iter().find(|r| r["id"] == id).unwrap().clone()
        } else {
            Value::Array(of(&json!(path.split('/').nth(1).unwrap())))
        };
        Ok(answer.to_string().into_bytes())
    }

    fn fetch(&self, files: &[Remote], folder: &Path) -> Result<()> {
        for file in files {
            let Some(body) = self.files.get(&file.url) else { return Err(Problem::Network("gone".to_owned())) };
            assert_eq!(hash(body), file.sha512);
            fs::write(folder.join(&file.name), body).unwrap();
        }
        Ok(())
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("frost-discover-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("mods")).unwrap();
        Self(path)
    }

    fn mods(&self) -> Vec<String> {
        let mut names: Vec<_> =
            fs::read_dir(self.0.join("mods")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn store<'a>(folder: &'a Folder, fair: &'a Fair, fixed: &'a [String]) -> Store<'a> {
    let market = Modrinth { web: fair, api: "api" };
    Store { folder: &folder.0, minecraft: "26.4.1", loader: Some(Loader::Fabric), native: true, fixed, market }
}

#[test]
fn a_mod_comes_with_what_it_needs_and_is_updated() {
    let (folder, mut fair) = (Folder::new("needs"), Fair::default());
    fair.add("map", "1.0", &["lib"], &json!({"depends": {"lib": ">=1"}}));
    fair.add("lib", "1.0", &[], &json!({}));
    let s = store(&folder, &fair, &[]);
    assert_eq!(s.install(Kind::Mod, "map", None).unwrap(), "MAP 1.0 installed, with LIB.");
    assert_eq!(folder.mods(), ["lib-1.0.jar", "map-1.0.jar"]);
    let list = s.list(Kind::Mod).unwrap();
    assert_eq!((list[0].title.as_str(), list[0].brought, list[1].brought), ("LIB", true, false));
    assert_eq!((list[1].status, &list[1].problem), (Some(Status::Untested), &None));
    assert!(s.install(Kind::Mod, "map", None).unwrap_err().to_string().contains("already"));
    assert_eq!(s.needed_by("lib-1.0.jar").unwrap(), ["map"]);
    assert_eq!(s.updates().unwrap(), []);

    s.switch(Kind::Mod, "map-1.0.jar", false).unwrap();
    let mut newer = Fair::default();
    newer.add("map", "2.0", &["lib"], &json!({}));
    newer.releases.append(&mut fair.releases.clone());
    newer.files.extend(fair.files.clone());
    let s = store(&folder, &newer, &[]);
    let updates = s.updates().unwrap();
    assert_eq!((updates.len(), updates[0].from.as_str(), updates[0].to.as_str()), (1, "1.0", "2.0"));
    s.update(&[]).unwrap();
    assert_eq!(folder.mods(), ["lib-1.0.jar", "map-2.0.jar.disabled"], "it stays off");
    s.undo().unwrap();
    assert_eq!(folder.mods(), ["lib-1.0.jar", "map-1.0.jar.disabled"]);
    assert_eq!(s.updates().unwrap().len(), 1, "the record went back too");
    assert!(!s.can_undo() && s.undo().is_err());
    s.remove(Kind::Mod, "lib-1.0.jar").unwrap();
    assert_eq!(folder.mods(), ["map-1.0.jar.disabled"]);
    s.undo().unwrap();
    assert_eq!(folder.mods().len(), 2);
}

#[test]
fn nothing_changes_when_it_would_not_start() {
    let (folder, mut fair) = (Folder::new("refuse"), Fair::default());
    fair.add("old", "1.0", &[], &json!({"depends": {"minecraft": "1.21.x"}}));
    fair.add("enemy", "1.0", &[], &json!({"breaks": {"map": "*"}}));
    fair.add("map", "1.0", &[], &json!({}));
    let fixed = ["map-1.0.jar".to_owned()];
    let s = store(&folder, &fair, &fixed);
    let reason = s.install(Kind::Mod, "old", None).unwrap_err().to_string();
    assert!(reason.starts_with("Nothing was changed. old 1.0 needs Minecraft 1.21.x"), "{reason}");
    s.install(Kind::Mod, "map", None).unwrap();
    assert!(s.install(Kind::Mod, "enemy", None).unwrap_err().to_string().contains("does not work together"));
    assert_eq!(folder.mods(), ["map-1.0.jar"]);
    assert!(s.remove(Kind::Mod, "map-1.0.jar").is_err(), "the launcher's own");
    assert!(s.remove(Kind::Mod, "../content.json").is_err());
    assert!(s.install(Kind::Mod, "a/b", None).is_err());
    assert!(s.install(Kind::Mod, "map", Some("old10")).unwrap_err().to_string().contains("another project"));
}

#[test]
fn a_failed_or_interrupted_change_is_taken_back() {
    let (folder, mut fair) = (Folder::new("interrupted"), Fair::default());
    fair.add("map", "2.0", &[], &json!({}));
    fair.add("map", "1.0", &[], &json!({}));
    let s = store(&folder, &fair, &[]);
    s.install(Kind::Mod, "map", Some("map10")).unwrap();
    // Somebody else's file is where the new one belongs.
    fs::write(folder.0.join("mods/map-2.0.jar"), "mine").unwrap();
    assert!(s.install(Kind::Mod, "map", None).is_err());
    assert_eq!(folder.mods(), ["map-1.0.jar", "map-2.0.jar"]);
    assert_eq!(fs::read(folder.0.join("mods/map-2.0.jar")).unwrap(), b"mine");
    fs::remove_file(folder.0.join("mods/map-2.0.jar")).unwrap();
    assert!(!recover(&folder.0).unwrap());

    // As if the computer had been switched off after the first of two moves.
    s.install(Kind::Mod, "map", None).unwrap();
    fs::rename(folder.0.join(LAST), folder.0.join(CHANGE)).unwrap();
    fs::rename(folder.0.join("mods/map-2.0.jar"), folder.0.join(INCOMING).join("map-2.0.jar")).unwrap();
    assert!(recover(&folder.0).unwrap());
    assert_eq!(folder.mods(), ["map-1.0.jar"]);
    assert_eq!(s.list(Kind::Mod).unwrap()[0].version, "1.0");
}

#[test]
fn files_by_hand_are_recognised() {
    let (folder, mut fair) = (Folder::new("hand"), Fair::default());
    fair.add("map", "1.0", &[], &json!({}));
    let jar = fair.files.values().next().unwrap().clone();
    fs::write(folder.0.join("mods/renamed.jar"), jar).unwrap();
    let s = store(&folder, &fair, &[]);
    assert_eq!(s.list(Kind::Mod).unwrap()[0].project, None);
    assert!(s.install(Kind::Mod, "map", None).unwrap_err().to_string().contains("already"), "not a second time");
    assert_eq!(s.list(Kind::Mod).unwrap()[0].project.as_deref(), Some("map"));
}

#[test]
fn the_same_mod_for_two_loaders_stays_twice() {
    let (folder, mut fair) = (Folder::new("loaders"), Fair::default());
    fair.add("map", "1.0", &[], &json!({}));
    let jar = zip_of(&[("META-INF/neoforge.mods.toml", "modLoader = 'javafml'\n[[mods]]\nmodId = 'map'\nversion = '0.9'")]);
    let mut neo = fair.releases[0].clone();
    (neo["id"], neo["files"][0]["hashes"]["sha512"]) = (json!("neo"), json!(hash(&jar)));
    fair.releases.push(neo);
    fs::write(folder.0.join("mods/map-neo.jar"), jar).unwrap();
    let s = store(&folder, &fair, &[]);
    assert_eq!(s.updates().unwrap(), [], "it is not for Fabric");
    s.install(Kind::Mod, "map", None).unwrap();
    assert_eq!(folder.mods(), ["map-1.0.jar", "map-neo.jar"]);
    let neo = Store { loader: Some(Loader::NeoForge), ..store(&folder, &fair, &[]) };
    assert!(!neo.is_own(&neo.record().into_iter().find(|e| e.file == "map-1.0.jar").unwrap()));
}

#[test]
fn a_modpack() {
    let (folder, mut fair) = (Folder::new("pack"), Fair::default());
    fair.add("map", "1.0", &[], &json!({}));
    let file = &fair.releases[0]["files"][0];
    let index = |path: &str, url: &Value| {
        json!({"formatVersion": 1, "game": "minecraft", "name": "Fun", "versionId": "3",
        "dependencies": {"minecraft": "26.4.1", "fabric-loader": "0.20.1"},
        "files": [
            {"path": path, "downloads": [url], "fileSize": file["size"], "hashes": file["hashes"]},
            {"path": "mods/server.jar", "env": {"client": "unsupported"}},
        ]})
        .to_string()
    };
    let archive = folder.0.join("a.mrpack");
    let pack_of = |path: &str, url: &Value, extra: &str| {
        let index = index(path, url);
        let files = [
            ("modrinth.index.json", index.as_str()),
            ("client-overrides/config/a.txt", "client"),
            ("overrides/config/a.txt", "both"),
            (extra, "x"),
        ];
        fs::write(&archive, zip_of(&files)).unwrap();
        read_pack(&archive)
    };
    let pack = pack_of("mods/map.jar", &file["url"], "overrides/options.txt").unwrap();
    assert_eq!((pack.minecraft.as_str(), pack.loader.clone()), ("26.4.1", Some(("fabric".to_owned(), "0.20.1".to_owned()))));
    let s = store(&folder, &fair, &[]);
    assert_eq!(s.install_pack(&pack, &archive).unwrap(), "Fun 3 installed: 3 files, 1 projects.");
    assert_eq!(fs::read_to_string(folder.0.join("config/a.txt")).unwrap(), "client");
    assert_eq!(s.list(Kind::Mod).unwrap()[0].title, "MAP");
    assert!(s.install_pack(&pack, &archive).is_err(), "never over other files");

    assert!(pack_of("../evil.jar", &file["url"], "overrides/a").is_err());
    assert!(pack_of(".frost-instance", &file["url"], "overrides/a").is_err());
    assert!(pack_of("mods/a.jar", &json!("https://example.org/a.jar"), "overrides/a").is_err());
    let evil = pack_of("mods/b.jar", &file["url"], "overrides/../../evil.txt").unwrap();
    assert!(s.install_pack(&evil, &archive).is_err());
    assert!(!folder.0.parent().unwrap().join("evil.txt").exists());
}
