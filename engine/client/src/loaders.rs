//! The loaders for mods: which of them are on this computer, how each one starts, and how the ones that Frost can get
//! are installed. Every loader runs in a Minecraft of its own next to Frost, so that mods of all of them can be used at once.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

use frost_net::{V26_4_1, before, version};
use frost_resolver::Loader;
use serde_json::Value;

use crate::home::maven;
use crate::server_packs::agent;
use crate::worlds::{self, Tools};

/// Frost's own place for loaders. It is laid out like the folder of a launcher, which the installers want.
const FOLDER: &str = "loaders";
/// Tells NeoForge where it is.
const LIBRARIES: &str = "-DlibraryDirectory=";
const MOST: u64 = 64 << 20;

/// How a loader is started.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub loader: Loader,
    pub main: String,
    pub jvm: Vec<String>,
    pub game: Vec<String>,
    /// The loader and its libraries.
    pub jars: Vec<PathBuf>,
}

impl Start {
    /// The same for the server of a world. The installation for a player has all that this needs, only under another name.
    /// `folder` is Frost's own.
    pub fn for_worlds(mut self, folder: &Path) -> std::io::Result<Self> {
        self.game.iter_mut().filter(|a| *a == "forge_client").for_each(|a| *a = "forge_server".into());
        if self.loader != Loader::NeoForge {
            return Ok(self);
        }
        self.main = "net.neoforged.fml.startup.Server".into();
        let missing = || std::io::Error::other("NeoForge is not installed as Frost knows it");
        let own = std::path::absolute(folder.join(FOLDER).join("server-libraries"))?;
        for (from, to, end) in
            [("neoforge", "neoforge", "-universal"), ("minecraft-client-patched", "minecraft-server-patched", "")]
        {
            let from = self.neoforge(None, from, end).ok_or_else(missing)?;
            let to = self.neoforge(Some(&own), to, end).ok_or_else(missing)?;
            // A server that runs holds it open. Its name has the version.
            if !to.exists() {
                std::fs::create_dir_all(to.parent().unwrap_or(&own))?;
                link(&from, &to)?;
            }
        }
        let place = self.jvm.iter_mut().find(|a| a.starts_with(LIBRARIES)).ok_or_else(missing)?;
        *place = format!("{LIBRARIES}{}", own.display());
        Ok(self)
    }

    /// A jar of NeoForge's version in this folder of libraries, or in the one that it is told to use.
    fn neoforge(&self, libraries: Option<&Path>, name: &str, end: &str) -> Option<PathBuf> {
        let own = self.jvm.iter().find_map(|a| a.strip_prefix(LIBRARIES)).map(Path::new);
        let at = self.game.iter().position(|a| a == "--fml.neoForgeVersion")?;
        let version = self.game.get(at + 1)?;
        let folder = libraries.or(own)?.join("net/neoforged").join(name).join(version);
        Some(folder.join(format!("{name}-{version}{end}.jar")))
    }

    /// Where the loader has its own data for the game, if it is one that has some.
    pub fn data(&self) -> Option<PathBuf> {
        let is_data = |j: &&PathBuf| j.to_string_lossy().ends_with("-universal.jar");
        self.neoforge(None, "neoforge", "-universal").or_else(|| self.jars.iter().find(is_data).cloned())
    }

    /// What its client adds to the name of a server, so that a server with the same loader knows it. Seen in what Forge's
    /// own client sends.
    pub fn mark(loader: Loader) -> &'static str {
        if loader == Loader::Forge { "?FORGE=0" } else { "" }
    }

    pub fn fabric(jars: Vec<PathBuf>) -> Self {
        let main = "net.fabricmc.loader.impl.launch.knot.KnotClient".into();
        Self { loader: Loader::Fabric, main, jvm: Vec::new(), game: Vec::new(), jars }
    }
}

/// An installer that the makers of a loader publish.
struct Official {
    loader: Loader,
    url: &'static str,
    /// Of the file that was tried with Frost. Another one is not run.
    sha512: &'static str,
    order: &'static str,
}

