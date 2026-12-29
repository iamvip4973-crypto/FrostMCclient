//! Worlds on this computer. Minecraft's own server runs them, from the player's own files, and Frost joins it.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use flate2::read::GzDecoder;
use frost_net::Nbt;
use frost_resolver::Loader;
use frost_server::play::{self, Server};
use serde::{Deserialize, Serialize};

use crate::guest;
use crate::java_mods;
use crate::loaders::{self, Start};
use crate::settings::{self, Kind, Settings};

/// Kept in the folder of each world, because Minecraft's server does not note it.
const OWN: &str = "frost.json";
/// Where the server runs, next to the folder with the worlds.
const SERVER: &str = "singleplayer";
const WORLDS: &str = "worlds";
/// Ends the server when Frost ends, however that happens.
const KEEPER: &str = include_str!("../../solo/FrostServer.java");

/// What a new world is asked for: name, explanation, kind and the usual value.
pub const QUESTIONS: [(&str, &str, Kind, f32); 7] = [
    ("Game mode", "", Kind::Pick(&["Survival", "Creative", "Adventure", "Hardcore"]), 0.0),
    ("Difficulty", "", Kind::Pick(&["Peaceful", "Easy", "Normal", "Hard"]), 2.0),
    ("World type", "", Kind::Pick(&["Normal", "Flat", "Large biomes", "Amplified"]), 0.0),
    ("Structures", "Villages, strongholds and others.", Kind::Switch, 1.0),
    ("Bonus chest", "A chest with first tools near the start.", Kind::Switch, 0.0),
    ("Commands", "Lets you use commands such as /gamemode.", Kind::Switch, 0.0),
    ("Run by", ENGINE, Kind::Pick(&["Minecraft", "Frost (early)"]), 0.0),
];
/// Places of questions.
pub const COMMANDS: usize = 5;
pub const OURS: usize = 6;
const ENGINE: &str = "Frost's server is lighter, but has no Nether and no End yet.";

#[derive(Clone, Debug, PartialEq)]
pub struct World {
    /// Also the name of its folder.
    pub name: String,
    /// Survival, creative, adventure or spectator.
    pub mode: usize,
    pub hardcore: bool,
    pub difficulty: String,
    pub commands: bool,
    /// Mods whose blocks and items may be in it.
    pub mods: Vec<String>,
    pub version: String,
    /// Milliseconds since 1970.
    pub played: i64,
    /// Number of the form in which it is saved.
    data_version: i64,
    /// Run by Frost's own server, not by Minecraft's.
    pub ours: bool,
    /// The mode was changed on Frost's page, so the player gets it when the world opens.
    new_mode: bool,
}

/// Only for the first start of a world.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Birth {
    pub seed: String,
    pub kind: usize,
    pub structures: bool,
    pub bonus_chest: bool,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Own {
    ours: bool,
    commands: bool,
    mods: Vec<String>,
    /// Changed on Frost's page. The world itself knows it once it has been opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    difficulty: Option<String>,
}

const MODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];

impl World {
    /// From the answers to [`QUESTIONS`].
    pub fn new(folder: &Path, name: &str, seed: &str, answers: [f32; QUESTIONS.len()]) -> (Self, Birth) {
        let [mode, difficulty, kind, structures, bonus, commands, ours] = answers;
        let ours = ours > 0.5;
        let hardcore = mode as usize == 3;
        let world = Self {
            name: free_name(&folder.join(WORLDS), name),
            mode: if hardcore { 0 } else { mode as usize },
            hardcore,
            difficulty: DIFFICULTIES[if hardcore { 3 } else { (difficulty as usize).min(3) }].into(),
            commands: commands > 0.5 && !hardcore,
            mods: Vec::new(),
            version: String::new(),
            played: 0,
            data_version: frost_net::version().data,
            ours,
            new_mode: false,
        };
        let seed = seed.trim().to_owned();
        (world, Birth { seed, kind: kind as usize, structures: structures > 0.5, bonus_chest: bonus > 0.5 })
    }

