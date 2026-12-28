//! A world that runs: one thread with 20 steps in a second owns it, others make or load chunks, and one hears the player.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use frost_net::{Input, Item, Nbt, Output, Reader, Stop, Writer, show_chunk};
use frost_world::{AIR, Blocks, Chunk, ChunkMap, Fluid, Section, flags, light};
use sha2::{Digest, Sha256};

mod boxes;
mod circuits;
mod creatures;
mod fight;
mod growing;
mod machines;
mod path;
mod pistons;
mod spawn;
mod survive;
mod village;
mod weather;

pub(crate) use self::boxes::{Store, slots};
use self::creatures::{Creature, Kinds};
use self::fight::Arrow;
use self::survive::{Body, Lying, Ways};
use crate::bag::{self, HOTBAR, OFF_HAND, SLOTS};
use crate::build::{Builder, Cuboid, Extra};
use crate::circuit::{Answer, Part};
use crate::facts::Facts;
use crate::grow::Grower;
use crate::land::density::Memory;
use crate::land::maker::{Given, Maker};
use crate::land::random::Random;
use crate::land::rules::Rules;
use crate::loot::{Case, Loot};
use crate::nature::{Edit, Nature, pace};
use crate::place::{self, Click, beside};
use crate::region::{self, Region};
use crate::save::{self, Tick, compound};
use crate::trade::Trades;

const TICK: Duration = Duration::from_millis(50);
/// Ticks between two savings.
const SAVING: u64 = 20 * 30;
const MODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];
const COMMANDS: [&str; 10] =
    ["difficulty", "gamemode", "gamerule", "give", "seed", "setblock", "summon", "time", "tp", "weather"];
/// What a player hears who may not use commands.
pub const OFF: &str = "Commands are off in this world. Leave it and turn them on under Worlds, with Change.";
const CREATIVE: u8 = 1;
const SPECTATOR: u8 = 3;
/// What lies on the ground, in the folder of the world.
const LYING: &str = "data/frost_items.dat";
/// Sent chunks whose arrival the player has not yet confirmed, in groups.
const AHEAD: u32 = 3;

pub struct Options {
    /// Minecraft's client, and the folder with the files of `engine/prepare` for it.
    pub jar: PathBuf,
    pub data: PathBuf,
    pub world: PathBuf,
    /// The only one who may join.
    pub player: String,
    /// For a new world. An old one knows its own.
    pub seed: i64,
    /// Villages and the like. For a new world too.
    pub buildings: bool,
    pub mode: u8,
    /// From peaceful, 0, to hard, 3.
    pub difficulty: u8,
    /// Whoever dies can only watch afterwards.
    pub hardcore: bool,
    pub commands: bool,
    pub distance: u8,
    /// Runs first on each thread that makes land, so that it can step back behind others.
    pub begin: fn(),
}

/// What the world tells whoever has started it.
#[derive(Debug, PartialEq)]
pub enum News {
    /// The player can join at this port.
    Ready(u16),
    /// It has ended. With a reason if that was not planned.
    Over(Option<String>),
}

/// A chunk that is to be written: its place, the chunk, what waits in it, and what its blocks hold.
type Land = ([i32; 2], Chunk, Vec<Tick>, Vec<Nbt>);
/// Chunks of one file, ready to be written.
type Sheets = Vec<([i32; 2], Nbt)>;

/// What a saving writes: single files, and chunks for the files in a folder.
#[derive(Default)]
struct Papers {
    lands: Vec<Land>,
    time: i64,
    files: Vec<(PathBuf, Nbt)>,
    chunks: Vec<(PathBuf, Sheets)>,
}

impl Papers {
    fn write(mut self, works: &Works) -> Result<(), String> {
        let lands = std::mem::take(&mut self.lands).into_iter().map(|(pos, chunk, ticks, boxes)| {
            (pos, save::chunk(pos, &chunk, &ticks, boxes, works.bottom(), &works.facts, self.time))
        });
        let lands = lands.collect();
        self.add(&works.folder, lands);
        for (folder, chunks) in &self.chunks {
            let _files = lock(&works.files);
            region::store(folder, chunks).map_err(|e| format!("The world cannot be saved: {e}"))?;
        }
        self.files.iter().try_for_each(|(path, nbt)| save::write(path, nbt))
    }

    /// Chunks by the file that they belong to.
    fn add(&mut self, folder: &Path, chunks: Sheets) {
        let mut regions: HashMap<[i32; 2], Vec<_>> = HashMap::new();
        for (pos, nbt) in chunks {
            regions.entry(pos.map(|v| v >> 5)).or_default().push((pos, nbt));
        }
        self.chunks.extend(regions.into_values().map(|c| (folder.to_owned(), c)));
    }
}

/// A chunk, what waits in it, and what is in its boxes.
pub type Loaded = (Chunk, Vec<Tick>, Vec<([i32; 3], Store)>);
/// Creatures as they are saved. `None` where nobody has looked for any yet.
type Sleepers = Option<Vec<Nbt>>;

enum Heard {
    Order(String),
    Joined(Box<Player>),
    /// From the player with this number.
    Packet(u32, Vec<u8>),
    Gone(u32),
    Chunk([i32; 2], Result<(Loaded, Sleepers, Vec<Nbt>), String>),
}

/// A running world. It saves and ends when this is dropped, and dropping waits for that, because the program may end right after.
/// [`Server::order`] with `stop` ends it without waiting.
pub struct Server {
    orders: Sender<Heard>,
    pub news: Receiver<News>,
}

impl Server {
    pub fn start(options: Options) -> Self {
        let ((orders, heard), (tell, news)) = (channel(), channel());
        let voice = orders.clone();
        let run = move || {
            let mut door = None;
            let result = World::open(&options, &voice).and_then(|mut world| {
                let port = open_door(&world, &options, &voice)?;
                door = Some(port);
                let _ = tell.send(News::Ready(port));
                world.run(&heard)
            });
            drop(heard);
            if let Some(port) = door {
                // Wakes the thread at the door, which then sees that nobody listens any more.
                let _ = TcpStream::connect(("127.0.0.1", port));
            }
            let _ = tell.send(News::Over(result.err()));
        };
        // If there are no more threads, `news` ends without a word.
        drop(std::thread::Builder::new().name("world".into()).spawn(run));
        Self { orders, news }
    }

    /// `stop`, `tick freeze` and `tick unfreeze`, or what a player could write after a slash.
    pub fn order(&self, text: &str) {
        let _ = self.orders.send(Heard::Order(text.to_owned()));
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.order("stop");
        // Ends with the last news, or at once if they were heard already.
        while !matches!(self.news.recv(), Ok(News::Over(_)) | Err(_)) {}
    }
}

/// Three coordinates of a command. A `~` counts from the player.
fn spot(own: [f64; 3], words: [&str; 3]) -> Option<[f64; 3]> {
    let read = |(i, word): (usize, &str)| match word.strip_prefix('~') {
        Some("") => Some(own[i]),
        Some(more) => more.parse::<f64>().ok().map(|v| own[i] + v),
        None => word.parse().ok(),
    };
    let to: Vec<f64> = words.into_iter().enumerate().filter_map(read).collect();
    <[f64; 3]>::try_from(to).ok().filter(|to| to.iter().all(|v| v.abs() < 2.9e7))
}

/// What the last word of a command could become, and the letter with which that word starts.
fn ideas<'a>(all: impl Fn(&str) -> &'a [String], text: &str) -> (usize, Vec<&'a str>) {
    let line = text.strip_prefix('/').unwrap_or(text);
    let mut words: Vec<&str> = line.split(' ').collect();
    let last = words.pop().unwrap_or("");
    let start = text.chars().count() - last.chars().count();
    let names = |kind: &str| all(kind).iter().map(String::as_str).collect::<Vec<_>>();
    let mut all = match words[..] {
        [] => COMMANDS.to_vec(),
        ["gamemode"] => MODES.to_vec(),
        ["difficulty"] => DIFFICULTIES.to_vec(),
        ["gamerule"] => vec!["random_tick_speed"],
        ["time"] => vec!["set"],
        ["time", "set"] => vec!["day", "midnight", "night", "noon"],
        ["weather"] => vec!["clear", "rain", "thunder"],
        ["give"] | ["give", "@s" | "@p" | "@a"] => names("item"),
        ["summon"] => names("entity_type"),
        ["setblock", _, _, _] => names("block"),
        ["tp"] | ["tp", _] | ["tp", _, _] | ["setblock"] | ["setblock", _] | ["setblock", _, _] => vec!["~"],
        _ => Vec::new(),
    };
    let last = last.trim_start_matches("minecraft:");
    all.retain(|name| name.starts_with(last) && *name != last);
    all.sort_unstable();
    (start, all)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- Joining

/// Players come in here. Returns the port.
fn open_door(world: &World, options: &Options, voice: &Sender<Heard>) -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (facts, voice, name) = (Arc::clone(&world.facts), voice.clone(), options.player.clone());
    let wait = move || {
        for (number, stream) in (0..).zip(listener.incoming()) {
            if voice.send(Heard::Order(String::new())).is_err() {
                return;
            }
            let Ok(stream) = stream else { continue };
            let (facts, voice, name) = (Arc::clone(&facts), voice.clone(), name.clone());
            let hear = move || {
                if let Ok((player, mut input)) = welcome(stream, &facts, &name, number) {
                    if voice.send(Heard::Joined(player.into())).is_err() {
                        return;
                    }
                    while input.read().is_ok() {
                        if voice.send(Heard::Packet(number, std::mem::take(&mut input.packet))).is_err() {
                            return;
                        }
                    }
                    let _ = voice.send(Heard::Gone(number));
                }
            };
            drop(std::thread::Builder::new().name("player".into()).spawn(hear));
        }
    };
    std::thread::Builder::new().name("door".into()).spawn(wait).map_err(|e| e.to_string())?;
    Ok(port)
}