// Quilt has no version for this Minecraft yet. If there is one in Minecraft's folder, it is used.
const OFFICIAL: [Official; 2] = [
    Official {
        loader: Loader::NeoForge,
        url: "https://maven.neoforged.net/releases/net/neoforged/neoforge/26.4.1.5-beta/neoforge-26.4.1.5-beta-installer.jar",
        sha512: "95807d463951c2cf9f7095f97c6f7ababe9f650b99fd4b18d33925c6a8e5ec8547abb2bda754a7f16bbd91346694a4e472159197e37f17475e51ecf0e3625b03",
        order: "--install-client",
    },
    Official {
        loader: Loader::Forge,
        url: "https://maven.minecraftforge.net/net/minecraftforge/forge/26.4.1-68.0.2/forge-26.4.1-68.0.2-installer.jar",
        sha512: "6543c305f8ac3a1235c3cb54f7ef8c14edd4cad8cd10fe47d4b83f0cfe7d09b36c31004c5b7d886f08884dbf8f126090957c85a0c333a25b88a33f4dcbb80777",
        order: "--installClient",
    },
];

pub fn can_install(loader: Loader) -> bool {
    // Those are for one version of Minecraft.
    !before(V26_4_1) && OFFICIAL.iter().any(|o| o.loader == loader)
}

/// The loaders in the folders of launchers, and those that Frost has installed. One of each kind.
pub fn find(places: &[&Path], own: &Path) -> Vec<Start> {
    let own = own.join(FOLDER);
    let mut found: Vec<Start> = Vec::new();
    for place in std::iter::once(own.as_path()).chain(places.iter().copied()) {
        let versions = std::fs::read_dir(place.join("versions")).into_iter().flatten().flatten();
        let mut names: Vec<_> = versions.filter_map(|v| v.file_name().into_string().ok()).collect();
        // shortcut: the last one by name is taken for the newest.
        names.sort_by(|a, b| b.cmp(a));
        for start in names.iter().filter_map(|name| read(place, name)) {
            if found.iter().all(|f| f.loader != start.loader) {
                found.push(start);
            }
        }
    }
    found
}

/// None if it is something else, for another Minecraft, or not complete.
fn read(place: &Path, name: &str) -> Option<Start> {
    let text = std::fs::read_to_string(place.join("versions").join(name).join(format!("{name}.json"))).ok()?;
    let about: Value = serde_json::from_str(&text).ok()?;
    if about["inheritsFrom"] != version().name.as_str() {
        return None;
    }
    let main = about["mainClass"].as_str()?;
    // Fabric is found in another way, which also works without a version of its own.
    let kinds = [("net.neoforged.", Loader::NeoForge), ("net.minecraftforge.", Loader::Forge), ("org.quiltmc.", Loader::Quilt)];
    let loader = kinds.iter().find(|(begin, _)| main.starts_with(begin))?.1;
    let libraries = place.join("libraries");
    let jars = about["libraries"].as_array()?.iter().map(|library| {
        let known = library["downloads"]["artifact"]["path"].as_str().map(str::to_owned);
        known.or_else(|| maven(library["name"].as_str()?)).map(|p| libraries.join(p)).filter(|p| p.is_file())
    });
    let folder = std::path::absolute(&libraries).ok()?.to_string_lossy().into_owned();
    let words = |kind: &str| -> Vec<String> {
        let all = about["arguments"][kind].as_array().into_iter().flatten().filter_map(Value::as_str);
        all.map(|word| word.replace("${library_directory}", &folder)).collect()
    };
    let mut jvm = words("jvm");
    if loader == Loader::Quilt {
        // It would show what is wrong in a window.
        jvm.push("-Dloader.disable_forked_guis=true".into());
    }
    Some(Start { loader, main: main.to_owned(), jvm, game: words("game"), jars: jars.collect::<Option<_>>()? })
}

/// `libraries/a/b/1/b-1.jar` is a version of `a/b`. None for files that are kept in another way.
fn library(jar: &Path) -> Option<[&str; 2]> {
    let mut names = jar.iter().rev().filter_map(|n| n.to_str());
    let (file, version, name, group) = (names.next()?, names.next()?, names.next()?, names.next()?);
    file.strip_prefix(name)?.strip_prefix('-')?.starts_with(version).then_some([group, name])
}

/// The loader's jars and then Minecraft's, without those that the loader has in another version.
pub fn class_path(own: &[PathBuf], minecraft: &[PathBuf]) -> Vec<PathBuf> {
    let replaced: Vec<_> = own.iter().filter_map(|jar| library(jar)).collect();
    let rest = minecraft.iter().filter(|jar| library(jar).is_none_or(|l| !replaced.contains(&l)));
    own.iter().chain(rest).cloned().collect()
}

/// Gets the official installer and lets it work in Frost's own folder. The answer comes when it is done.
pub fn install(loader: Loader, tools: &Tools, folder: &Path) -> Receiver<Result<(), String>> {
    let (sender, answer) = channel();
    let (tools, place) = (tools.clone(), folder.join(FOLDER));
    std::thread::spawn(move || drop(sender.send(run(loader, &tools, &place))));
    answer
}