    fn read(folder: &Path) -> Option<Self> {
        let level = level(folder)?;
        let data = level.get("Data")?;
        let int = |key: &str| data.get(key).and_then(Nbt::int);
        let hard = data.get("difficulty_settings");
        let difficulty = hard.and_then(|d| d.get("difficulty")).and_then(Nbt::str).unwrap_or("normal");
        let hardcore = hard.and_then(|d| d.get("hardcore")).and_then(Nbt::int) == Some(1);
        let own = folder.join(OWN).exists().then(|| settings::load::<Own>(folder, OWN));
        let difficulty = own.as_ref().and_then(|o| o.difficulty.as_deref()).unwrap_or(difficulty);
        let new_mode = own.as_ref().and_then(|o| o.mode).filter(|m| *m < 4);
        let mode = || int("GameType").and_then(|m| usize::try_from(m).ok()).filter(|m| *m < 4);
        Some(Self {
            name: folder.file_name()?.to_str()?.to_owned(),
            mode: new_mode.or_else(mode).unwrap_or(0),
            hardcore,
            difficulty: if DIFFICULTIES.contains(&difficulty) { difficulty } else { "normal" }.to_owned(),
            commands: own.as_ref().map_or_else(|| int("allowCommands") == Some(1), |o| o.commands),
            ours: own.as_ref().is_some_and(|o| o.ours),
            mods: own.map(|o| o.mods).unwrap_or_default(),
            version: data.get("Version").and_then(|v| v.get("Name")).and_then(Nbt::str).unwrap_or_default().to_owned(),
            played: int("LastPlayed").unwrap_or(0),
            data_version: int("DataVersion").unwrap_or(0),
            new_mode: new_mode.is_some(),
        })
    }

    /// The answers to [`QUESTIONS`] that fit to it. Those that only matter at its birth do not.
    pub fn answers(&self) -> [f32; QUESTIONS.len()] {
        let difficulty = DIFFICULTIES.iter().position(|d| *d == self.difficulty).unwrap_or(2);
        let yes = |v: bool| f32::from(u8::from(v));
        [self.mode as f32, difficulty as f32, 0.0, 0.0, 0.0, yes(self.commands), yes(self.ours)]
    }

    /// Another name, and other answers to [`QUESTIONS`]. Hardcore worlds stay as they are.
    pub fn change(&self, folder: &Path, name: &str, answers: [f32; QUESTIONS.len()]) -> Result<(), String> {
        let worlds = folder.join(WORLDS);
        let mut place = worlds.join(&self.name);
        if name != self.name && !name.trim().is_empty() {
            let new = worlds.join(free_name(&worlds, name));
            std::fs::rename(&place, &new).map_err(|e| format!("The world could not be renamed: {e}"))?;
            place = new;
        }
        if self.hardcore {
            return Ok(());
        }
        let mode = answers[0] as usize;
        let own = Own {
            ours: self.ours,
            commands: answers[5] > 0.5,
            mods: self.mods.clone(),
            mode: (self.new_mode || mode != self.mode).then_some(mode),
            difficulty: Some(DIFFICULTIES[(answers[1] as usize).min(3)].to_owned()),
        };
        settings::save(&place, OWN, &own)
    }

    /// Whether this version of Minecraft can open it.
    pub fn is_too_new(&self) -> bool {
        // Frost's own server speaks only the newest version.
        self.data_version > frost_net::version().data || (self.ours && frost_net::before(frost_net::V26_4_1))
    }

    pub fn about(&self) -> String {
        let mode = if self.hardcore { "Hardcore" } else { ["Survival", "Creative", "Adventure", "Spectator"][self.mode] };
        let commands = if self.commands { ", commands" } else { "" };
        if self.ours {
            return format!("{mode}, run by Frost{commands}");
        }
        format!("{mode}, {}{commands}", self.difficulty)
    }
}

fn level(folder: &Path) -> Option<Nbt> {
    let file = GzDecoder::new(File::open(folder.join("level.dat")).ok()?);
    let mut bytes = Vec::new();
    file.take(64 << 20).read_to_end(&mut bytes).ok()?;
    Nbt::read_file(&bytes).ok()
}

/// All worlds, the last one played first.
pub fn list(folder: &Path) -> Vec<World> {
    found(&[folder.join(WORLDS)]).into_iter().map(|w| w.1).collect()
}

/// The worlds in these folders with their places, the last one played first.
pub fn found(folders: &[PathBuf]) -> Vec<(PathBuf, World)> {
    let entries = folders.iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten().map(|e| e.path());
    let mut worlds: Vec<_> = entries.filter_map(|p| World::read(&p).map(|w| (p, w))).collect();
    worlds.sort_by_key(|w| std::cmp::Reverse(w.1.played));
    worlds
}