/// An id that stays the same for a name. Not the one that Minecraft gives to players without an account.
fn id_of(name: &str) -> [u8; 16] {
    let hash = Sha256::digest(name.as_bytes());
    let mut id: [u8; 16] = std::array::from_fn(|i| hash[i]);
    id[6] = id[6] & 0x0F | 0x80;
    id[8] = id[8] & 0x3F | 0x80;
    id
}

/// Everything until the game begins.
fn welcome(stream: TcpStream, facts: &Facts, name: &str, number: u32) -> Result<(Player, Input), Stop> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let output = Arc::new(Mutex::new(Output { stream: stream.try_clone()?, threshold: -1, playing: false }));
    let send = |packet: &Writer| frost_net::write(&output, packet);
    let mut input = Input::new(stream);
    let mut expect = |wanted: i32| -> Result<Vec<u8>, Stop> {
        loop {
            let (id, start) = input.read()?;
            if id == wanted {
                return Ok(input.packet.split_off(start));
            }
        }
    };
    let hello = expect(0)?;
    let mut hello = Reader::new(&hello);
    let version = hello.var()?;
    let login = expect(0)?;
    let refusal = if version != frost_net::version().protocol {
        Some(format!("This world needs Minecraft {}.", frost_net::version().name))
    } else if Reader::new(&login).string()? != name {
        Some("This world belongs to somebody else.".to_owned())
    } else {
        None
    };
    if let Some(reason) = refusal {
        send(&Writer::packet(0).string(&serde_json::json!({ "text": reason }).to_string()))?;
        return Err(Stop::Dropped);
    }
    let id = id_of(name);
    send(&Writer::packet(2).raw(&id).string(name).var(0).raw(&[0; 16]).u8(0))?;
    expect(3)?;
    let information = expect(0)?;
    let distance = information_distance(&information)?;
    facts.greeting.iter().try_for_each(&send)?;
    send(&Writer::packet(3))?;
    expect(3)?;
    let player = Player { number, id, name: name.to_owned(), wanted: distance, ..Player::new(output) };
    Ok((player, input))
}

fn information_distance(packet: &[u8]) -> Result<u8, Stop> {
    let mut r = Reader::new(packet);
    r.string()?;
    Ok(r.u8()?)
}

// ---- The player

/// An open window: its number, its kind, its own slots and its blocks.
type Open = (i32, bag::Kind, Vec<Option<Item>>, Vec<[i32; 3]>);

struct Player {
    number: u32,
    id: [u8; 16],
    name: String,
    output: Arc<Mutex<Output>>,
    /// How far the player wants to see, in chunks.
    wanted: u8,
    position: [f64; 3],
    yaw: f32,
    pitch: f32,
    flying: bool,
    sneaking: bool,
    /// Movements count again once the player has answered the last teleport.
    teleport: Option<i32>,
    teleports: i32,
    sprinting: bool,
    on_ground: bool,
    body: Body,
    /// Health, food, saturation, air and fire as the player knows them.
    shown_body: Option<(f32, i32, f32, i32, bool)>,
    slot: usize,
    items: Vec<Option<Item>>,
    /// What the mouse holds.
    carried: Option<Item>,
    drag: bag::Drag,

    open: Option<Open>,
    /// The villager with whom the player trades, and the offer that is chosen.
    trader: (i32, usize),
    windows: i32,
    /// Counts what was said about the windows.
    state: i32,
    /// The block that the player digs, and since which tick.
    digging: Option<([i32; 3], u64)>,
    /// What is eaten: slot, item, and the tick at which it is gone.
    using: Option<(usize, u16, u64)>,
    /// The tick at which that began, and that of the last blow.
    since: u64,
    struck: u64,
    /// How far the last movement went.
    velocity: glam::DVec3,
    center: [i32; 2],
    /// Chunks that the player has.
    sent: HashSet<[i32; 2]>,
    /// Chunks for each tick, as the player asks for.
    rate: f32,
    /// Chunks that may still be sent, with parts of one.
    credit: f32,
    unanswered: u32,
    alive: i64,
}

impl Player {
    fn new(output: Arc<Mutex<Output>>) -> Self {
        Self {
            number: 0,
            id: [0; 16],
            name: String::new(),
            output,
            wanted: 8,
            position: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            flying: false,
            sneaking: false,
            teleport: None,
            teleports: 0,
            sprinting: false,
            on_ground: true,
            body: Body::default(),
            shown_body: None,
            slot: 0,
            items: vec![None; SLOTS],
            carried: None,
            drag: bag::Drag::default(),
            open: None,
            windows: 0,
            state: 0,
            trader: (0, 0),
            digging: None,
            using: None,
            since: 0,
            struck: 0,
            velocity: glam::DVec3::ZERO,
            center: [0; 2],
            sent: HashSet::new(),
            rate: 9.0,
            credit: 0.0,
            unanswered: 0,
            alive: 0,
        }
    }

    /// If it fails, the one who hears the player notices it.
    fn send(&self, packet: &Writer) {
        let _ = frost_net::write(&self.output, packet);
    }

    fn say(&self, text: &str) {
        self.send(&Writer::packet(125).nbt(&Nbt::String(text.to_owned())).bool(false));
    }

    fn place(&mut self, position: [f64; 3]) {
        (self.position, self.teleports) = (position, self.teleports.wrapping_add(1));
        self.teleport = Some(self.teleports);
        let packet = Writer::packet(74).var(self.teleports).vec3(position).vec3([0.0; 3]);
        self.send(&packet.f32(self.yaw).f32(self.pitch).raw(&[0; 4]));
    }

    fn show_abilities(&self, mode: u8) {
        let flags = match mode {
            CREATIVE => 1 | 4 | 8,
            SPECTATOR => 1 | 2 | 4,
            _ => 0,
        };
        self.send(&Writer::packet(66).u8(flags | u8::from(self.flying) << 1).f32(0.05).f32(0.1));
    }

    fn show_items(&self) {
        let (id, items): (i32, Vec<_>) = match &self.open {
            None => (0, self.items.iter().collect()),
            Some((id, _, own, _)) => (*id, own.iter().chain(&self.items[9..OFF_HAND]).collect()),
        };
        let packet = Writer::packet(19).var(id).var(self.state).var(items.len() as i32);
        let packet = items.into_iter().fold(packet, |packet, item| Item::show(item.as_ref(), packet));
        self.send(&Item::show(self.carried.as_ref(), packet));
    }

    fn eyes(&self) -> f64 {
        if self.sneaking { 1.27 } else { 1.62 }
    }
}

// ---- Chunks

/// What the threads that make chunks need.
pub struct Works {
    maker: Maker,
    pub grower: Grower,
    pub builder: Builder,
    pub loot: Loot,
    pub trades: Trades,
    facts: Arc<Facts>,
    /// Block states and biomes as this server numbers them, by the numbers of the maker.
    states: Vec<u16>,
    biomes: Vec<u16>,
    folder: PathBuf,
    /// The files with creatures.
    homes: PathBuf,
    /// Held while a file with chunks is read or replaced.
    files: Mutex<()>,
    /// The next one is at the end. `None` once it is over.
    wanted: Mutex<Option<Vec<[i32; 2]>>>,
    more: Condvar,
}

impl Works {
    /// `folder` has the files with chunks of the world.
    pub fn new(
        rules: &Rules,
        facts: Arc<Facts>,
        climate: &serde_json::Value,
        seed: i64,
        folder: PathBuf,
    ) -> Result<Self, String> {
        let maker = Maker::new(rules, climate, seed)?;
        let state = |name: &String| facts.table.read_state(name).ok_or_else(|| format!("The land has the unknown block {name}."));
        let biome = |name: &String| {
            let id = facts.number("worldgen/biome", name).map(|id| id as u16);
            id.ok_or_else(|| format!("The land has the unknown biome {name}."))
        };
        Ok(Self {
            states: maker.materials.blocks.iter().map(state).collect::<Result<_, _>>()?,
            biomes: maker.climates.names.iter().map(biome).collect::<Result<_, _>>()?,
            builder: Builder::new(rules, Arc::clone(&facts), seed, maker.heights, &maker.climates.names)?,
            loot: Loot::new(rules)?,
            trades: Trades::new(rules)?,
            grower: Grower::new(rules, Arc::clone(&facts), seed, maker.heights, &maker.climates.names)?,
            facts,
            homes: folder.with_file_name("entities"),
            folder,
            files: Mutex::new(()),
            wanted: Mutex::new(Some(Vec::new())),
            more: Condvar::new(),
            maker,
        })
    }

    pub fn memory(&self) -> Memory {
        self.maker.memory()
    }

