//! What there is in the game: blocks, items, pictures and words. From the player's Minecraft, and from the mods of a world.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::SystemTime;

use frost_assets::{ColorMaps, Models, Pack, Sprites};
use frost_render::{Look, Shading};
use frost_resolver::Loader;
use frost_shaders::ShaderPack;
use frost_world::BlockTable;

use crate::art::Art;
use crate::facts::{self, Facts};
use crate::files::Unifont;
use crate::guest;
use crate::java_mods;
use crate::loaders::Start;
use crate::text::Words;
use crate::worlds::Tools;

pub struct Contents {
    pub look: Arc<Look>,
    pub art: Art,
    pub facts: Facts,
    pub words: Words,
    pub colors: ColorMaps,
}

impl Contents {
    /// `data` is a folder written by FrostPrepare.
    /// Of `packs` the last one counts most. One that cannot be read is left out.
    pub fn load(
        jar: &Path,
        mods: &[PathBuf],
        packs: &[PathBuf],
        data: &Path,
        letters: &Rc<Unifont>,
        language: &str,
        shaders: Option<&ShaderPack>,
    ) -> Result<(Self, Sprites), String> {
        // Before they are read for the first time there is enough for Frost's pages.
        let (table, facts) = if data.exists() {
            (BlockTable::parse(&facts::read(&data.join("blocks.json"))?)?, Facts::load(data)?)
        } else {
            Default::default()
        };
        let mut pack = Pack::open(jar, mods)?;
        for error in packs.iter().filter_map(|p| pack.put_on(p).err()) {
            eprintln!("resource pack left out: {error}");
        }
        let (models, sprites) = Models::load(&mut pack, &table);
        let colors = ColorMaps::load(&mut pack);
        let shading = shaders.map(|s| Shading::new(s, &table, sprites.size, sprites.layers.len()));
        let look = Arc::new(Look { table, models, shading });
        let mut art = Art::new(pack, data, &look, letters)?;
        let words = Words::load(&mut art, letters, language);
        Ok((Self { look, art, facts, words, colors }, sprites))
    }
}

/// Reads the facts of blocks and items out of Minecraft and the mods.
pub const READER: &str = include_str!("../../prepare/FrostPrepare.java");
const MODS_READER: &str = include_str!("../../prepare/FrostPrepareMods.java");
const FOLDER: &str = "prepared";
/// Sets of mods whose facts are kept, about 9 MB each.
const KEPT: usize = 4;

/// Where the facts of Minecraft alone are, apart from those with mods.
pub fn plain_facts(folder: &Path, jar: &Path) -> PathBuf {
    folder.join("minecraft").join(format!("{:016x}", fingerprint(&[jar.to_owned()])))
}

/// Changes with every one of the files.
fn fingerprint(files: &[PathBuf]) -> u64 {
    let mut hash = DefaultHasher::new();
    (&frost_net::version().name, READER, MODS_READER).hash(&mut hash);
    for file in files {
        let about = file.metadata().ok();
        (file, about.as_ref().map(|a| a.len()), about.and_then(|a| a.modified().ok())).hash(&mut hash);
    }
    hash.finish()
}

/// Mods that bring blocks or items, together with all others that are on. Without mods it is Minecraft alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub loader: Loader,
    pub mods: Vec<PathBuf>,
    /// Where the facts are, once they have been read.
    pub data: PathBuf,
}

impl Set {
    /// Of the mods that are on. None if Minecraft's own blocks and items are all there is.
    pub fn find(folder: &Path, tools: &Tools) -> Option<Self> {
        let (loader, mods) = java_mods::running(folder, &tools.kinds());
        // NeoForge and Forge bring things of their own.
        if mods.is_empty() || loader == Loader::Fabric && java_mods::with_things(folder, &tools.kinds()).is_empty() {
            return None;
        }
        // The loader's version counts too.
        let own = tools.start_of(loader).and_then(Start::data);
        let print = fingerprint(&own.into_iter().chain(mods.iter().cloned()).collect::<Vec<_>>());
        Some(Self { loader, mods, data: folder.join(FOLDER).join(format!("{print:016x}")) })
    }

    pub fn is_read(&self) -> bool {
        self.data.exists()
    }

    /// Reads the facts, which takes about half a minute.
    pub fn read(&self, tools: &Tools) -> Receiver<Result<(), String>> {
        let (sender, answer) = channel();
        let (set, tools) = (self.clone(), tools.clone());
        std::thread::spawn(move || drop(sender.send(set.run(&tools))));
        answer
    }

    fn run(&self, tools: &Tools) -> Result<(), String> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        // Complete or not there: it gets its name at the end.
        let part = self.data.with_extension(format!("{now}.part"));
        let failed = |e: std::io::Error| format!("{}: {e}", part.display());
        std::fs::create_dir_all(part.join("out")).map_err(failed)?;
        std::fs::write(part.join("FrostPrepare.java"), READER).map_err(failed)?;
        std::fs::write(part.join("FrostPrepareMods.java"), MODS_READER).map_err(failed)?;
        std::fs::write(part.join("mods.txt"), java_mods::as_list(&self.mods)).map_err(failed)?;
        let log = std::fs::File::create(part.join("log.txt")).map_err(failed)?;
        let mut command = if self.loader == Loader::Fabric {
            let mut command = Command::new(&tools.java);
            let modded = !self.mods.is_empty();
            command
                .args(["-Xmx2G", "--enable-native-access=ALL-UNNAMED", "-Dfabric.addMods=@mods.txt", "-cp"])
                .arg(tools.class_path(modded.then_some(Loader::Fabric))?)
                .args(modded.then_some("FrostPrepareMods.java"))
                .args(["FrostPrepare.java", "out"])
                .current_dir(&part);
            command
        } else {
            // They only load mods in a whole client.
            let own = tools.start_of(self.loader).and_then(Start::data);
            let jars = std::env::join_paths(own.iter().chain(&self.mods)).map_err(|e| e.to_string())?;
            let facts = ["-Dfrost.facts=out".to_owned(), format!("-Dfrost.jars={}", jars.to_string_lossy())];
            guest::command(tools, (self.loader, &self.mods), &facts, &part, "Frost", [640, 360])?
        };
        command.stdin(Stdio::null()).stdout(log.try_clone().map_err(failed)?).stderr(log);
        crate::system::hide_window(&mut command, false);
        let status = command.status().map_err(|e| format!("Java did not start ({}): {e}", tools.java.display()))?;
        // It holds the log open, which would keep the folder.
        drop(command);
        if !status.success() {
            let reason = std::fs::read_to_string(part.join("error.txt")).unwrap_or_else(|_| "Java gave no reason.".into());
            return Err(format!("{reason} More is in {}.", part.join("log.txt").display()));
        }
        std::fs::rename(part.join("out"), &self.data).map_err(failed)?;
        let _ = std::fs::remove_dir_all(&part);
        self.tidy();
        Ok(())
    }

    /// Removes the facts of sets that were read long ago. They can be read again.
    fn tidy(&self) {
        let entries = self.data.parent().and_then(|f| std::fs::read_dir(f).ok()).into_iter().flatten().flatten();
        let mut others: Vec<_> = entries.map(|e| e.path()).filter(|p| *p != self.data).collect();
        others.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
        others.iter().skip(KEPT - 1).for_each(|p| drop(std::fs::remove_dir_all(p)));
    }
}