/// A world on its way from Minecraft's folder to Frost's.
pub struct Copying {
    /// Bytes that are done, and all of them.
    progress: Arc<[AtomicU64; 2]>,
    /// The player does not want it any more. It ends after the file it is at.
    pub stop: Arc<AtomicBool>,
    pub result: Receiver<Result<(), String>>,
}

impl Copying {
    pub fn percent(&self) -> u64 {
        let [done, all] = [0, 1].map(|i| self.progress[i].load(Ordering::Relaxed));
        done * 100 / all.max(1)
    }
}

/// Copies a world of Minecraft. The original is only read, so nothing can happen to it.
pub fn copy(from: PathBuf, folder: &Path, name: &str) -> Copying {
    let progress = Arc::new([AtomicU64::new(0), AtomicU64::new(0)]);
    let (sender, result) = channel();
    let (worlds, half, name, seen) = (folder.join(WORLDS), folder.join("copying"), name.to_owned(), Arc::clone(&progress));
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    std::thread::spawn(move || {
        let made = copy_all(&from, &half, &seen, &stopped).and_then(|()| {
            std::fs::create_dir_all(&worlds)?;
            // Only now, so that half a world is never on the list.
            std::fs::rename(&half, worlds.join(free_name(&worlds, &name)))
        });
        if made.is_err() {
            let _ = std::fs::remove_dir_all(&half);
        }
        let _ = sender.send(made.map_err(|e| format!("The world could not be copied: {e}")));
    });
    Copying { progress, stop, result }
}

fn copy_all(from: &Path, to: &Path, progress: &[AtomicU64; 2], stop: &AtomicBool) -> std::io::Result<()> {
    // Minecraft holds this file as long as it plays the world.
    let lock = File::options().read(true).write(true).open(from.join("session.lock"));
    if lock.as_ref().is_ok_and(|l| matches!(l.try_lock(), Err(TryLockError::WouldBlock))) {
        return Err(std::io::Error::other("Minecraft is playing it. Leave the world there first."));
    }
    if to.exists() {
        // From a copy that was cut off.
        std::fs::remove_dir_all(to)?;
    }
    let (mut files, mut open) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(folder) = open.pop() {
        std::fs::create_dir_all(to.join(&folder))?;
        for entry in std::fs::read_dir(from.join(&folder))? {
            let entry = entry?;
            let (kind, path) = (entry.file_type()?, folder.join(entry.file_name()));
            if kind.is_dir() {
                open.push(path);
            } else if kind.is_file() && path != Path::new("session.lock") {
                progress[1].fetch_add(entry.metadata()?.len(), Ordering::Relaxed);
                files.push(path);
            }
        }
    }
    for file in files {
        if stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("It was stopped."));
        }
        progress[0].fetch_add(std::fs::copy(from.join(&file), to.join(&file))?, Ordering::Relaxed);
    }
    if let Some(player) = level(from).as_ref().and_then(owner) {
        std::fs::write(to.join("player.txt"), player)?;
    }
    Ok(())
}

/// The id of the player whose world it is. Until 26.1 the whole player was in this file.
fn owner(level: &Nbt) -> Option<String> {
    let data = level.get("Data")?;
    let id = data.get("singleplayer_uuid").or_else(|| data.get("Player")?.get("UUID"))?;
    if let Some(text) = id.str() {
        // It becomes the name of a file.
        return (text.len() == 36 && text.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).then(|| text.to_owned());
    }
    let Nbt::Ints(words) = id else { return None };
    let hex: String = words.iter().map(|w| format!("{w:08x}")).collect();
    (hex.len() == 32).then(|| format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]))
}

/// To the recycle bin, where there is one.
pub fn remove(folder: &Path, world: &World) -> Result<(), String> {
    crate::system::discard(&folder.join(WORLDS).join(&world.name))
}

/// A name that Windows takes for a folder and that no world has.
fn free_name(worlds: &Path, wanted: &str) -> String {
    let name: String = wanted.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |stem: &str| stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"));
    let name = match name {
        "" => "New world".to_owned(),
        _ if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered(&stem) => format!("_{name}"),
        _ => name.to_owned(),
    };
    let names = std::iter::once(name.clone()).chain((2..).map(|i| format!("{name} ({i})")));
    names.into_iter().find(|n| !worlds.join(n).exists()).unwrap_or(name)
}