    /// A chunk of a new world with what begins to flow in it and what lies in its chests, and who lives in its buildings.
    pub fn grown(&self, pos: [i32; 2], memory: &mut Memory) -> (Loaded, Vec<Nbt>) {
        let (chunk, springs, dungeons, land) = self.grower.chunk(pos, |pos| self.bare(pos, memory));
        let tick = |pos| Tick { pos, left: 1, fluid: true, name: String::new() };
        let at = |[x, y, z]: [i32; 3]| {
            let section = chunk.sections.get(usize::try_from((y >> 4) - self.bottom()).ok()?)?;
            Some(section.blocks.get(Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize)))
        };
        let name = |pos| at(pos).map(|s| self.facts.table.block(s).name.as_str());
        let chest = |(pos, table): &([i32; 3], String)| {
            let state = at(*pos)?;
            let mut store = Store::new(&self.facts.table.block(state).name)?;
            let case = Case { facts: &self.facts, tool: None, pos: *pos, state, at: &at, player: false, victim: None };
            // The same each time, because the chunk is only saved once something changes in it.
            let mut random = Random::new(self.seed() ^ i64::from(pos[1])).fork().at(*pos);
            for item in self.loot.roll(table, &case, &mut random) {
                let free: Vec<usize> = (0..store.items.len()).filter(|i| store.items[*i].is_none()).collect();
                if !free.is_empty() {
                    store.items[free[random.below(free.len() as u32) as usize]] = Some(item);
                }
            }
            Some((*pos, store))
        };
        let cage = |(pos, kind): &([i32; 3], String)| (*pos, Store::cage(kind));
        let mut chests: Vec<_> = land.extra.chests.iter().filter_map(chest).collect();
        chests.extend(land.extra.cages.iter().map(cage));
        for pos in dungeons {
            // Something else may have grown over it.
            match name(pos).unwrap_or("") {
                "chest" => chests.extend(chest(&(pos, "chests/simple_dungeon".into()))),
                "spawner" => {
                    let kind = Random::new(self.seed()).fork().at(pos).below(4) as usize;
                    chests.push((pos, Store::cage(["zombie", "zombie", "skeleton", "spider"][kind])));
                }
                _ => {}
            }
        }
        ((chunk, springs.into_iter().map(tick).collect(), chests), land.extra.lives.clone())
    }

    /// Where buildings of a kind stand, by the name of their set.
    pub fn find(&self, name: &str, pos: [i32; 2], reach: i32, memory: &mut Memory) -> Vec<Cuboid> {
        self.builder.find(name, pos, reach, &self.maker, memory)
    }

    fn bottom(&self) -> i32 {
        self.maker.heights[0] >> 4
    }

    fn count(&self) -> usize {
        ((self.maker.heights[1] - self.maker.heights[0]) >> 4) as usize
    }

    fn run(&self, voice: &Sender<Heard>) {
        let mut memory = self.maker.memory();
        loop {
            let mut wanted = lock(&self.wanted);
            let pos = loop {
                match wanted.as_mut().map(Vec::pop) {
                    None => return,
                    Some(Some(pos)) => break pos,
                    Some(None) => wanted = self.more.wait(wanted).unwrap_or_else(PoisonError::into_inner),
                }
            };
            drop(wanted);
            let chunk = self.saved(pos).and_then(|saved| {
                let ((mut chunk, ticks, boxes), lives) = match saved {
                    Some(saved) => (saved, Vec::new()),
                    None => self.grown(pos, &mut memory),
                };
                light::fill(&mut chunk, &self.facts.table, true);
                Ok(((chunk, ticks, boxes), self.sleepers(pos)?, lives))
            });
            if voice.send(Heard::Chunk(pos, chunk)).is_err() {
                return;
            }
        }
    }

    pub fn seed(&self) -> i64 {
        self.maker.seed
    }

    fn sleepers(&self, pos: [i32; 2]) -> Result<Sleepers, String> {
        let files = lock(&self.files);
        let region = Region::open(&self.homes, pos);
        drop(files);
        let nbt = region.map(|r| r.chunk(pos)).transpose()?.flatten();
        Ok(nbt.map(|n| n.get("Entities").map_or(&[][..], Nbt::list).to_vec()))
    }

    fn saved(&self, pos: [i32; 2]) -> Result<Option<Loaded>, String> {
        let files = lock(&self.files);
        let region = Region::open(&self.folder, pos);
        drop(files);
        let nbt = region.map(|r| r.chunk(pos)).transpose()?.flatten();
        let read = |nbt: Nbt| {
            let chunk = save::read_chunk(&nbt, self.bottom(), self.count(), &self.facts)?;
            let one = |b: &Nbt| {
                let int = |key: &str| b.get(key)?.int();
                let at = [int("x")?, int("y")?, int("z")?].map(|v| v as i32);
                let section = chunk.sections.get(usize::try_from((at[1] >> 4) - self.bottom()).ok()?)?;
                let [x, y, z] = at.map(|v| (v & 15) as usize);
                let state = section.blocks.get(Blocks::index(x, y, z));
                let store = Store::read(b, &self.facts.table.block(state).name, &self.facts)?;
                ([at[0] >> 4, at[2] >> 4] == pos).then_some((at, store))
            };
            let boxes = nbt.get("block_entities").map_or(&[][..], Nbt::list).iter().filter_map(one).collect();
            Ok((chunk, save::read_ticks(&nbt), boxes))
        };
        nbt.map(read).transpose()
    }

    /// Only ground and water, and what was built there.
    fn bare(&self, pos: [i32; 2], memory: &mut Memory) -> (Chunk, Extra) {
        let buildings = self.builder.near(pos, &self.maker, memory);
        let given = Given { dug: self.grower.dug(pos), bend: self.builder.bend(pos, &buildings) };
        let land = self.maker.land(pos, &given, memory);
        let layer = |all: &[u16], names: &[u16], i: usize| {
            let part = &all[i * 4096..][..4096];
            let mut blocks = Blocks::One(names[usize::from(part[0])]);
            if part.iter().any(|b| *b != part[0]) {
                part.iter().enumerate().for_each(|(i, b)| blocks.set(i, names[usize::from(*b)]));
            }
            blocks
        };
        let section = |i| Section {
            blocks: layer(&land.blocks, &self.states, i),
            biomes: layer(&land.biomes, &self.biomes, i),
            ..Section::default()
        };
        let mut chunk = Chunk { sections: (0..self.count()).map(|i| Arc::new(section(i))).collect(), ..Chunk::default() };
        let extra = self.builder.put(pos, &mut chunk, &buildings);
        (chunk, extra)
    }
}

// ---- The world

/// A block on its way down.
struct Falling {
    id: i32,
    state: u16,
    pos: [i32; 3],
    height: f64,
    speed: f64,
}

struct World {
    nature: Nature,
    growth: growing::Growth,
    /// When something flows (`true`) or falls, and where.
    /// When, how urgent, and in which order they came.
    pending: BTreeSet<(i64, i8, u64, [i32; 3], bool)>,
    waited: u64,
    pushes: Vec<pistons::Push>,
    primed: Vec<machines::Primed>,
    waiting: HashSet<([i32; 3], bool)>,
    falling: Vec<Falling>,
    lying: Vec<Lying>,
    arrows: Vec<Arrow>,
    kinds: Kinds,
    creatures: Vec<Creature>,
    /// Chunks whose file has creatures, or had.
    homes: HashSet<[i32; 2]>,
    /// Those of chunks that are gone, until they are saved.
    leaving: HashMap<[i32; 2], Vec<Nbt>>,
    /// What is in chests and furnaces.
    boxes: HashMap<[i32; 3], Store>,
    ways: Ways,
    difficulty: u8,
    hardcore: bool,
    /// The player is 1.
    last_id: i32,
    facts: Arc<Facts>,
    works: Arc<Works>,
    folder: PathBuf,
    map: ChunkMap,
    /// Asked for and not yet there.
    coming: HashSet<[i32; 2]>,
    /// Chunks that differ from what is saved.
    changed: HashSet<[i32; 2]>,
    /// Chunks that are being written, and creatures that go with them.
    writing: HashSet<[i32; 2]>,
    parting: HashMap<[i32; 2], Vec<Nbt>>,
    writer: Option<JoinHandle<Result<(), String>>>,
    player: Option<Player>,
    mode: u8,
    commands: bool,
    distance: u8,
    spawn: [i32; 3],
    ticks: u64,
    time: i64,
    clock: i64,
    frozen: bool,
    weather: weather::Weather,
}

/// Seconds since 1970, in thousandths.
fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn chunk_of(position: [f64; 3]) -> [i32; 2] {
    [position[0], position[2]].map(|v| v.floor() as i32 >> 4)
}

/// Squared, so that whole numbers do.
fn far([x, z]: [i32; 2], [cx, cz]: [i32; 2]) -> i64 {
    let [x, z] = [x - cx, z - cz].map(i64::from);
    x * x + z * z
}

fn around([x, z]: [i32; 2]) -> impl Iterator<Item = [i32; 2]> {
    (0..9).map(move |i| [x + i % 3 - 1, z + i / 3 - 1])
}

/// The middle of the bottom of a block.
fn middle(pos: [i32; 3]) -> [f64; 3] {
    [f64::from(pos[0]) + 0.5, pos[1].into(), f64::from(pos[2]) + 0.5]
}

