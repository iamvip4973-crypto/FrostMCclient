//! Finds the player's Minecraft: that of the official launcher, or that of Frost's launcher.

use std::path::{Path, PathBuf};

use frost_net::Version;
use serde_json::Value;

use crate::loaders::Start;
use crate::worlds::Tools;

/// Everything of Minecraft that Frost uses.
#[derive(Debug, Default, PartialEq)]
pub struct Home {
    pub jar: PathBuf,
    pub assets: PathBuf,
    /// Number of the list of assets.
    pub index: String,
    pub tools: Tools,
}

/// Where launchers keep Minecraft.
fn places() -> Vec<PathBuf> {
    let below = |variable: &str, rest: &str| std::env::var_os(variable).map(|v| PathBuf::from(v).join(rest));
    let places =
        [below("APPDATA", ".minecraft"), below("LOCALAPPDATA", "dev.frostclient.launcher/library"), below("HOME", ".minecraft")];
    places.into_iter().flatten().collect()
}

/// Folders with worlds that were made in Minecraft.
pub fn saves(folder: Option<&Path>) -> Vec<PathBuf> {
    let own = std::env::var_os("APPDATA").map(|v| PathBuf::from(v).join(".minecraft"));
    let mut all: Vec<_> = folder.map(Path::to_owned).into_iter().chain(own).map(|p| p.join("saves")).collect();
    all.dedup();
    all
}

/// Where the official launcher keeps Java, apart from Minecraft's folder.
fn java_places() -> Vec<PathBuf> {
    let below = |variable: &str, rest: &str| std::env::var_os(variable).map(|v| PathBuf::from(v).join(rest));
    let store = "Packages/Microsoft.4297127D64EC6_8wekyb3d8bbwe/LocalCache/Local/runtime";
    [below("LOCALAPPDATA", store), below("ProgramFiles(x86)", "Minecraft Launcher/runtime")].into_iter().flatten().collect()
}

/// The version that is played if nobody asks for another one.
pub const USUAL: &str = "26.4.1";

/// What Minecraft says about itself.
pub fn version(jar: &Path) -> Result<Version, String> {
    let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", jar.display());
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar).map_err(|e| failed(&e))?).map_err(|e| failed(&e))?;
    let about: Value =
        serde_json::from_reader(archive.by_name("version.json").map_err(|e| failed(&e))?).map_err(|e| failed(&e))?;
    let number = |key: &str| about[key].as_i64().ok_or_else(|| failed(&"it does not say its version"));
    let name = about["id"].as_str().ok_or_else(|| failed(&"it does not say its version"))?.to_owned();
    Ok(Version { name, protocol: number("protocol_version")? as i32, data: number("world_version")? })
}

/// This version of Minecraft in `folder`, or in the usual places.
pub fn find(folder: Option<&Path>, wanted: &str) -> Result<Home, String> {
    let places = folder.map_or_else(places, |f| vec![f.to_owned()]);
    let Some(folder) = places.iter().find(|p| p.join(format!("versions/{wanted}/{wanted}.jar")).is_file()) else {
        return Err(format!(
            "Frost needs Minecraft {wanted}, which is not on this computer yet. Install it with the Minecraft Launcher or with \
             Frost's launcher, start it once, and then start Frost again."
        ));
    };
    read(folder, wanted, &java_places())
}

fn read(folder: &Path, wanted: &str, java: &[PathBuf]) -> Result<Home, String> {
    let version = folder.join("versions").join(wanted);
    let about = crate::facts::read(&version.join(format!("{wanted}.json")))?;
    let about: Value = serde_json::from_str(&about).map_err(|e| format!("{wanted}.json: {e}"))?;
    let libraries = folder.join("libraries");
    let jar = version.join(format!("{wanted}.jar"));
    let mut jars = vec![jar.clone()];
    for library in about["libraries"].as_array().into_iter().flatten().filter(|l| is_wanted(l)) {
        jars.extend(library["downloads"]["artifact"]["path"].as_str().map(|p| libraries.join(p)).filter(|p| p.is_file()));
    }
    let kind = about["javaVersion"]["component"].as_str().unwrap_or("java-runtime");
    let places = [folder.join("runtime"), folder.join("runtimes")].into_iter().chain(java.iter().cloned());
    let tools = Tools {
        java: places.filter_map(|p| java_in(&p, kind)).next().unwrap_or_else(|| "java".into()),
        jars,
        loaders: fabric(&libraries).map(Start::fabric).into_iter().collect(),
        memory: 2048,
    };
    Ok(Home { jar, assets: folder.join("assets"), index: about["assetIndex"]["id"].as_str().unwrap_or("").to_owned(), tools })
}

/// Libraries for other systems have rules.
fn is_wanted(library: &Value) -> bool {
    let system = if cfg!(target_os = "macos") { "osx" } else { std::env::consts::OS };
    let rules = library["rules"].as_array().map_or(&[][..], Vec::as_slice);
    let fits = |rule: &&Value| rule["os"]["name"].as_str().is_none_or(|name| name == system);
    rules.is_empty() || rules.iter().rfind(fits).is_some_and(|r| r["action"] == "allow")
}