/// What is needed from the player's computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tools {
    pub java: PathBuf,
    /// Minecraft and its libraries.
    pub jars: Vec<PathBuf>,
    /// Empty if Java mods cannot run.
    pub loaders: Vec<Start>,
    /// What each Java program may use at most, in megabytes.
    pub memory: u32,
}

fn jars(folder: Option<&Path>) -> Vec<PathBuf> {
    let mut jars = Vec::new();
    let mut open: Vec<PathBuf> = folder.map(Path::to_owned).into_iter().collect();
    while let Some(folder) = open.pop() {
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                open.push(path);
            } else if path.extension().is_some_and(|e| e == "jar") {
                jars.push(path);
            }
        }
    }
    jars
}

impl Tools {
    pub fn find(java: Option<PathBuf>, jar: &Path, libraries: Option<&Path>, fabric: Option<&Path>) -> Self {
        let mut all = vec![jar.to_owned()];
        all.extend(jars(libraries));
        Self {
            java: java.unwrap_or_else(|| "java".into()),
            jars: all,
            loaders: fabric.map(|f| Start::fabric(jars(Some(f)))).into_iter().collect(),
            memory: 2048,
        }
    }

    pub fn start_of(&self, loader: Loader) -> Option<&Start> {
        self.loaders.iter().find(|s| s.loader == loader)
    }

    /// Which loaders there are, in the order in which a mod for several of them gets one.
    pub fn kinds(&self) -> Vec<Loader> {
        let all = [Loader::Fabric, Loader::NeoForge, Loader::Forge, Loader::Quilt];
        all.into_iter().filter(|l| self.start_of(*l).is_some()).collect()
    }

    pub fn class_path(&self, loader: Option<Loader>) -> Result<OsString, String> {
        let own = loader.and_then(|l| self.start_of(l)).map_or(&[][..], |s| &s.jars);
        let jars = loaders::class_path(own, &self.jars);
        let jars = jars.into_iter().map(|j| std::path::absolute(&j).unwrap_or(j));
        std::env::join_paths(jars).map_err(|e| e.to_string())
    }
}

/// Whether the player has agreed to Minecraft's licence, in the form that the server wants.
pub fn has_agreed(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join(SERVER).join("eula.txt")).is_ok_and(|t| t.lines().any(|l| l.trim() == "eula=true"))
}

pub fn agree(folder: &Path) -> Result<(), String> {
    let folder = folder.join(SERVER);
    let write = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join("eula.txt"), "eula=true\n"));
    write.map_err(|e| format!("{}: {e}", folder.display()))
}

pub enum News {
    /// What it is doing.
    Says(String),
    Ready,
    /// It was asked too early whether it is ready. Minecraft 26.1 fails then.
    Early,
    /// It has ended. With a reason if that was not planned.
    Over(Option<String>),
}

/// Java grows as far as it may before it looks for what is no longer needed. For one player's world less does as well,
/// and most of what Frost takes from the computer is this. Measured in FROST_BENCHMARKS.md.
const THRIFTY: [&str; 8] = [
    "-XX:+IgnoreUnrecognizedVMOptions",
    "-XX:+UseCompactObjectHeaders",
    "-XX:GCTimeRatio=9",
    "-XX:ParallelGCThreads=2",
    "-XX:ConcGCThreads=1",
    "-XX:MinHeapFreeRatio=10",
    "-XX:MaxHeapFreeRatio=30",
    "-XX:G1PeriodicGCInterval=30000",
];

/// Megabytes that a world without mods needs at a render distance, with much to spare: 12 chunks hold about 350 after
/// cleaning up. With a higher limit Java cleans up later, not faster. The player's own limit counts too.
fn room(distance: u8, most: u32) -> u32 {
    most.min(640 + u32::from(distance).pow(2) * 5 / 2)
}

/// A server. It saves and ends when this is dropped.
pub struct Local {
    /// Megabytes that it may use.
    room: u32,
    /// The loader of its mods, if there are any.
    pub loader: Option<Loader>,
    /// What it plays. Before the player has chosen, it only gets ready.
    pub world: Option<String>,
    pub port: u16,
    /// Commands are off, and could be switched on.
    pub locked: bool,
    /// It has been told to stop.
    pub leaving: bool,
    engine: Engine,
}

