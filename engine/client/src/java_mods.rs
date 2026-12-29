//! Java mods in Frost's folder. Those of one loader run on the server of the player's own worlds. What mods of any loader
//! show runs in Minecraft's client next to Frost.

use std::path::{Path, PathBuf};

use frost_assets::Pack;
use frost_resolver::{Backend, Finding, Level, Loader, ModFile, Place, Status, resolve, status};

const FOLDER: &str = "mods";
/// At the end of the names of files that are off, as in the launcher and in others.
const OFF: &str = ".disabled";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Runs {
    InWorlds,
    /// In Minecraft's client next to Frost: what they show, and their keys.
    InClient,
    Everywhere,
    /// Only changes how Minecraft draws the world, which it does not do here.
    Nowhere,
    /// Its loader is not there, or it is damaged.
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct JavaMod {
    pub file: PathBuf,
    /// Which one it gets, or which one it would need.
    pub loader: Option<Loader>,
    pub name: String,
    pub version: String,
    pub about: String,
    pub runs: Runs,
    /// What it does in worlds rests, because those run with this other loader.
    pub rests: Option<Loader>,
    pub on: bool,
    /// What Frost knows about it: whether it was tried, or why it does not run.
    pub status: Status,
    pub note: String,
    /// The worst thing that is wrong with it next to the other mods, and what helps.
    pub problem: Option<Finding>,
    facts: Option<ModFile>,
}

fn place(loader: Loader) -> Place {
    Place { minecraft: frost_net::version().name.clone(), loader, loader_version: None, native: true }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// `loaders` are the ones that can be used, the best first.
pub fn list(folder: &Path, loaders: &[Loader]) -> Vec<JavaMod> {
    let files = std::fs::read_dir(folder.join(FOLDER)).into_iter().flatten().flatten().map(|e| e.path());
    let jars = files.filter(|p| file_name(p).trim_end_matches(OFF).ends_with(".jar"));
    let mut mods: Vec<_> = jars.map(|jar| read(jar, loaders)).collect();
    mods.sort_by_key(|m| m.name.to_lowercase());
    // Mods of different loaders do not meet each other. Those for Fabric join those for Quilt, if there are any.
    let family = |l: Loader| if l == Loader::Quilt { Loader::Fabric } else { l };
    let quilt = mods.iter().any(|m| m.on && m.loader == Some(Loader::Quilt));
    let of = |loader: Loader| {
        let group = mods.iter().filter(|m| m.on && m.loader.map(family) == Some(loader));
        let facts: Vec<ModFile> = group.filter_map(|m| m.facts.clone()).collect();
        resolve(&facts, &place(if quilt && loader == Loader::Fabric { Loader::Quilt } else { loader }))
    };
    for finding in [Loader::Fabric, Loader::NeoForge, Loader::Forge].map(of).into_iter().flatten().collect::<Vec<_>>() {
        let Some(m) = mods.iter_mut().find(|m| file_name(&m.file) == finding.file) else { continue };
        if finding.level != Level::Note && m.problem.is_none() {
            m.problem = Some(finding);
        }
    }
    let home = home(&mods, loaders);
    for m in mods.iter_mut().filter(|m| m.loader.is_some_and(|l| l != home)) {
        let misses = m.runs == Runs::InWorlds || m.runs == Runs::Everywhere && m.has_things();
        m.rests = misses.then_some(home);
        if m.runs == Runs::Everywhere {
            m.runs = Runs::InClient;
        }
    }
    mods
}

/// The loader of the own worlds, because a server can only have one: the first whose mods bring blocks or items, or else
/// the first whose mods have anything to do there.
fn home(mods: &[JavaMod], loaders: &[Loader]) -> Loader {
    let on = |l: Loader| mods.iter().filter(move |m| m.loader == Some(l) && m.runs_in_worlds());
    // shortcut: no world runs with Quilt, which has no version for the newest Minecraft. Upgrade once it has one.
    let mut able = loaders.iter().copied().filter(|l| *l != Loader::Quilt && on(*l).next().is_some());
    let first = able.next().unwrap_or(Loader::Fabric);
    let Some(second) = able.next() else { return first };
    std::iter::once(first).chain([second]).chain(able).find(|l| on(*l).any(JavaMod::has_things)).unwrap_or(first)
}

impl JavaMod {
    fn runs_in_worlds(&self) -> bool {
        self.on && self.rests.is_none() && matches!(self.runs, Runs::InWorlds | Runs::Everywhere)
    }

    /// Whether it brings blocks or items. A damaged file stops the server, which says what is wrong with it.
    fn has_things(&self) -> bool {
        Pack::open(&self.file, &[]).is_ok_and(|p| p.has_things())
    }
}

fn files(mods: Vec<JavaMod>, wanted: impl Fn(&JavaMod) -> bool) -> Vec<PathBuf> {
    let mods = mods.into_iter().filter(|m| m.on && wanted(m));
    mods.filter_map(|m| std::path::absolute(m.file).ok()).collect()
}

/// The files of the mods that run in own worlds, and their loader.
pub fn running(folder: &Path, loaders: &[Loader]) -> (Loader, Vec<PathBuf>) {
    let mods = list(folder, loaders);
    (home(&mods, loaders), files(mods, JavaMod::runs_in_worlds))
}

/// The files of the mods for Minecraft's clients next to Frost, for each loader. None if no mod has anything to do there.
pub fn for_guests(folder: &Path, loaders: &[Loader]) -> Vec<(Loader, Vec<PathBuf>)> {
    let mods = list(folder, loaders);
    let on = |loader| mods.iter().any(|m: &JavaMod| m.on && m.loader == Some(loader) && m.runs != Runs::Unknown);
    let quilt = on(Loader::Quilt);
    let of = |loader: Loader| {
        // Quilt runs those for Fabric as well, and its mods may need them.
        let takes = |l| l == Some(loader) || quilt && loader == Loader::Quilt && l == Some(Loader::Fabric);
        let own: Vec<_> = mods.iter().filter(|m| takes(m.loader)).cloned().collect();
        let shows = own.iter().any(|m| m.on && matches!(m.runs, Runs::InClient | Runs::Everywhere));
        shows.then(|| (loader, files(own, |m| !matches!(m.runs, Runs::Nowhere | Runs::Unknown))))
    };
    loaders.iter().filter(|l| !(quilt && **l == Loader::Fabric)).filter_map(|l| of(*l)).collect()
}

/// Names of the mods that run and bring blocks or items.
pub fn with_things(folder: &Path, loaders: &[Loader]) -> Vec<String> {
    list(folder, loaders).into_iter().filter(|m| m.runs_in_worlds() && m.has_things()).map(|m| m.name).collect()
}

/// In the form of Fabric's `addMods`.
pub fn as_list(mods: &[PathBuf]) -> String {
    mods.iter().filter_map(|m| m.to_str()).collect::<Vec<_>>().join("\n")
}

fn read(file: PathBuf, loaders: &[Loader]) -> JavaMod {
    let name = file_name(&file);
    let on = !name.ends_with(OFF);
    let facts = frost_resolver::read_file(&file, Loader::Fabric).and_then(|facts| {
        // A jar for several loaders describes itself to each of them.
        let own = loaders.iter().chain(&facts.loaders).find(|l| facts.loaders.contains(l)).copied().unwrap_or(Loader::Fabric);
        if own == Loader::Fabric { Ok((own, facts)) } else { Ok((own, frost_resolver::read_file(&file, own)?)) }
    });
    let (loader, facts) = match facts {
        Ok(facts) => facts,
        Err(note) => {
            return JavaMod {
                file,
                loader: None,
                name,
                version: String::new(),
                about: String::new(),
                runs: Runs::Unknown,
                rests: None,
                on,
                status: Status::Incompatible,
                note,
                problem: None,
                facts: None,
            };
        }
    };
    let (status, note) = status(&facts, &place(loader));
    let there = loaders.contains(&loader);
    let note = if there { note } else { format!("It needs {}, which is not there.", loader.label()) };
    JavaMod {
        name: facts.name.clone(),
        version: facts.version.clone(),
        about: facts.about.clone(),
        runs: match facts.backend() {
            _ if !there => Runs::Unknown,
            Backend::NotNeeded => Runs::Nowhere,
            Backend::Client => Runs::InClient,
            Backend::WorldsAndClient => Runs::Everywhere,
            Backend::Worlds => Runs::InWorlds,
        },
        rests: None,
        on,
        file,
        loader: Some(loader),
        status,
        note,
        problem: None,
        facts: Some(facts),
    }
}

/// Shows the folder, so that the player can put mods into it.
pub fn open_folder(folder: &Path) -> Result<(), String> {
    let folder = folder.join(FOLDER);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    crate::system::open_folder(&folder)
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Write;

    use super::*;

    #[test]
    fn mods_say_what_they_are() {
        let folder = std::env::temp_dir().join(format!("frost-java-mods-{}", std::process::id()));
        std::fs::create_dir_all(folder.join(FOLDER)).unwrap();
        let jar = |file: &str, inside: &str, text: &str| {
            let mut zip = zip::ZipWriter::new(File::create(folder.join(FOLDER).join(file)).unwrap());
            zip.start_file(inside, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
            zip.finish().unwrap();
        };
        jar(
            "a.jar",
            "fabric.mod.json",
            "{\"id\": \"a\", \"name\": \"Fast\", \"version\": \"1.2\", \"description\": \"two\nlines\"}",
        );
        jar("b.jar", "fabric.mod.json", r#"{"id": "sodium", "environment": "client"}"#);
        jar("e.jar", "fabric.mod.json", r#"{"id": "map", "environment": "client"}"#);
        jar("f.jar", "fabric.mod.json", r#"{"id": "more", "depends": {"lib": "*"}, "entrypoints": {"client": ["a.B"]}}"#);
        jar("c.jar", "META-INF/mods.toml", "");
        std::fs::write(folder.join(FOLDER).join("d.jar"), "broken").unwrap();
        let found = list(&folder, &[Loader::Fabric]);
        let short: Vec<_> = found.iter().map(|m| (m.name.as_str(), m.runs, m.on)).collect();
        let unknown = Runs::Unknown;
        assert_eq!(
            short,
            [
                ("c.jar", unknown, true),
                ("d.jar", unknown, true),
                ("Fast", Runs::InWorlds, true),
                ("map", Runs::InClient, true),
                ("more", Runs::Everywhere, true),
                ("sodium", Runs::Nowhere, true)
            ]
        );
        assert_eq!(found[4].problem.as_ref().unwrap().missing.as_deref(), Some("lib"));
        assert_eq!((found[3].status, found[5].status), (Status::Untested, Status::Incompatible));
        let names = |files: Vec<PathBuf>| files.iter().map(|f| file_name(f)).collect::<Vec<_>>();
        assert_eq!(names(running(&folder, &[Loader::Fabric]).1), ["a.jar", "f.jar"]);
        let guests =
            |loaders: &[Loader]| for_guests(&folder, loaders).into_iter().map(|(l, files)| (l, names(files))).collect::<Vec<_>>();
        assert_eq!(guests(&[Loader::Fabric])[0].1, ["a.jar", "e.jar", "f.jar"]);
        // Each loader has its own mods. Without NeoForge there, its mod says what it needs.
        jar("g.jar", "META-INF/neoforge.mods.toml", "modLoader = 'javafml'\n[[mods]]\nmodId = 'g'\ndisplayName = 'neo'");
        let neo = |loaders: &[Loader]| list(&folder, loaders).into_iter().find(|m| m.name == "neo").unwrap();
        assert_eq!((neo(&[Loader::Fabric]).runs, neo(&[Loader::Fabric]).loader), (Runs::Unknown, Some(Loader::NeoForge)));
        let both = [Loader::Fabric, Loader::NeoForge];
        assert_eq!((neo(&both).runs, neo(&both).problem), (Runs::InClient, None));
        assert_eq!(guests(&both)[1], (Loader::NeoForge, vec!["g.jar".to_owned()]));
        // Worlds run with NeoForge if only its mods bring something.
        assert_eq!(running(&folder, &both).0, Loader::Fabric);
        jar("h.jar", "META-INF/neoforge.mods.toml", "modLoader = 'javafml'\n[[mods]]\nmodId = 'h'\ndisplayName = 'hats'");
        let mut zip =
            zip::ZipWriter::new_append(File::options().read(true).write(true).open(folder.join(FOLDER).join("h.jar")).unwrap())
                .unwrap();
        zip.start_file("assets/h/blockstates/hat.json", zip::write::SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();
        let (loader, files) = running(&folder, &both);
        assert_eq!((loader, names(files)), (Loader::NeoForge, vec!["h.jar".to_owned(), "g.jar".to_owned()]));
        assert_eq!(with_things(&folder, &both), ["hats"]);
        let fast = list(&folder, &both).into_iter().find(|m| m.name == "Fast").unwrap();
        assert_eq!((fast.rests, neo(&both).rests), (Some(Loader::NeoForge), None));
        std::fs::remove_file(folder.join(FOLDER).join("h.jar")).unwrap();
        std::fs::remove_file(folder.join(FOLDER).join("g.jar")).unwrap();
        // Without them there is no need for a guest.
        let off = |name: &str| {
            let file = folder.join(FOLDER).join(name);
            std::fs::rename(&file, file.with_extension("jar.disabled")).unwrap();
        };
        off("e.jar");
        off("f.jar");
        assert_eq!(guests(&[Loader::Fabric]), []);
        assert_eq!((found[2].version.as_str(), found[2].about.as_str()), ("1.2", "two lines"));
        off("a.jar");
        assert_eq!((list(&folder, &[Loader::Fabric])[2].name.as_str(), list(&folder, &[Loader::Fabric])[2].on), ("Fast", false));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