/// The official launcher has `<kind>/<system>/<kind>/bin`, Frost's has `<kind>-<version>/bin`.
fn java_in(folder: &Path, kind: &str) -> Option<PathBuf> {
    let program = if cfg!(windows) { "bin/java.exe" } else { "bin/java" };
    let inside = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let own = inside(folder).into_iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(kind)));
    let mut all = own.flat_map(|p| inside(&p).into_iter().map(|system| system.join(kind)).chain([p]).collect::<Vec<_>>());
    all.find_map(|p| Some(p.join(program)).filter(|p| p.is_file()))
}

/// The newest Fabric Loader that has everything it needs, with that.
fn fabric(libraries: &Path) -> Option<Vec<PathBuf>> {
    let own = libraries.join("net/fabricmc/fabric-loader");
    let versions = std::fs::read_dir(&own).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok());
    let numbers = |v: &String| v.split('.').map(|n| n.parse().unwrap_or(0)).collect::<Vec<u32>>();
    let mut versions: Vec<_> = versions.collect();
    versions.sort_by_key(|v| std::cmp::Reverse(numbers(v)));
    versions.iter().find_map(|v| complete(libraries, own.join(v).join(format!("fabric-loader-{v}.jar"))))
}

fn complete(libraries: &Path, loader: PathBuf) -> Option<Vec<PathBuf>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&loader).ok()?).ok()?;
    let about: Value = serde_json::from_reader(archive.by_name("fabric-installer.json").ok()?).ok()?;
    let needed = ["common", "client"].iter().flat_map(|side| about["libraries"][side].as_array().into_iter().flatten());
    let needed = needed.map(|l| Some(libraries.join(maven(l["name"].as_str()?)?)).filter(|p| p.is_file()));
    std::iter::once(Some(loader)).chain(needed).collect()
}

/// `a.b:c:1` is in `a/b/c/1/c-1.jar`.
pub fn maven(name: &str) -> Option<String> {
    let mut parts = name.split(':');
    let (group, name, version) = (parts.next()?, parts.next()?, parts.next()?);
    Some(format!("{}/{name}/{version}/{name}-{version}.jar", group.replace('.', "/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn minecraft_is_found_with_java_and_the_newest_fabric() {
        let folder = std::env::temp_dir().join(format!("frost-home-{}", std::process::id()));
        let write = |name: &str, text: &[u8]| {
            let file = folder.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            file
        };
        let other = if cfg!(windows) { "linux" } else { "windows" };
        let library = |name: &str, rules: Value| {
            write(&format!("libraries/{name}"), b"");
            serde_json::json!({"downloads": {"artifact": {"path": name}}, "rules": rules})
        };
        let about = serde_json::json!({
            "assetIndex": {"id": "36"}, "javaVersion": {"component": "java-runtime-x"},
            "libraries": [
                library("a.jar", serde_json::json!([])),
                library("b.jar", serde_json::json!([{"action": "allow", "os": {"name": other}}])),
                library("c.jar", serde_json::json!([{"action": "allow"}, {"action": "disallow", "os": {"name": other}}])),
            ],
        });
        write(&format!("versions/{USUAL}/{USUAL}.json"), about.to_string().as_bytes());
        let jar = write(&format!("versions/{USUAL}/{USUAL}.jar"), b"");
        let program = if cfg!(windows) { "java.exe" } else { "java" };
        let java = write(&format!("runtime/java-runtime-x/any/java-runtime-x/bin/{program}"), b"");
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("fabric-installer.json", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"{"libraries": {"common": [{"name": "x.y:z:1"}], "client": []}}"#).unwrap();
        let zip = zip.finish().unwrap().into_inner();
        write("libraries/net/fabricmc/fabric-loader/0.9.9/fabric-loader-0.9.9.jar", &zip);
        let loader = write("libraries/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar", &zip);

        let home = read(&folder, USUAL, &[]).unwrap();
        assert_eq!(home.tools.loaders, [], "a library is missing");
        let needed = write("libraries/x/y/z/1/z-1.jar", b"");
        let mut newer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        newer.start_file("fabric-installer.json", zip::write::SimpleFileOptions::default()).unwrap();
        newer.write_all(br#"{"libraries": {"common": [{"name": "x.y:z:2"}], "client": []}}"#).unwrap();
        let newer = newer.finish().unwrap().into_inner();
        write("libraries/net/fabricmc/fabric-loader/0.21.0/fabric-loader-0.21.0.jar", &newer);
        let libraries = folder.join("libraries");
        let jars = vec![jar.clone(), libraries.join("a.jar"), libraries.join("c.jar")];
        let tools = Tools { java, jars, loaders: vec![Start::fabric(vec![loader, needed])], memory: 2048 };
        let (assets, index) = (folder.join("assets"), "36".to_owned());
        assert_eq!(read(&folder, USUAL, &[]).unwrap(), Home { jar, assets, index, tools });
        std::fs::remove_dir_all(folder).unwrap();
    }
}