enum Engine {
    Java {
        news: Receiver<News>,
        orders: ChildStdin,
        /// Number of the Java program.
        process: u32,
    },
    Ours(Server),
}

impl Local {
    /// Starts what does not depend on the world.
    pub fn start(tools: &Tools, folder: &Path, distance: u8) -> Result<Self, String> {
        if tools.jars.len() < 2 {
            return Err("Worlds need Minecraft's libraries. Start Minecraft once with its launcher.".into());
        }
        let place = folder.join(SERVER);
        let failed = |e: std::io::Error| format!("{}: {e}", place.display());
        std::fs::create_dir_all(&place).map_err(failed)?;
        std::fs::write(place.join("FrostServer.java"), KEEPER).map_err(failed)?;
        let errors = File::create(place.join("errors.txt")).map_err(failed)?;
        let (loader, mods) = java_mods::running(folder, &tools.kinds());
        let loader = (!mods.is_empty()).then_some(loader);
        // FrostServer.java starts Fabric if it is there. Its own folder for mods stays empty, because Fabric gets a list.
        std::fs::write(place.join("mods.txt"), java_mods::as_list(&mods)).map_err(failed)?;
        let start = loader.filter(|l| *l != Loader::Fabric).and_then(|l| tools.start_of(l)).cloned();
        guest::gather(if start.is_some() { &mods } else { &[] }, &place.join("mods")).map_err(failed)?;
        let start = start.map(|s| s.for_worlds(folder)).transpose().map_err(|e| e.to_string())?;
        if start.is_some() {
            guest::configure(&place).map_err(failed)?;
        }

        let room = if mods.is_empty() { room(distance, tools.memory) } else { tools.memory };
        let mut command = Command::new(&tools.java);
        command
            .arg(format!("-Xmx{room}M"))
            .args(THRIFTY)
            .args(["--enable-native-access=ALL-UNNAMED", "-Dfabric.addMods=@mods.txt"])
            .args(start.iter().flat_map(|s| &s.jvm))
            .arg("-cp")
            .arg(tools.class_path(loader)?)
            .arg("FrostServer.java")
            .args(start.iter().flat_map(|s| std::iter::once(&s.main).chain(&s.game)));
        command.current_dir(&place).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(errors);
        // It has a twentieth of a second for each step, a frame only a few thousandths.
        crate::system::hide_window(&mut command, true);
        let mut child = command.spawn().map_err(|e| format!("Java did not start ({}): {e}", tools.java.display()))?;
        let (Some(orders), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("Java did not start".into());
        };
        let (process, (sender, news)) = (child.id(), channel());
        std::thread::spawn(move || {
            let mut last = VecDeque::new();
            for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line).trim_end().to_owned();
                if let Some(news) = understood(&line) {
                    // Nobody listens any more once the player has gone on.
                    let _ = sender.send(news);
                }
                last.push_back(line);
                if last.len() > 200 {
                    last.pop_front();
                }
            }
            let good = child.wait().is_ok_and(|s| s.success());
            let _ = sender.send(News::Over((!good).then(|| reason(last.make_contiguous(), &place.join("errors.txt")))));
        });
        Ok(Self {
            room,
            loader,
            world: None,
            port: 0,
            locked: false,
            leaving: false,
            engine: Engine::Java { news, orders, process },
        })
    }

    /// Runs a world without Java. `facts` are Minecraft's client and the folder with what was read from it.
    pub fn ours(
        facts: &[PathBuf; 2],
        folder: &Path,
        world: &World,
        birth: Option<&Birth>,
        settings: &Settings,
    ) -> Result<Self, String> {
        let place = folder.join(WORLDS).join(&world.name);
        settings::save(&place, OWN, &Own { ours: true, commands: world.commands, ..Own::default() })?;
        let server = Server::start(play::Options {
            jar: facts[0].clone(),
            data: facts[1].clone(),
            world: place,
            player: settings.player.clone(),
            seed: play::seed(birth.map_or("", |b| &b.seed)),
            buildings: birth.is_none_or(|b| b.structures),
            mode: world.mode as u8,
            difficulty: DIFFICULTIES.iter().position(|d| *d == world.difficulty).unwrap_or(2) as u8,
            hardcore: world.hardcore,
            commands: world.commands,
            distance: settings.view_distance,
            begin: crate::system::go_last,
        });
        let locked = !world.commands && !world.hardcore;
        Ok(Self {
            room: 0,
            loader: None,
            world: Some(world.name.clone()),
            port: 0,
            locked,
            leaving: false,
            engine: Engine::Ours(server),
        })
    }

    pub fn process(&self) -> Option<u32> {
        if let Engine::Java { process, .. } = self.engine { Some(process) } else { None }
    }

    /// The next thing that it says.
    pub fn hear(&mut self) -> Option<News> {
        match &self.engine {
            Engine::Java { news, .. } => match news.try_recv().ok()? {
                News::Early => {
                    self.order("list");
                    None
                }
                news => Some(news),
            },
            Engine::Ours(server) => match server.news.try_recv() {
                Ok(play::News::Ready(port)) => {
                    self.port = port;
                    Some(News::Ready)
                }
                Ok(play::News::Over(reason)) => Some(News::Over(reason)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(News::Over(Some("Frost's server has stopped because of an error.".into())))
                }
            },
        }
    }

    /// Whether it has enough memory, if the render distance was changed since it started.
    pub fn suits(&self, distance: u8, tools: &Tools) -> bool {
        self.room >= room(distance, tools.memory)
    }

    /// Opens a world, or makes it with `birth`.
    pub fn open(&mut self, folder: &Path, world: &World, birth: Option<&Birth>, settings: &Settings) -> Result<(), String> {
        let (place, player) = (folder.join(SERVER), &settings.player);
        settings::save(
            &folder.join(WORLDS).join(&world.name),
            OWN,
            &Own { commands: world.commands, mods: world.mods.clone(), ..Own::default() },
        )?;
        let failed = |e: std::io::Error| format!("{}: {e}", place.display());
        std::fs::write(place.join("server.properties"), properties(world, birth, settings.view_distance)).map_err(failed)?;
        // Free at this moment. Nobody else is likely to take it in the next seconds.
        self.port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(failed)?.port();
        self.world = Some(world.name.clone());
        self.locked = !world.commands && !world.hardcore;
        let bonus = if birth.is_some_and(|b| b.bonus_chest) { "\t--bonusChest" } else { "" };
        // The first two are for FrostServer.java.
        self.order(&format!(
            "{player}\t{}\t--nogui\t--universe\t../{WORLDS}\t--world\t{}\t--port\t{}{bonus}",
            world.commands, world.name, self.port
        ));
        // It answers once it runs. "Done" comes a little earlier, when Fabric API still turns players away.
        self.order("list");
        Ok(())
    }

    /// A command as from the server's console.
    pub fn order(&mut self, text: &str) {
        match &mut self.engine {
            // If it has ended, the news say so.
            Engine::Java { orders, .. } => drop(writeln!(orders, "{text}").and_then(|()| orders.flush())),
            Engine::Ours(server) => server.order(text),
        }
    }
}