fn run(loader: Loader, tools: &Tools, place: &Path) -> Result<(), String> {
    let name = loader.label();
    let official = OFFICIAL.iter().find(|o| o.loader == loader).ok_or(format!("{name} cannot be installed here."))?;
    let failed = |e: std::io::Error| format!("{}: {e}", place.display());
    let minecraft = &version().name;
    let version = place.join("versions").join(minecraft);
    std::fs::create_dir_all(&version).map_err(failed)?;
    // The installers change nothing without it.
    let profiles = place.join("launcher_profiles.json");
    if !profiles.exists() {
        std::fs::write(profiles, "{\"profiles\":{}}").map_err(failed)?;
    }
    let jar = tools.jars.first().ok_or("Minecraft is missing.")?;
    link(jar, &version.join(format!("{minecraft}.jar"))).map_err(failed)?;
    let about = jar.with_extension("json");
    if about.is_file() {
        link(&about, &version.join(format!("{minecraft}.json"))).map_err(failed)?;
    }

    let installer = place.join("installer.jar");
    let network = |e: String| format!("{name} could not be downloaded: {e}");
    let answer = agent(600).get(official.url).call().map_err(|e| network(e.to_string()))?;
    let mut bytes = Vec::new();
    let body = answer.into_body().into_with_config().limit(MOST).reader().read_to_end(&mut bytes);
    body.map_err(|e| network(e.to_string()))?;
    File::create(&installer).and_then(|mut f| f.write_all(&bytes)).map_err(failed)?;
    if frost_discover::sha512(&installer).map_err(failed)? != official.sha512 {
        let _ = std::fs::remove_file(&installer);
        return Err(network("it is not the file that Frost knows".into()));
    }
    let log = place.join("log.txt");
    let output = File::create(&log).map_err(failed)?;
    let mut command = Command::new(&tools.java);
    command.args(["-jar", "installer.jar", official.order, "."]).current_dir(place);
    command.stdin(Stdio::null()).stdout(output.try_clone().map_err(failed)?).stderr(output);
    crate::system::hide_window(&mut command, false);
    let ended = command.status().map_err(|e| format!("Java did not start ({}): {e}", tools.java.display()))?;
    let _ = std::fs::remove_file(&installer);
    if !ended.success() {
        return Err(format!("The installer of {name} did not finish. {}", worlds::reason(&[], &log)));
    }
    Ok(())
}

/// The same file in a second place, without a copy if the disk can do that.
pub fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        std::fs::remove_file(to)?;
    }
    std::fs::hard_link(from, to).or_else(|_| std::fs::copy(from, to).map(drop))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaders_are_found_and_replace_libraries_of_minecraft() {
        let folder = std::env::temp_dir().join(format!("frost-loaders-{}", std::process::id()));
        let place = folder.join(FOLDER);
        let write = |name: &str, text: &str| {
            let file = place.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        let about = |main: &str, minecraft: &str| {
            serde_json::json!({
                "inheritsFrom": minecraft, "mainClass": main,
                "arguments": {"game": ["--a"], "jvm": ["-Dx=${library_directory}"]},
                "libraries": [{"downloads": {"artifact": {"path": "org/asm/2/asm-2.jar"}}}, {"name": "x.y:z:1"}],
            })
            .to_string()
        };
        write("versions/neo/neo.json", &about("net.neoforged.fml.startup.Client", &version().name));
        write("versions/forge/forge.json", &about("net.minecraftforge.bootstrap.ForgeBootstrap", "1.0"));
        write("libraries/org/asm/2/asm-2.jar", "");
        assert_eq!(find(&[], &folder), [], "a library is missing");
        write("libraries/x/y/z/1/z-1.jar", "");
        let found = find(&[&place], &folder);
        assert_eq!(found.iter().map(|s| s.loader).collect::<Vec<_>>(), [Loader::NeoForge]);
        assert_eq!(found[0].game, ["--a"]);
        assert!(found[0].jvm[0].ends_with("libraries"));

        let minecraft = ["m.jar", "l/org/asm/1/asm-1.jar", "l/org/asm/1/asm-1-natives.jar", "l/b/asm/1/asm-1.jar"];
        let all = class_path(&found[0].jars, &minecraft.map(PathBuf::from));
        assert_eq!(all[2..], ["m.jar", "l/b/asm/1/asm-1.jar"].map(PathBuf::from));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