impl World {
    fn open(options: &Options, voice: &Sender<Heard>) -> Result<Self, String> {
        let rules = Rules::open(&options.jar)?;
        let facts = Arc::new(Facts::new(&rules, &options.data)?);
        let level = save::read(&options.world.join("level.dat"))?;
        let data = level.as_ref().and_then(|l| l.get("Data"));
        let lands = options.world.join("data/minecraft/world_gen_settings.dat");
        let (seed, buildings) = match save::read(&lands)? {
            Some(known) => {
                let data = known.get("data");
                let seed = data.and_then(|d| save::number("seed", d)).ok_or("The world does not know its seed.")?;
                (seed, data.and_then(|d| d.get("generate_structures")?.int()) != Some(0))
            }
            None if data.is_some() => return Err("The world does not know its seed.".into()),
            None => {
                save::write(&lands, &save::lands(options.seed, options.buildings))?;
                (options.seed, options.buildings)
            }
        };
        let climate = std::fs::read_to_string(options.data.join("climate.json")).map_err(|e| format!("climate.json: {e}"))?;
        let climate = serde_json::from_str(&climate).map_err(|e| e.to_string())?;
        let folder = options.world.join("dimensions/minecraft/overworld/region");
        let mut works = Works::new(&rules, Arc::clone(&facts), &climate, seed, folder)?;
        if !buildings {
            works.builder.build_nothing();
        }
        let works = Arc::new(works);
        let number = |key: &str| data.and_then(|d| d.get(key)).and_then(Nbt::int);
        let spawn = match data.and_then(|d| d.get("spawn")?.get("pos")) {
            Some(Nbt::Ints(pos)) if pos.len() == 3 => [pos[0], pos[1], pos[2]],
            _ => first_place(&works),
        };
        let clocks = save::read(&options.world.join("data/minecraft/world_clocks.dat"))?;
        let clock = clocks.as_ref().and_then(|c| c.get("data")?.get("minecraft:overworld")?.get("total_ticks")?.int());
        let lying = save::read(&options.world.join(LYING))?;
        let lying = lying.as_ref().and_then(|l| l.get("items"));
        let mut map = ChunkMap::new(works.bottom(), works.count());
        map.has_sky = true;
        let mut world = Self {
            map,
            nature: Nature::new(&facts),
            growth: growing::Growth::new(&facts),
            pending: BTreeSet::new(),
            waited: 0,
            pushes: Vec::new(),
            primed: Vec::new(),
            waiting: HashSet::new(),
            falling: Vec::new(),
            boxes: HashMap::new(),
            lying: lying.map_or(&[][..], Nbt::list).iter().filter_map(|n| Lying::read(n, &facts)).collect(),
            ways: Ways::new(&rules, &facts)?,
            arrows: Vec::new(),
            kinds: Kinds::new(&rules, &facts, &options.data)?,
            creatures: Vec::new(),
            homes: HashSet::new(),
            leaving: HashMap::new(),
            difficulty: options.difficulty.min(3),
            hardcore: options.hardcore,
            last_id: 1,
            facts,
            folder: options.world.clone(),
            coming: HashSet::new(),
            changed: HashSet::new(),
            writing: HashSet::new(),
            parting: HashMap::new(),
            writer: None,
            player: None,
            mode: options.mode,
            commands: options.commands,
            distance: options.distance.clamp(2, 32),
            spawn,
            ticks: 0,
            time: number("Time").unwrap_or(0),
            clock: clock.unwrap_or(0),
            frozen: false,
            weather: weather::Weather::read(&options.world)?,
            works: Arc::clone(&works),
        };
        // Everything that was on the ground gets a number.
        for thing in &mut world.lying {
            world.last_id += 1;
            thing.id = world.last_id;
        }
        world.save()?;
        // One stays free for the picture.
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1).clamp(1, 4));
        for _ in 0..threads {
            let (works, voice, begin) = (Arc::clone(&works), voice.clone(), options.begin);
            let work = move || {
                begin();
                works.run(&voice);
            };
            std::thread::Builder::new().name("land".into()).spawn(work).map_err(|e| e.to_string())?;
        }
        Ok(world)
    }

    fn run(&mut self, heard: &Receiver<Heard>) -> Result<(), String> {
        let mut next = Instant::now();
        loop {
            let left = next.saturating_duration_since(Instant::now());
            match heard.recv_timeout(left) {
                Ok(Heard::Order(order)) if order == "stop" => break,
                Ok(news) => self.hear(news)?,
                Err(RecvTimeoutError::Timeout) => {
                    // After a long stop it does not run after the lost time.
                    next = (next + TICK).max(Instant::now().checked_sub(TICK * 10).unwrap_or(next));
                    self.tick()?;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        *lock(&self.works.wanted) = None;
        self.works.more.notify_all();
        // What is in the air is not saved, so it comes down first.
        while !self.falling.is_empty() {
            self.fall();
        }
        self.close_window();
        self.save()?;
        self.saved()
    }

    fn hear(&mut self, news: Heard) -> Result<(), String> {
        match news {
            Heard::Order(order) => match order.as_str() {
                "tick freeze" => self.frozen = true,
                "tick unfreeze" => self.frozen = false,
                _ => drop(self.command(&order)),
            },
            Heard::Joined(player) => self.join(*player),
            Heard::Gone(number) => {
                if self.player.as_ref().is_some_and(|p| p.number == number) {
                    self.close_window();
                    self.save()?;
                    self.player = None;
                    self.forget_lying();
                }
            }
            Heard::Packet(number, packet) => {
                if self.player.as_ref().is_some_and(|p| p.number == number)
                    && let Err(e) = self.packet(&packet)
                {
                    eprintln!("a packet that cannot be read: {}", e.0);
                }
            }
            Heard::Chunk(pos, chunk) => {
                // It may have been taken off the list and asked for again.
                self.coming.remove(&pos);
                if self.map.chunk(pos).is_none() {
                    // Making new land instead would destroy what the player has built.
                    let ((chunk, ticks, boxes), sleepers, lives) =
                        chunk.map_err(|e| format!("The chunk {pos:?} cannot be read: {e}"))?;
                    self.boxes.extend(boxes);
                    self.map.insert(pos, chunk);
                    light::join(&mut self.map, &self.facts.table, pos);
                    for tick in ticks.iter().filter(|t| [t.pos[0] >> 4, t.pos[2] >> 4] == pos) {
                        self.wait(tick.pos, tick.fluid, tick.left);
                    }
                    self.wake(pos, sleepers, &lives);
                }
            }
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<(), String> {
        self.ticks += 1;
        if !self.frozen {
            self.time += 1;
            self.clock += 1;
            self.turn_weather();
            self.live();
            self.finish_pushes(false);
            self.press();
            self.feed_through();
            self.burn_down();
            self.fall();
            self.grow();
            self.lie();
            self.appear();
            self.open_cages();
            self.roam();
            self.fly_arrows();
            self.bake();
            self.check_window();
            self.breathe();
        }
        self.send_chunks();
        if self.ticks.is_multiple_of(20) {
            self.show_time();
            self.ask_for_chunks();
        }
        if self.writer.as_ref().is_some_and(JoinHandle::is_finished) {
            self.saved()?;
        }
        if self.ticks.is_multiple_of(SAVING) && self.writer.is_none() {
            self.save()?;
        }
        if let Some(player) = self.player.as_mut().filter(|_| self.ticks.is_multiple_of(200)) {
            player.alive += 1;
            player.send(&Writer::packet(46).i64(player.alive));
        }
        Ok(())
    }

    /// Does what is due.
    fn live(&mut self) {
        let mut edit =
            Edit { map: &mut self.map, facts: &self.facts, nature: &self.nature, boxes: &self.boxes, done: Vec::new() };
        let (mut loose, mut parts) = (Vec::new(), Vec::new());
        // The rest waits for the next tick.
        for _ in 0..16384 {
            if self.pending.first().is_none_or(|p| p.0 > self.time) {
                break;
            }
            let Some((_, _, _, pos, fluid)) = self.pending.pop_first() else { break };
            self.waiting.remove(&(pos, fluid));
            let Some(state) = edit.map.block(pos) else { continue };
            if fluid {
                edit.flow(pos);
            } else if edit.falls(state) && edit.is_open(beside(pos, 0)) {
                edit.set(pos, AIR);
                loose.push((pos, state));
            } else if edit.part(state) != Part::None {
                parts.push(pos);
            }
        }
        let done = edit.done;
        // Water and lava wash things away.
        let washed = |(pos, old): &&([i32; 3], u16)| {
            let table = &self.facts.table;
            *old != AIR
                && table.state(*old).fluid == Fluid::None
                && self.map.block(*pos).is_some_and(|s| table.state(s).fluid != Fluid::None)
        };
        let washed: Vec<_> = done.iter().filter(washed).copied().collect();
        self.shed(&washed);
        for (pos, state) in loose {
            self.last_id = self.last_id.wrapping_add(1).max(2);
            let id = self.last_id;
            self.falling.push(Falling { id, state, pos, height: pos[1].into(), speed: 0.0 });
            if let (Some(player), Some(kind)) = (&self.player, self.facts.number("entity_type", "falling_block")) {
                let mut own = [0; 16];
                own[..4].copy_from_slice(&id.to_be_bytes());
                let packet = Writer::packet(1).var(id).raw(&own).var(kind).vec3(middle(pos)).packed_vec3([0.0; 3]);
                player.send(&packet.raw(&[0; 3]).var(state.into()));
            }
        }
        self.settle(done);
        // One after the other, because each may be the reason for the next.
        for pos in parts {
            self.turn(pos);
        }
    }

    /// Moves the falling blocks by one tick, with the same numbers as the client, which hears only of the end.
    fn fall(&mut self) {
        if self.falling.is_empty() {
            return;
        }
        let mut edit =
            Edit { map: &mut self.map, facts: &self.facts, nature: &self.nature, boxes: &self.boxes, done: Vec::new() };
        let (mut landed, mut broken) = (Vec::new(), Vec::new());
        self.falling.retain_mut(|block| {
            block.speed -= 0.04;
            block.height += block.speed;
            block.speed *= 0.98;
            while f64::from(block.pos[1]) > block.height {
                if !edit.is_open(beside(block.pos, 0)) {
                    if !edit.is_open(block.pos) {
                        broken.push((block.pos, block.state));
                    }
                    // Beyond the bottom of the world it is gone.
                    edit.land(block.pos, block.state);
                    landed.push(block.id);
                    return false;
                }
                block.pos[1] -= 1;
            }
            true
        });
        let done = edit.done;
        if let Some(player) = self.player.as_ref().filter(|_| !landed.is_empty()) {
            let packet = Writer::packet(79).var(landed.len() as i32);
            player.send(&landed.into_iter().fold(packet, Writer::var));
        }
        self.shed(&broken);
        self.settle(done);
    }

    /// Blocks that nobody has mined, with what they were, drop what they give.
    fn shed(&mut self, blocks: &[([i32; 3], u16)]) {
        if !blocks.is_empty() {
            for (item, pos) in self.drops_of(blocks, false) {
                self.spill(item, pos);
            }
        }
    }

    fn wait(&mut self, pos: [i32; 3], fluid: bool, ticks: i64) {
        if self.waiting.insert((pos, fluid)) {
            let edit =
                Edit { map: &mut self.map, facts: &self.facts, nature: &self.nature, boxes: &self.boxes, done: Vec::new() };
            let urgency = if fluid { 0 } else { edit.urgency(pos) };
            self.waited += 1;
            self.pending.insert((self.time + ticks, urgency, self.waited, pos, fluid));
            self.changed.insert([pos[0] >> 4, pos[2] >> 4]);
        }
    }

    /// The player hears it, if it is near.
    fn noise(&mut self, name: &str, at: [f64; 3], volume: f32) {
        self.noise_as(name, at, volume, 4);
    }

    /// `source` is what kind of thing makes it: 4 blocks, 5 monsters, 6 animals, 7 players.
    fn noise_as(&mut self, name: &str, at: [f64; 3], volume: f32, source: i32) {
        let pitch = 0.9 + self.ways.random.double() as f32 * 0.1;
        self.tone(name, at, volume, source, pitch);
    }

    fn tone(&self, name: &str, at: [f64; 3], volume: f32, source: i32, pitch: f32) {
        let Some(player) = &self.player else { return };
        let Some(id) = self.facts.number("sound_event", name) else { return };
        let packet = Writer::packet(120).var(id + 1).var(source);
        let packet = at.iter().fold(packet, |p, v| p.raw(&((v * 8.0) as i32).to_be_bytes()));
        player.send(&packet.f32(volume).f32(pitch).i64(self.time));
    }

    fn show_time(&self) {
        let Some(player) = &self.player else { return };
        let clock = self.facts.number("world_clock", "overworld").unwrap_or(0);
        // How far it is between two ticks, and how fast it goes.
        let packet = Writer::packet(116).i64(self.time).var(1).var(clock).var_long(self.clock);
        player.send(&packet.f32(0.0).f32(if self.frozen { 0.0 } else { 1.0 }));
    }

    fn join(&mut self, mut player: Player) {
        let kind = self.facts.number("dimension_type", "overworld").unwrap_or(0);
        let distance = i32::from(self.distance);
        let packet = Writer::packet(51).raw(&1_i32.to_be_bytes()).bool(self.hardcore).var(1).string("minecraft:overworld");
        let packet = packet.var(1).var(distance).var(distance).bool(false).bool(true).bool(false);
        let packet = packet.var(kind).string("minecraft:overworld").u8(self.mode).var(0).bool(false).bool(false).var(0);
        // The height of the sea, and that chat needs no signatures.
        player.send(&packet.var(63).bool(false).bool(false));
        player.position = self.spawn.map(f64::from);
        player.position.iter_mut().step_by(2).for_each(|v| *v += 0.5);
        self.recall(&mut player);
        player.flying |= self.mode == SPECTATOR;
        player.show_abilities(self.mode);
        let listed = Writer::packet(72).u8(0b1101).var(1).raw(&player.id).string(&player.name).var(0);
        player.send(&listed.var(self.mode.into()).bool(true));
        player.send(&Writer::packet(100).string("minecraft:overworld").block_pos(self.spawn).f32(0.0).f32(0.0));
        player.send(&Writer::packet(108).var(player.slot as i32));
        player.show_items();
        player.send(&player.body.show_level());
        player.center = chunk_of(player.position);
        player.send(&Writer::packet(97).var(player.center[0]).var(player.center[1]));
        let position = player.position;
        player.place(position);
        // The chunks begin.
        player.send(&Writer::packet(40).u8(13).f32(0.0));
        self.player = Some(player);
        self.show_body();
        self.show_time();
        self.show_weather();
        self.ask_for_chunks();
    }

    fn reach(&self, player: &Player) -> i64 {
        let distance = i64::from(player.wanted.clamp(2, self.distance));
        (distance + 1) * (distance + 1)
    }

    /// Puts all chunks on the list that the player should have, the nearest first, and forgets those far away.
    fn ask_for_chunks(&mut self) {
        let Some(player) = &self.player else { return };
        let (center, reach) = (player.center, self.reach(player));
        let size = f64::from(reach as u32).sqrt() as i32 + 1;
        let places = (-size..=size).flat_map(|x| (-size..=size).map(move |z| [center[0] + x, center[1] + z]));
        // Light and borders need the neighbours too.
        let mut needed: Vec<_> = places.filter(|p| around(*p).any(|p| far(p, center) <= reach)).collect();
        needed.sort_by_key(|p| std::cmp::Reverse(far(*p, center)));
        let mut wanted = lock(&self.works.wanted);
        if let Some(wanted) = wanted.as_mut() {
            for pos in wanted.drain(..) {
                self.coming.remove(&pos);
            }
            wanted.extend(needed.iter().filter(|p| self.map.chunk(**p).is_none() && !self.coming.contains(*p)));
            self.coming.extend(wanted.iter());
        }
        drop(wanted);
        self.works.more.notify_all();
        let needed: HashSet<_> = needed.into_iter().collect();
        let keep =
            |p: &[i32; 2]| needed.contains(p) || self.changed.contains(p) || self.writing.contains(p) || player.sent.contains(p);
        let old: Vec<_> = self.map.positions().filter(|p| !keep(p)).collect();
        if !old.is_empty() {
            let old: HashSet<_> = old.into_iter().collect();
            self.boxes.retain(|p, _| !old.contains(&[p[0] >> 4, p[2] >> 4]));
            self.sleep(&old);
            for pos in old {
                self.map.remove(pos);
            }
        }
    }

    fn send_chunks(&mut self) {
        let Some(player) = &mut self.player else { return };
        player.credit = (player.credit + player.rate).min(player.rate.max(1.0));
        if player.unanswered >= AHEAD || player.credit < 1.0 {
            return;
        }
        let (center, distance) = (player.center, i64::from(player.wanted.clamp(2, self.distance)));
        let reach = (distance + 1) * (distance + 1);
        let is_ready = |p: &[i32; 2]| around(*p).all(|p| self.map.chunk(p).is_some());
        let missing = self.map.positions().filter(|p| far(*p, center) <= reach && !player.sent.contains(p) && is_ready(p));
        let mut missing: Vec<_> = missing.collect();
        missing.sort_by_key(|p| far(*p, center));
        missing.truncate(player.credit as usize);
        if missing.is_empty() {
            return;
        }
        player.credit -= missing.len() as f32;
        player.unanswered += 1;
        player.send(&Writer::packet(13));
        for pos in &missing {
            if let Some(chunk) = self.map.chunk(*pos) {
                player.send(&show_chunk(*pos, chunk));
            }
            for (at, store) in self.boxes.iter().filter(|(p, _)| [p[0] >> 4, p[2] >> 4] == *pos) {
                if let Some(packet) = store.show(*at, &self.facts) {
                    player.send(&packet);
                }
            }
        }
        player.send(&Writer::packet(12).var(missing.len() as i32));
        player.sent.extend(missing);
    }

    fn moved(&mut self) {
        let Some(player) = &mut self.player else { return };
        let center = chunk_of(player.position);
        if center == player.center {
            return;
        }
        player.center = center;
        player.send(&Writer::packet(97).var(center[0]).var(center[1]));
        let distance = i64::from(player.wanted.clamp(2, self.distance));
        // A little further than what is sent, so that steps to and fro do not cost anything.
        let limit = (distance + 2) * (distance + 2);
        let gone: Vec<_> = player.sent.iter().copied().filter(|p| far(*p, center) > limit).collect();
        for pos in gone {
            player.sent.remove(&pos);
            player.send(&Writer::packet(39).i64(i64::from(pos[1]) << 32 | i64::from(pos[0] as u32)));
        }
        self.ask_for_chunks();
    }

    fn packet(&mut self, packet: &[u8]) -> Result<(), frost_net::Bad> {
        let mut r = Reader::new(packet);
        let id = r.var()?;
        let Some(player) = &mut self.player else { return Ok(()) };
        match id {
            1 => {
                let creature = r.var()?;
                self.attack(creature);
            }
            26 => {
                let (creature, hand) = (r.var()?, r.var()?);
                if matches!(self.mode, 0 | CREATIVE) {
                    self.feed(creature, hand == 1);
                }
            }
            0 => {
                if Some(r.var()?) == player.teleport {
                    player.teleport = None;
                    self.moved();
                }
            }
            7 => {
                let text = r.string()?;
                let answer = if self.commands { self.command(&text) } else { OFF.into() };
                if let Some(player) = &self.player {
                    player.say(&answer);
                }
            }
            15 => {
                let (number, text) = (r.var()?, r.string()?);
                if self.commands {
                    let (start, ideas) = ideas(|kind| self.facts.all(kind), &text);
                    let answer = Writer::packet(16).var(number).var(start as i32).var((text.chars().count() - start) as i32);
                    let answer = answer.var(ideas.len() as i32);
                    player.send(&ideas.iter().fold(answer, |a, idea| a.string(idea).bool(false)));
                }
            }
            9 => {
                let text = r.string()?;
                player.say(&format!("<{}> {text}", player.name));
            }
            11 => {
                player.unanswered = player.unanswered.saturating_sub(1);
                let rate = r.f32()?;
                player.rate = if rate.is_finite() { rate.clamp(0.1, 64.0) } else { 9.0 };
            }
            14 => {
                r.string()?;
                player.wanted = r.u8()?;
                self.ask_for_chunks();
            }
            30..=33 => {
                let before = player.position;
                let position = if id >= 32 { player.position } else { r.vec3()? };
                let look = if matches!(id, 30 | 33) { [player.yaw, player.pitch] } else { [r.f32()?, r.f32()?] };
                let on_ground = r.u8()? & 1 != 0;
                if player.teleport.is_none() && position.iter().all(|v| v.abs() < 3e7) && look.iter().all(|v| v.is_finite()) {
                    (player.position, player.yaw, player.pitch) = (position, look[0], look[1].clamp(-90.0, 90.0));
                    if self.mode == SPECTATOR && position[1] < f64::from(self.works.maker.heights[0]) - 64.0 {
                        player.place(self.spawn.map(|v| f64::from(v) + 0.5));
                    }
                    self.strain(before, on_ground);
                    self.moved();
                }
            }
            36 => {
                let pos = r.block_pos()?;
                self.pick(pos);
            }
            40 => player.flying = r.u8()? & 2 != 0 || self.mode == SPECTATOR,
            41 => {
                let (action, pos, _, sequence) = (r.var()?, r.block_pos()?, r.u8()?, r.var()?);
                match action {
                    0 if self.mode == CREATIVE => {
                        if !self.reaches(pos) {
                            self.confirm(sequence);
                            return Ok(());
                        }
                        let changes = place::Rules { map: &self.map, facts: &self.facts }.take(pos);
                        self.change(&changes);
                    }
                    0 | 2 | 3 if self.mode != CREATIVE => self.dig(action, pos),
                    4 | 5 if self.mode != SPECTATOR => self.drop_held(action == 4),
                    6 => self.let_go(),
                    8 if self.mode != SPECTATOR => {
                        player.items.swap(HOTBAR + player.slot, OFF_HAND);
                        self.show_window();
                    }
                    _ => {}
                }
                if action <= 3 {
                    self.confirm(sequence);
                }
            }
            12 if r.var()? == 0 => self.respawn(),
            18 => self.click_window(&mut r)?,
            19 => {
                self.close_window();
                self.show_window();
            }
            42 => {
                r.var()?;
                match r.var()? {
                    1 => player.sprinting = true,
                    2 => player.sprinting = false,
                    _ => {}
                }
            }
            43 => player.sneaking = r.u8()? & 32 != 0,
            52 => {
                let chosen = r.var()?;
                self.choose_offer(chosen);
            }
            54 => player.slot = r.i16()?.clamp(0, 8) as usize,
            57 => {
                let slot = r.i16()?;
                let item = Item::read_sized(&mut r)?;
                if self.mode == CREATIVE
                    && let Some(place) = usize::try_from(slot).ok().and_then(|s| player.items.get_mut(s))
                {
                    *place = item;
                }
            }
            66 => {
                let (hand, block, face) = (r.var()?, r.block_pos()?, r.var()?);
                let cursor = [r.f32()?, r.f32()?, r.f32()?];
                r.take(2)?;
                let sequence = r.var()?;
                if matches!(self.mode, 0 | CREATIVE) && (0..6).contains(&face) && self.reaches(block) {
                    self.click(hand == 1, block, face as usize, cursor);
                }
                self.confirm(sequence);
            }
            67 => {
                let (hand, sequence) = (r.var()?, r.var()?);
                let look = [r.f32()?, r.f32()?];
                if matches!(self.mode, 0 | CREATIVE) && look.iter().all(|v| v.is_finite()) {
                    self.pour(hand == 1, look);
                }
                if self.mode != SPECTATOR {
                    self.begin_use(hand == 1);
                }
                self.confirm(sequence);
            }
            _ => {}
        }
        Ok(())
    }

    fn confirm(&self, sequence: i32) {
        if let Some(player) = &self.player {
            player.send(&Writer::packet(5).var(sequence));
        }
    }

    /// Whether the player is near enough to change a block.
    fn reaches(&self, pos: [i32; 3]) -> bool {
        let Some(player) = &self.player else { return false };
        let away = |i: usize, eyes: f64| (f64::from(pos[i]) + 0.5 - player.position[i] - eyes).powi(2);
        away(0, 0.0) + away(1, 1.5) + away(2, 0.0) < 64.0 && self.map.chunk([pos[0] >> 4, pos[2] >> 4]).is_some()
    }

    fn click(&mut self, off_hand: bool, block: [i32; 3], face: usize, cursor: [f32; 3]) {
        let Some(player) = &self.player else { return };
        let rules = place::Rules { map: &self.map, facts: &self.facts };
        if !player.sneaking {
            let changes = rules.used(block, player.yaw);
            if !changes.is_empty() {
                self.change(&changes);
                return self.snap(block);
            }
            if self.open_box(block) || self.harvest(block, off_hand) {
                return;
            }
        }
        if self.work_on(block, face, off_hand) {
            return;
        }
        let Some(player) = &self.player else { return };
        let rules = place::Rules { map: &self.map, facts: &self.facts };
        let slot = self.held_slot(off_hand);
        let item = player.items[slot].as_ref();
        let Some(name) = item.and_then(|i| self.facts.block_of(i.id)) else { return };
        let click = Click { sneaking: player.sneaking, block, face, cursor, yaw: player.yaw, pitch: player.pitch };
        let changes = rules.put(name, &click);
        let table = &self.facts.table;
        // Not into the player or a creature.
        let feet = player.position;
        let body = [feet[0] - 0.3, feet[1], feet[2] - 0.3, feet[0] + 0.3, feet[1] + 1.8, feet[2] + 0.3];
        let hit = |(pos, state): &([i32; 3], u16)| {
            let meets = |area: &frost_world::Aabb| {
                (0..3).all(|i| {
                    let low = f64::from(pos[i]);
                    body[i] < low + area[i + 3] - 1e-6 && body[i + 3] > low + area[i] + 1e-6
                })
            };
            let low = pos.map(f64::from);
            let placed = |area: &frost_world::Aabb| self.meets_creature(&std::array::from_fn(|i| area[i] + low[i % 3]));
            table.collision(*state).iter().any(|a| meets(a) || placed(a))
        };
        let hits = changes.first().is_some_and(hit);
        let edit = Edit { map: &mut self.map, facts: &self.facts, nature: &self.nature, boxes: &self.boxes, done: Vec::new() };
        let holds = changes.first().is_none_or(|(pos, state)| edit.stands(*pos, *state) || changes.len() > 1);
        if !holds || hits {
            // The client may have shown it already.
            let old = changes.iter().map(|c| (c.0, self.map.block(c.0).unwrap_or(AIR))).collect::<Vec<_>>();
            return self.show_blocks(&old);
        }
        if !changes.is_empty() {
            self.change(&changes);
            self.spend(slot, None);
        }
    }

    /// After blocks have been set, with what was there before: what is next to them, light, and what the player sees.
    fn settle(&mut self, done: Vec<([i32; 3], u16)>) {
        if done.is_empty() {
            return;
        }
        let table = &self.facts.table;
        let mut edit = Edit { map: &mut self.map, facts: &self.facts, nature: &self.nature, boxes: &self.boxes, done };
        let (mut waits, mut lost) = (Vec::new(), Vec::new());
        let (mut known, mut moved, mut acts) = (HashSet::new(), Vec::new(), Vec::new());
        let mut next = 0;
        while let Some(&(pos, old)) = edit.done.get(next) {
            next += 1;
            let new = edit.map.block(pos).unwrap_or(AIR);
            let joins = table.state(old).collision != table.state(new).collision;
            for near in (0..6).map(|side| beside(pos, side)).chain([pos]) {
                let Some(state) = edit.map.block(near) else { continue };
                if edit.minds(state) {
                    let from = edit.done.len();
                    edit.settle(near);
                    let gone = |d: &&([i32; 3], u16)| {
                        let now = edit.map.block(d.0).unwrap_or(AIR);
                        table.state(d.1).fluid != table.state(now).fluid || now == AIR
                    };
                    lost.extend(edit.done[from..].iter().filter(gone).copied());
                }
                edit.count_distance(near);
                if joins && state != AIR {
                    let rules = place::Rules { map: edit.map, facts: edit.facts };
                    let fitted = rules.fitted(near, &|p| rules.map.block(p).unwrap_or(AIR));
                    if fitted != state && edit.map.block(near) == Some(state) {
                        edit.set(near, fitted);
                    }
                }
                let state = edit.map.block(near).unwrap_or(AIR);
                match edit.fluid(state) {
                    Fluid::None if edit.falls(state) => waits.push((near, false, 2)),
                    Fluid::None => {}
                    fluid => waits.push((near, true, pace(fluid))),
                }
            }
            if old != new {
                waits.extend(edit.watchers(pos).map(|p| (p, false, 2)));
            }
            if edit.stirs(old, new) || edit.boxes.contains_key(&pos) {
                // Dust that only has other power has already told the rest of the dust.
                let dust = [old, new].iter().all(|s| edit.part(*s) == Part::Wire);
                if !dust {
                    known.clear();
                }
                for near in edit.touched(pos).collect::<Vec<_>>() {
                    let part = edit.map.block(near).map_or(Part::None, |s| edit.part(s));
                    if dust && part == Part::Wire {
                        continue;
                    }
                    let from = edit.done.len();
                    match edit.respond(near, &mut known) {
                        Answer::Done => {}
                        Answer::After(ticks) => waits.push((near, false, ticks)),
                        Answer::Act if acts.contains(&near) => {}
                        Answer::Act => acts.push(near),
                    }
                    if part == Part::Opens && edit.done.len() > from {
                        moved.push(near);
                    }
                }
                if edit.part(new) == Part::Button && table.property(new, "powered") == Some("true") {
                    let name = &table.block(new).name;
                    let stone = ["stone_button", "polished_blackstone_button"].contains(&name.as_str());
                    waits.push((pos, false, if stone { 20 } else { 30 }));
                }
            }
        }
        // The first of several changes in one place knows what was there.
        let mut before = HashMap::new();
        for (pos, old) in edit.done {
            before.entry(pos).or_insert(old);
        }
        let mut shown = Vec::new();
        let (mut unlit, mut emptied, mut hoppers) = (Vec::new(), Vec::new(), Vec::new());
        for (pos, old) in before {
            let new = self.map.block(pos).unwrap_or(AIR);
            self.changed.insert([pos[0] >> 4, pos[2] >> 4]);
            if table.block(new).name == "hopper" && !self.boxes.contains_key(&pos) {
                hoppers.push(pos);
            }
            if table.state(old).block != table.state(new).block && self.boxes.contains_key(&pos) {
                emptied.push(pos);
            }
            shown.push((pos, new));
            if light::differs(table, old, new) {
                unlit.push(pos);
            }
        }
        light::update(&mut self.map, table, &unlit, &mut HashSet::new());
        self.show_blocks(&shown);
        for (pos, fluid, ticks) in waits {
            self.wait(pos, fluid, ticks);
        }
        self.shed(&lost);
        for pos in emptied {
            self.empty_box(pos);
        }
        for pos in hoppers {
            self.boxes.extend(Store::new("hopper").map(|b| (pos, b)));
        }
        for pos in moved {
            self.creak(pos);
        }
        for pos in acts {
            self.act(pos);
        }
    }

    fn show_blocks(&self, changes: &[([i32; 3], u16)]) {
        let Some(player) = &self.player else { return };
        for (pos, state) in changes.iter().filter(|c| player.sent.contains(&[c.0[0] >> 4, c.0[2] >> 4])) {
            player.send(&Writer::packet(9).block_pos(*pos).var((*state).into()));
        }
    }

    fn change(&mut self, changes: &[([i32; 3], u16)]) {
        let mut edit =
            Edit { map: &mut self.map, facts: &self.facts, nature: &self.nature, boxes: &self.boxes, done: Vec::new() };
        edit.apply(changes);
        let done = edit.done;
        self.settle(done);
        // Also what did not change: the client may have shown something else already.
        self.show_blocks(&changes.iter().map(|c| (c.0, self.map.block(c.0).unwrap_or(AIR))).collect::<Vec<_>>());
    }

    /// Buckets.
    fn pour(&mut self, off_hand: bool, [yaw, pitch]: [f32; 2]) {
        let Some(player) = &self.player else { return };
        let slot = self.held_slot(off_hand);
        let item = player.items[slot].as_ref();
        let fluid = match item.and_then(|i| self.facts.name("item", i.id)) {
            Some("bucket") => Fluid::None,
            Some("water_bucket") => Fluid::Water,
            Some("lava_bucket") => Fluid::Lava,
            _ => return,
        };
        let table = &self.facts.table;
        let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
        let way = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
        let eyes = [player.position[0], player.position[1] + player.eyes(), player.position[2]];
        let is_source =
            |s: u16| s == self.nature.source(table.state(s).fluid) || table.property(s, "waterlogged") == Some("true");
        // In small steps, which is exact enough for the shapes of blocks.
        let mut last = eyes.map(|v| v.floor() as i32);
        let steps = (0..5 * 64).map(|i| std::array::from_fn(|k| eyes[k] + way[k] * f64::from(i) / 64.0));
        let mut found = None;
        for point in steps {
            let point: [f64; 3] = point;
            let pos = point.map(|v| v.floor() as i32);
            let Some(state) = self.map.block(pos) else { return };
            let inside = |b: &frost_world::Aabb| (0..3).all(|k| (b[k]..=b[k + 3]).contains(&(point[k] - f64::from(pos[k]))));
            let takes = fluid == Fluid::None && table.state(state).fluid != Fluid::None && is_source(state);
            if takes || table.outline(state).iter().any(inside) {
                found = Some((pos, state, last));
                break;
            }
            if pos != last {
                last = pos;
            }
        }
        let Some((pos, state, before)) = found else { return };
        let wet = |state: u16, value: &str| table.with(state, "waterlogged", value);
        let change = if fluid == Fluid::None {
            let dry = if table.property(state, "waterlogged").is_some() { wet(state, "false") } else { AIR };
            (table.state(state).fluid != Fluid::None).then_some((pos, dry))
        } else if fluid == Fluid::Water && table.property(state, "waterlogged") == Some("false") {
            Some((pos, wet(state, "true")))
        } else {
            let to = if table.state(state).is(flags::REPLACEABLE) { pos } else { before };
            let free = self.map.block(to).is_some_and(|s| table.state(s).is(flags::REPLACEABLE));
            free.then(|| (to, self.nature.source(fluid)))
        };
        if let Some(change) = change {
            let left = match (fluid, table.state(state).fluid) {
                (Fluid::None, Fluid::Lava) => "lava_bucket",
                (Fluid::None, _) => "water_bucket",
                _ => "bucket",
            };
            let left = self.facts.item(left, 1);
            self.change(&[change]);
            self.spend(slot, left);
        }
    }

    /// The item of a block comes into the hand.
    fn pick(&mut self, pos: [i32; 3]) {
        let state = self.map.block(pos).unwrap_or(AIR);
        let item = self.facts.item_for(&self.facts.table.block(state).name);
        let (Some(player), Some(id), CREATIVE) = (&mut self.player, item, self.mode) else { return };
        match (0..9).find(|i| player.items[HOTBAR + i].as_ref().is_some_and(|i| i.id == id)) {
            Some(slot) => player.slot = slot,
            None => {
                player.items[HOTBAR + player.slot] = Some(Item { id, count: 1, ..Item::default() });
                player.show_items();
            }
        }
        player.send(&Writer::packet(108).var(player.slot as i32));
    }

    /// Returns what to say about it.
    fn command(&mut self, text: &str) -> String {
        let mut words: Vec<&str> = text.split_whitespace().collect();
        let Some(player) = &mut self.player else { return String::new() };
        if matches!(words.first(), Some(&("gamemode" | "give" | "tp"))) {
            // There is only one player who can be meant.
            words.retain(|w| !matches!(*w, "@s" | "@p" | "@a") && *w != player.name);
        }
        match words[..] {
            ["gamemode", mode] if MODES.contains(&mode) => {
                self.mode = MODES.iter().position(|m| *m == mode).unwrap_or(0) as u8;
                player.flying = self.mode == SPECTATOR || (self.mode == CREATIVE && player.flying);
                player.send(&Writer::packet(40).u8(3).f32(self.mode.into()));
                player.show_abilities(self.mode);
                format!("Game mode: {mode}")
            }
            ["difficulty", level] if DIFFICULTIES.contains(&level) => {
                self.difficulty = DIFFICULTIES.iter().position(|d| *d == level).unwrap_or(0) as u8;
                format!("Difficulty: {level}")
            }
            ["give", what] | ["give", what, _] => {
                let count = words.get(2).map_or(Some(1), |c| c.parse().ok()).filter(|c| (1..=6400).contains(c));
                let Some(mut item) = count.and_then(|c| self.facts.item(what.trim_start_matches("minecraft:"), c)) else {
                    return "Write it as: give item count".into();
                };
                bag::give(&self.facts, &mut player.items, player.slot, &mut item);
                self.show_window();
                format!("Given: {what}")
            }
            ["time", "set", when] => {
                let named = [("day", 1000), ("noon", 6000), ("night", 13000), ("midnight", 18000)];
                let time = named.iter().find(|n| n.0 == when).map(|n| n.1).or_else(|| when.parse().ok().filter(|t| *t >= 0));
                let Some(time) = time else { return format!("{when} is no time.") };
                // The same day, or the next one if that time is over.
                let day = self.clock.div_euclid(24000) * 24000;
                self.clock = if day + time < self.clock { day + 24000 + time } else { day + time };
                self.show_time();
                format!("Time: {time}")
            }
            ["weather", kind] | ["weather", kind, _] => {
                let seconds = words.get(2).map(|s| s.parse().ok().filter(|s| (1..=1_000_000).contains(s)));
                if seconds == Some(None) || !self.set_weather(kind, seconds.flatten()) {
                    return "Write it as: weather clear, rain or thunder, and the seconds if you like".into();
                }
                format!("Weather: {kind}")
            }
            ["tp", x, y, z] => {
                let Some(to) = spot(player.position, [x, y, z]) else {
                    return "Write it as: tp x y z".into();
                };
                player.place(to);
                self.moved();
                format!("Teleported to {:.1} {:.1} {:.1}", to[0], to[1], to[2])
            }
            ["summon", name] | ["summon", name, _] => {
                let count = words.get(2).map_or(Some(1), |c| c.parse().ok()).filter(|c| (1..=100).contains(c));
                let name = name.trim_start_matches("minecraft:");
                match count.map(|c| self.summon(name, c)) {
                    Some(true) => format!("Summoned: {name}"),
                    _ => "Write it as: summon kind count".into(),
                }
            }
            ["setblock", x, y, z, state] => {
                match spot(player.position, [x, y, z]).map(|at| at.map(|v| v.floor() as i32)) {
                    Some(at) if self.set_block(at, state) => format!("Set: {state}"),
                    _ => "Write it as: setblock x y z block".into(),
                }
            }
            ["gamerule", "random_tick_speed", speed] => match speed.parse().ok().filter(|s| *s <= 4096) {
                Some(speed) => {
                    self.growth.speed = speed;
                    format!("Until you leave, {speed} blocks of each section grow in a tick")
                }
                None => format!("{speed} is no number up to 4096."),
            },
            ["seed"] => format!("Seed: {}", self.works.maker.seed),
            _ => "Frost's own worlds know: gamemode, difficulty, give, summon, setblock, time set, tp, weather, gamerule random_tick_speed and seed.".into(),
        }
    }

    // ---- Saving

    fn player_file(&self, player: &Player) -> PathBuf {
        let hex: String = player.id.iter().map(|b| format!("{b:02x}")).collect();
        let name = format!("{}-{}-{}-{}-{}.dat", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]);
        self.folder.join("players/data").join(name)
    }

    /// Gives a player what was saved.
    fn recall(&self, player: &mut Player) {
        let saved = match save::read(&self.player_file(player)) {
            Ok(Some(saved)) => saved,
            Ok(None) => return,
            Err(e) => return eprintln!("The player starts anew: {e}"),
        };
        let floats = |key: &str| saved.get(key).map_or(&[][..], Nbt::list).iter().filter_map(Nbt::float).collect::<Vec<_>>();
        if let Ok(position) = <[f64; 3]>::try_from(floats("Pos")) {
            player.position = position;
        }
        if let [yaw, pitch] = floats("Rotation")[..] {
            (player.yaw, player.pitch) = (yaw as f32, pitch as f32);
        }
        player.flying = saved.get("abilities").and_then(|a| a.get("flying")).and_then(Nbt::int) == Some(1);
        player.slot = saved.get("SelectedItemSlot").and_then(Nbt::int).unwrap_or(0).clamp(0, 8) as usize;
        if let Some(body) = saved.get("frost_body") {
            player.body = Body::read(body);
        }
        for (slot, item) in
            saved.get("frost_items").map_or(&[][..], Nbt::list).iter().filter_map(|i| save::read_item(i, &self.facts))
        {
            if let Some(place) = player.items.get_mut(slot) {
                *place = Some(item);
            }
        }
    }

    fn save_creatures(&mut self, papers: &mut Papers) {
        let one = |(pos, all): ([i32; 2], Vec<Nbt>)| {
            let nbt = compound([
                ("DataVersion", Nbt::Int(save::DATA_VERSION)),
                ("Position", Nbt::Ints(pos.into())),
                ("Entities", Nbt::List(all)),
            ]);
            (pos, nbt)
        };
        papers.add(&self.works.homes, self.housed().into_iter().map(one).collect());
        self.homes = self.creatures.iter().map(|c| chunk_of(c.body.position.into())).collect();
        self.parting = std::mem::take(&mut self.leaving);
    }

    fn save_player(&self, player: &Player) -> (PathBuf, Nbt) {
        let floats = |all: &[f64]| Nbt::List(all.iter().map(|v| Nbt::Float(*v)).collect());
        let items = player.items.iter().enumerate();
        let items = items.filter_map(|(slot, item)| Some(save::item(item.as_ref()?, slot, &self.facts))).collect();
        let id = player.id.as_chunks::<4>().0.iter().map(|b| i32::from_be_bytes(*b)).collect();
        let saved = compound([
            ("DataVersion", Nbt::Int(save::DATA_VERSION)),
            ("UUID", Nbt::Ints(id)),
            ("Pos", floats(&player.position)),
            ("Rotation", floats(&[player.yaw.into(), player.pitch.into()])),
            ("Dimension", Nbt::String("minecraft:overworld".into())),
            ("playerGameType", Nbt::Int(self.mode.into())),
            ("SelectedItemSlot", Nbt::Int(player.slot as i64)),
            ("abilities", compound([("flying", Nbt::Int(player.flying.into())), ("mayfly", Nbt::Int(1))])),
            ("frost_items", Nbt::List(items)),
            ("frost_body", player.body.save()),
        ]);
        (self.player_file(player), saved)
    }

    fn save_level(&self) -> [(PathBuf, Nbt); 3] {
        let text = |value: &str| Nbt::String(value.to_owned());
        let name = self.folder.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let version = compound([
            ("Id", Nbt::Int(save::DATA_VERSION)),
            ("Name", text(&frost_net::version().name)),
            ("Series", text("main")),
            ("Snapshot", Nbt::Int(0)),
        ]);
        let spawn = compound([
            ("pos", Nbt::Ints(self.spawn.into())),
            ("dimension", text("minecraft:overworld")),
            ("yaw", Nbt::Float(0.0)),
            ("pitch", Nbt::Float(0.0)),
        ]);
        let hard = compound([
            ("difficulty", text(DIFFICULTIES[usize::from(self.difficulty)])),
            ("hardcore", Nbt::Int(self.hardcore.into())),
            ("locked", Nbt::Int(0)),
        ]);
        let data = compound([
            ("DataVersion", Nbt::Int(save::DATA_VERSION)),
            ("version", Nbt::Int(19133)),
            ("Version", version),
            ("LevelName", Nbt::String(name)),
            ("GameType", Nbt::Int(self.mode.into())),
            ("LastPlayed", Nbt::Int(now())),
            ("Time", Nbt::Int(self.time)),
            ("spawn", spawn),
            ("difficulty_settings", hard),
            ("initialized", Nbt::Int(1)),
            ("allowCommands", Nbt::Int(self.commands.into())),
            ("ServerBrands", Nbt::List(vec![text("frost")])),
        ]);
        let clock = compound([("minecraft:overworld", compound([("total_ticks", Nbt::Int(self.clock))]))]);
        let clocks = compound([("DataVersion", Nbt::Int(save::DATA_VERSION)), ("data", clock)]);
        let place = |name: &str| self.folder.join(name);
        [
            (place("level.dat"), compound([("Data", data)])),
            (place("data/minecraft/world_clocks.dat"), clocks),
            self.weather.save(&self.folder),
        ]
    }

    /// Waits until everything of the last saving is on the disk.
    fn saved(&mut self) -> Result<(), String> {
        if let Some(writer) = self.writer.take() {
            writer.join().unwrap_or_else(|_| Err("The world cannot be saved.".into()))?;
        }
        self.writing.clear();
        // A chunk that is just being read may still come with what was in its file before.
        for (pos, all) in self.parting.drain().filter(|(p, _)| self.coming.contains(p)) {
            self.leaving.entry(pos).or_insert(all);
        }
        Ok(())
    }

    /// Notes everything that has changed. A thread of its own writes it, because disks can be slow.
    fn save(&mut self) -> Result<(), String> {
        self.saved()?;
        // Blocks on their way are nowhere.
        self.finish_pushes(true);
        let mut papers = Papers { time: self.time, ..Papers::default() };
        let mut ticks: HashMap<[i32; 2], Vec<Tick>> = HashMap::new();
        for &(when, _, _, pos, fluid) in &self.pending {
            let Some(state) = self.map.block(pos) else { continue };
            let name = match (fluid, self.facts.table.state(state).fluid) {
                (true, Fluid::Lava) => "lava",
                (true, _) => "water",
                _ => &self.facts.table.block(state).name,
            };
            let tick = Tick { pos, left: when - self.time, fluid, name: format!("minecraft:{name}") };
            ticks.entry([pos[0] >> 4, pos[2] >> 4]).or_default().push(tick);
        }
        let mut boxes: HashMap<[i32; 2], Vec<Nbt>> = HashMap::new();
        for (pos, store) in &self.boxes {
            let name = &self.facts.table.block(self.map.block(*pos).unwrap_or(AIR)).name;
            boxes.entry([pos[0] >> 4, pos[2] >> 4]).or_default().push(store.save(*pos, name, &self.facts));
        }
        for pos in &self.changed {
            if let Some(chunk) = self.map.chunk(*pos) {
                let (ticks, boxes) = (ticks.remove(pos).unwrap_or_default(), boxes.remove(pos).unwrap_or_default());
                papers.lands.push((*pos, chunk.clone(), ticks, boxes));
            }
        }
        // They stay in the memory until they are written, so that nobody reads what was there before.
        self.writing = std::mem::take(&mut self.changed);
        self.save_creatures(&mut papers);
        papers.files.extend(self.player.as_ref().map(|p| self.save_player(p)));
        let lying = self.lying.iter().map(|t| t.save(&self.facts)).collect();
        papers.files.push((self.folder.join(LYING), compound([("items", Nbt::List(lying))])));
        papers.files.extend(self.save_level());
        let works = Arc::clone(&self.works);
        let write = move || papers.write(&works);
        self.writer = Some(std::thread::Builder::new().name("writer".into()).spawn(write).map_err(|e| e.to_string())?);
        Ok(())
    }
}

/// Dry land near the middle of the world, or the middle.
// shortcut: Minecraft looks for a fitting climate first, so with the same seed it begins somewhere else.
/// On the ground, not on a tree.
fn clear_place(works: &Works, pos: [i32; 2], memory: &mut Memory) -> Option<[i32; 3]> {
    let ((chunk, ..), _) = works.grown(pos, memory);
    let table = &works.facts.table;
    (0..256).map(|i| (i + 136) % 256).find_map(|i| {
        let state = |y: usize| chunk.sections[y / 16].blocks.get((y % 16) << 8 | i);
        let y = (0..works.count() * 16).rev().find(|y| !table.state(state(*y)).is(flags::REPLACEABLE))?;
        let name = &table.block(state(y)).name;
        let tree = ["leaves", "logs"].iter().any(|tag| works.facts.tagged("block", tag, name));
        let place = [pos[0] * 16 + (i & 15) as i32, y as i32 + works.maker.heights[0] + 1, pos[1] * 16 + (i >> 4) as i32];
        (table.is_full(state(y), 1) && !tree).then_some(place)
    })
}

fn first_place(works: &Works) -> [i32; 3] {
    let mut memory = works.maker.memory();
    let mut best = None;
    for round in 0..8 {
        for (x, z) in (-round..=round).flat_map(|x: i32| (-round..=round).map(move |z: i32| (x, z))) {
            if x.abs().max(z.abs()) != round {
                continue;
            }
            // Every fourth chunk, because an ocean does not end after one.
            let pos = [x * 4, z * 4];
            let (chunk, _) = works.bare(pos, &mut memory);
            let top = (0..works.count() * 16).rev().find_map(|y| {
                let state = chunk.sections[y / 16].blocks.get(Blocks::index(8, y % 16, 8));
                (state != AIR).then_some((y as i32 + works.maker.heights[0], state))
            });
            let Some((y, state)) = top else { continue };
            if works.facts.table.is_full(state, 1)
                && y >= 62
                && let Some(place) = clear_place(works, pos, &mut memory)
            {
                return place;
            }
            best = best.or(Some([pos[0] * 16 + 8, y + 1, pos[1] * 16 + 8]));
        }
    }
    best.unwrap_or([0, 100, 0])
}

/// The number for a seed that a player has written: a number stands for itself, other words for the one that Java gives them.
pub fn seed(text: &str) -> i64 {
    let text = text.trim();
    let word = || text.encode_utf16().fold(0_i32, |all, unit| all.wrapping_mul(31).wrapping_add(unit.into()));
    if text.is_empty() {
        // Different each time: the standard library mixes every hasher with random numbers.
        use std::hash::BuildHasher;
        return std::hash::RandomState::new().hash_one(now()) as i64;
    }
    text.parse().unwrap_or_else(|_| word().into())
}

/// Whether a folder has a world of this server.
pub fn is_ours(world: &Path) -> bool {
    let level = save::read(&world.join("level.dat")).ok().flatten();
    let brands = level.as_ref().and_then(|l| l.get("Data")?.get("ServerBrands"));
    brands.is_some_and(|b| b.list().iter().any(|b| b.str() == Some("frost")))
}

#[cfg(test)]
mod tests {
    use super::{ideas, spot};

    #[test]
    fn commands_are_completed_and_places_understood() {
        let items = ["stone", "stick", "apple"].map(String::from);
        let ask = |text: &str| ideas(|kind| if kind == "item" { &items } else { &[] }, text);
        assert_eq!(ask("/gamemode s"), (10, vec!["spectator", "survival"]));
        assert_eq!(ask("/give @s minecraft:st"), (9, vec!["stick", "stone"]));
        assert_eq!(ask("/seed ").1, [""; 0]);
        assert_eq!(spot([1.0, 2.0, 3.0], ["~", "~-2.5", "7"]), Some([1.0, -0.5, 7.0]));
        assert_eq!(spot([0.0; 3], ["1", "up", "1"]), None);
    }
}