/// `[12:00:00] [Server thread/INFO]: Preparing spawn area: 45%`
fn understood(line: &str) -> Option<News> {
    let (_, text) = line.split_once("]: ")?;
    if text.contains("There are 0 of a max of") {
        Some(News::Ready)
    } else if text.contains("An unexpected error occurred") {
        Some(News::Early)
    } else if text.starts_with("Preparing spawn area") {
        Some(News::Says(text.to_owned()))
    } else {
        None
    }
}

/// Why Java has ended: what stopped Java, or the first error in its log.
pub fn reason(lines: &[String], errors: &Path) -> String {
    let java = std::fs::read_to_string(errors).unwrap_or_default();
    let wrong = lines.iter().find(|l| l.contains("/ERROR]") || l.contains("/FATAL]") || l.contains("Exception"));
    let wrong = wrong.map(|l| l.split_once("]: ").map_or(l.as_str(), |(_, text)| text).to_owned());
    let first = java.lines().find(|l| !l.trim().is_empty());
    // An ordinary log, whose lines begin with the time, gives no reason.
    let line = root_cause(&java).or(wrong).or_else(|| first.filter(|l| !l.starts_with('[')).map(str::to_owned));
    let folder = std::path::absolute(errors.parent().unwrap_or(errors)).unwrap_or_default();
    format!("{} More is in {}.", line.as_deref().unwrap_or("Java gave no reason."), folder.display())
}

/// The message of the innermost exception. Fabric explains in it which mod lacks what, on several lines.
fn root_cause(java: &str) -> Option<String> {
    let start = java.rfind("Caused by: ").or_else(|| java.find("Exception in thread "))?;
    let message = java[start..].lines().take_while(|l| !l.trim_start().starts_with("at "));
    let message = message.map(|l| l.trim().trim_start_matches("- ")).collect::<Vec<_>>().join(" ");
    // Without the name of the exception's class.
    Some(
        message.trim_start_matches("Caused by: ").split_once("Exception: ").map_or(message.as_str(), |(_, text)| text).to_owned(),
    )
}

fn properties(world: &World, birth: Option<&Birth>, distance: u8) -> String {
    let birth = birth.cloned().unwrap_or(Birth { structures: true, ..Birth::default() });
    let kind = ["normal", "flat", "large_biomes", "amplified"][birth.kind.min(3)];
    let mut text = String::new();
    let mut line = |key: &str, value: &str| {
        text += key;
        text.push('=');
        // A line must not end the value, and a backslash not begin something else.
        value.chars().filter(|c| !c.is_control()).for_each(|c| match c {
            '\\' | '=' | ':' | '#' | '!' => text.extend(['\\', c]),
            ' '..='~' => text.push(c),
            _ => c.encode_utf16(&mut [0; 2]).iter().for_each(|unit| text += &format!("\\u{unit:04x}")),
        });
        text.push('\n');
    };
    // Only for this computer.
    line("server-ip", "127.0.0.1");
    line("online-mode", "false");
    line("enforce-secure-profile", "false");
    line("max-players", "1");
    line("white-list", "true");
    line("enforce-whitelist", "true");
    line("enable-status", "false");
    // Packets do not leave the computer, so packing them only costs time.
    line("network-compression-threshold", "-1");
    // As in Minecraft's own singleplayer on Windows. New land does not wait for the disk.
    line("sync-chunk-writes", "false");
    line("allow-flight", "true");
    line("spawn-protection", "0");
    line("max-tick-time", "-1");
    line("broadcast-console-to-ops", "false");
    line("view-distance", &distance.to_string());
    line("simulation-distance", &distance.min(10).to_string());
    line("gamemode", MODES[world.mode]);
    line("force-gamemode", if world.new_mode { "true" } else { "false" });
    line("hardcore", if world.hardcore { "true" } else { "false" });
    line("difficulty", &world.difficulty);
    line("level-seed", &birth.seed);
    line("level-type", &format!("minecraft:{kind}"));
    line("generate-structures", if birth.structures { "true" } else { "false" });
    text
}

/// How long ago something was, for a list.
pub fn ago(milliseconds: i64) -> String {
    let now = crate::system::now_ms();
    let minutes = (now - milliseconds).max(0) / 60_000;
    let some = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match minutes {
        0 => "just now".into(),
        1..60 => some(minutes, "minute"),
        60..1440 => some(minutes / 60, "hour"),
        _ => some(minutes / 1440, "day"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_make_folders() {
        let folder = std::env::temp_dir().join(format!("frost-worlds-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Home")).unwrap();
        let is = |wanted: &str, name: &str| assert_eq!(free_name(&folder, wanted), name);
        is("Home", "Home (2)");
        is("../../x", "_.._x");
        is("a:b?", "a_b_");
        is(" . ", "New world");
        is("nul.txt", "_nul.txt");
        is("Überall", "Überall");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn worlds_are_copied_with_their_player() {
        let folder = std::env::temp_dir().join(format!("frost-copy-{}", std::process::id()));
        let from = folder.join("saves/Old");
        std::fs::create_dir_all(from.join("region")).unwrap();
        std::fs::write(from.join("region/a"), [7; 100]).unwrap();
        // {Data: {singleplayer_uuid: [I; 1, 2, 3, -1]}}
        let mut nbt = b"\x0a\0\0\x0a\0\x04Data\x0b\0\x11singleplayer_uuid\0\0\0\x04".to_vec();
        [1, 2, 3, -1_i32].iter().for_each(|w| nbt.extend(w.to_be_bytes()));
        nbt.extend([0, 0]);
        let mut packed = flate2::write::GzEncoder::new(File::create(from.join("level.dat")).unwrap(), Default::default());
        packed.write_all(&nbt).unwrap();
        packed.finish().unwrap();
        let lock = File::create(from.join("session.lock")).unwrap();
        lock.lock().unwrap();
        let refused = copy(from.clone(), &folder, "Old").result.recv().unwrap();
        assert!(refused.unwrap_err().contains("Minecraft is playing it"));
        lock.unlock().unwrap();
        let stop = AtomicBool::new(true);
        assert!(copy_all(&from, &folder.join("copying"), &Default::default(), &stop).is_err());
        assert!(!folder.join("copying/region/a").exists());
        for name in ["Old", "Old (2)"] {
            let copying = copy(from.clone(), &folder, "Old");
            copying.result.recv().unwrap().unwrap();
            assert_eq!(copying.percent(), 100);
            let to = folder.join(WORLDS).join(name);
            assert_eq!(std::fs::read(to.join("region/a")).unwrap(), [7; 100]);
            assert_eq!(std::fs::read_to_string(to.join("player.txt")).unwrap(), "00000001-0000-0002-0000-0003ffffffff");
            assert!(!to.join("session.lock").exists() && !folder.join("copying").exists());
        }

        let world = list(&folder).into_iter().find(|w| w.name == "Old").unwrap();
        world.change(&folder, "New", [1.0, 3.0, 0.0, 0.0, 0.0, 1.0, 0.0]).unwrap();
        let world = list(&folder).into_iter().find(|w| w.name == "New").unwrap();
        assert_eq!((world.mode, world.difficulty.as_str(), world.commands), (1, "hard", true));
        assert!(properties(&world, None, 8).contains("gamemode=creative\nforce-gamemode=true\n"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn memory_follows_the_distance_up_to_the_limit() {
        assert_eq!([2, 12, 32].map(|d| room(d, 2048)), [650, 1000, 2048]);
        assert_eq!(room(12, 512), 512);
    }

    #[test]
    fn a_seed_cannot_add_properties() {
        let answers = QUESTIONS.map(|q| q.3);
        let (world, birth) = World::new(Path::new("nowhere"), "x", "a\nonline-mode=true\\ é", answers);
        let text = properties(&world, Some(&birth), 12);
        assert!(text.contains("level-seed=aonline-mode\\=true\\\\ \\u00e9\n"), "{text}");
        assert_eq!(text.matches("\nonline-mode=").count(), 1);
        assert!(text.contains("difficulty=normal\n") && text.contains("simulation-distance=10\n"));
    }

    #[test]
    fn the_cause_is_said() {
        let java = "WARNING: x\nException in thread \"main\" a.InvocationTargetException\n\tat b\nCaused by: c.FormattedException: Some of your mods:\n\t - Install y.\n\tat d\n\t... 3 more\n";
        assert_eq!(root_cause(java).as_deref(), Some("Some of your mods: Install y."));
        assert_eq!(root_cause("WARNING: x"), None);
        let log = std::env::temp_dir().join(format!("frost-reason-{}.txt", std::process::id()));
        std::fs::write(&log, "[12:00:00] [main/INFO]: Loading\n\t- a mod 1.0\n").unwrap();
        assert!(reason(&[], &log).starts_with("Java gave no reason."));
        std::fs::write(&log, "\nError: no such file\n").unwrap();
        assert!(reason(&[], &log).starts_with("Error: no such file"));
        std::fs::remove_file(&log).unwrap();
    }

    #[test]
    fn the_server_is_understood() {
        assert!(matches!(
            understood("[1:2:3] [Server thread/INFO]: There are 0 of a max of 1 players online: "),
            Some(News::Ready)
        ));
        assert!(matches!(understood("[1] [Worker/INFO]: Preparing spawn area: 45%"), Some(News::Says(t)) if t.ends_with("45%")));
        // The words of 26.1 and of 26.3.
        for early in ["", "System chat: "].map(|b| format!("[1] [Server thread/INFO]: {b}An unexpected error occurred while")) {
            assert!(matches!(understood(&early), Some(News::Early)));
        }
        assert!(understood("[1] [Server thread/INFO]: <Frost> Hello").is_none());
    }
}
