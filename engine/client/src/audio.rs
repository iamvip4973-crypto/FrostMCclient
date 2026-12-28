//! Plays sounds. Everything slow happens on a thread of its own: reading files, decoding and talking to the device.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use frost_assets::Pack;
use glam::{DVec3, Vec3};
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::sound::streaming::{StreamingSoundData, StreamingSoundHandle};
use kira::sound::{FromFileError, PlaybackState};
use kira::track::MainTrackBuilder;
use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Tween};
use serde_json::Value;

use crate::facts::local;
use crate::files::Files;

/// The volumes that a player can set, in the order of their ids in the protocol.
pub const SOURCES: [&str; 11] =
    ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient", "voice", "ui"];
const MUSIC: u8 = 1;
/// As many as Minecraft plays at once.
const MOST: usize = 247;
/// Seconds of decoded sounds that are kept, about 350 KB each.
const KEPT: f32 = 120.0;
const GAP: Duration = Duration::from_millis(60);

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    At(DVec3),
    /// Goes with an entity.
    With(i32),
    /// In the head of the player, such as clicks and music.
    Here,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Noise {
    pub name: String,
    pub at: Place,
    /// Place in [`SOURCES`].
    pub source: u8,
    pub volume: f32,
    pub pitch: f32,
}

/// What the ears of the player are like in this tick.
#[derive(Clone, Debug, Default)]
pub struct Ears {
    pub eyes: DVec3,
    pub right: Vec3,
    /// Where things are that may make sounds.
    pub places: HashMap<i32, DVec3>,
    /// Sounds that go on as long as they are listed, with volume and pitch.
    pub loops: Vec<Noise>,
    /// The music that fits, and the least and longest pause before it in ticks.
    pub music: Option<(String, [u32; 2])>,
    pub paused: bool,
}

pub enum Order {
    Play(Noise),
    Hear(Box<Ears>),
    /// Stops what fits. `None` fits everything.
    Stop {
        name: Option<String>,
        source: Option<u8>,
    },
    Volumes([f32; 11]),
    /// Sounds of mods and resource packs. Of these the last one counts most.
    Wear {
        jar: PathBuf,
        mods: Vec<PathBuf>,
        packs: Vec<PathBuf>,
    },
    /// Answers with one line for each sound since the last question.
    Report(Sender<Vec<String>>),
}

/// One file that a sound can be.
#[derive(Clone, Debug, PartialEq)]
struct Choice {
    file: String,
    volume: f32,
    pitch: f32,
    /// Blocks at which it is silent.
    reach: f32,
    stream: bool,
}

/// Picks one of the files of a sound. `random` gives 0 to 1.
fn choose(list: &Value, name: &str, random: &mut impl FnMut() -> f32) -> Option<Choice> {
    let mut choice = Choice { file: String::new(), volume: 1.0, pitch: 1.0, reach: 16.0, stream: false };
    let mut name = local(name).to_owned();
    // Some name another sound instead of a file.
    for _ in 0..8 {
        let files = list[&name]["sounds"].as_array()?;
        let weight = |f: &Value| f["weight"].as_f64().unwrap_or(1.0) as f32;
        let mut left = random() * files.iter().map(weight).sum::<f32>();
        let file = files.iter().find(|f| {
            left -= weight(f);
            left < 0.0
        });
        let file = file.or(files.last())?;
        let number = |key: &str, default: f32| file[key].as_f64().map_or(default, |v| v as f32);
        choice.volume *= number("volume", 1.0);
        choice.pitch *= number("pitch", 1.0);
        choice.reach = number("attenuation_distance", 16.0);
        choice.stream = file["stream"] == true;
        let next = local(file.as_str().or(file["name"].as_str())?).to_owned();
        if file["type"] != "event" {
            choice.file = next;
            return Some(choice);
        }
        name = next;
    }
    None
}

/// Adds what a mod or a resource pack says about sounds. `space` is the namespace of its list.
fn add_sounds(list: &mut Value, space: &str, own: &Value) {
    for (name, event) in own.as_object().into_iter().flatten() {
        let id = format!("{space}:{name}");
        let known = &mut list[local(&id)];
        match known["sounds"].as_array_mut().filter(|_| event["replace"] != true) {
            Some(sounds) => sounds.extend(event["sounds"].as_array().into_iter().flatten().cloned()),
            None => *known = event.clone(),
        }
    }
}

/// How loud something is, 0 to 1, and how far to the right, -1 to 1.
fn heard(eyes: DVec3, right: Vec3, at: Option<DVec3>, reach: f32) -> (f32, f32) {
    let Some(at) = at else { return (1.0, 0.0) };
    let way = (at - eyes).as_vec3();
    let distance = way.length();
    // Close to the head there is no side.
    let side = way.dot(right) / distance.max(1.0);
    ((1.0 - distance / reach.max(0.01)).clamp(0.0, 1.0), side.clamp(-1.0, 1.0))
}

fn decibels(gain: f32) -> f32 {
    if gain <= 0.001 { -60.0 } else { 20.0 * gain.log10() }
}

enum Handle {
    Short(StaticSoundHandle),
    Long(Box<StreamingSoundHandle<FromFileError>>),
}

impl Handle {
    fn state(&self) -> PlaybackState {
        match self {
            Self::Short(h) => h.state(),
            Self::Long(h) => h.state(),
        }
    }

    fn set(&mut self, gain: f32, side: f32, tween: Tween) {
        match self {
            Self::Short(h) => {
                h.set_volume(decibels(gain), tween);
                h.set_panning(side, tween);
            }
            Self::Long(h) => {
                h.set_volume(decibels(gain), tween);
                h.set_panning(side, tween);
            }
        }
    }

    fn pitch(&mut self, pitch: f32, tween: Tween) {
        match self {
            Self::Short(h) => h.set_playback_rate(f64::from(pitch), tween),
            Self::Long(h) => h.set_playback_rate(f64::from(pitch), tween),
        }
    }

    fn pause(&mut self, pause: bool) {
        match (self, pause) {
            (Self::Short(h), true) => h.pause(Tween::default()),
            (Self::Short(h), false) => h.resume(Tween::default()),
            (Self::Long(h), true) => h.pause(Tween::default()),
            (Self::Long(h), false) => h.resume(Tween::default()),
        }
    }

    fn stop(&mut self, tween: Tween) {
        match self {
            Self::Short(h) => h.stop(tween),
            Self::Long(h) => h.stop(tween),
        }
    }
}

struct Playing {
    noise: Noise,
    choice: Choice,
    handle: Handle,
    /// Goes on for as long as it is wanted. 0 to 1 while it comes and goes.
    looped: Option<f32>,
    /// Last gain and side, to leave the device alone when nothing changes.
    last: (f32, f32),
}

struct Player {
    manager: AudioManager<DefaultBackend>,
    files: Files,
    /// Of Minecraft alone, and together with mods and resource packs.
    usual: Value,
    list: Value,
    pack: Option<Pack>,
    /// Decoded short sounds. They share their data with what is playing.
    known: HashMap<String, Option<StaticSoundData>>,
    playing: Vec<Playing>,
    volumes: [f32; 11],
    ears: Ears,
    /// Ticks until the next piece of music.
    pause: Option<u32>,
    seed: u32,
    report: Vec<String>,
}

fn tween(duration: Duration) -> Tween {
    Tween { duration, ..Tween::default() }
}

impl Player {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1 << 24) as f32
    }

    fn place(&self, place: &Place) -> Option<Option<DVec3>> {
        match place {
            Place::At(at) => Some(Some(*at)),
            Place::With(id) => self.ears.places.get(id).map(|at| Some(*at)),
            Place::Here => Some(None),
        }
    }

    fn volume(&self, source: u8) -> f32 {
        let own = if source == 0 { 1.0 } else { self.volumes.get(usize::from(source)).copied().unwrap_or(1.0) };
        self.volumes[0] * own
    }

    fn play(&mut self, noise: Noise, looped: bool) {
        self.playing.retain(|p| p.handle.state() != PlaybackState::Stopped);
        let mut seed = self.seed;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        let choice = choose(&self.list, &noise.name, &mut random);
        self.seed = seed;
        let Some(choice) = choice else {
            self.note(&noise, "no such sound");
            return;
        };
        let Some(at) = self.place(&noise.at) else {
            self.note(&noise, "its entity is not there");
            return;
        };
        let loudness = noise.volume * choice.volume;
        let (near, side) = heard(self.ears.eyes, self.ears.right, at, choice.reach * loudness.max(1.0));
        let gain = near * loudness.min(1.0) * self.volume(noise.source);
        if near <= 0.0 || self.playing.len() >= MOST {
            self.note(&noise, if near <= 0.0 { "too far" } else { "too many" });
            return;
        }
        let path = format!("sounds/{}.ogg", choice.file);
        let start = if looped { 0.0 } else { gain };
        let pitch = f64::from((noise.pitch * choice.pitch).clamp(0.5, 2.0));
        let handle = if choice.stream {
            let Some(file) = self.file(&path) else { return self.note(&noise, "no file") };
            let sound = StreamingSoundData::from_cursor(Cursor::new(file)).map_err(|e| e.to_string());
            sound.and_then(|s| {
                let s = s.volume(decibels(start)).panning(side).playback_rate(pitch);
                let s = if looped { s.loop_region(..) } else { s };
                self.manager.play(s).map(|h| Handle::Long(Box::new(h))).map_err(|e| e.to_string())
            })
        } else {
            if !self.known.contains_key(&choice.file) {
                let sound = self.file(&path).and_then(|f| StaticSoundData::from_cursor(Cursor::new(f)).ok());
                // What is playing keeps its own share of the data.
                let kept: f32 = self.known.values().flatten().map(|s| s.duration().as_secs_f32()).sum();
                if kept > KEPT {
                    self.known.clear();
                }
                self.known.insert(choice.file.clone(), sound);
            }
            let Some(Some(s)) = self.known.get(&choice.file) else {
                return self.note(&noise, "no file");
            };
            let s = s.volume(decibels(start)).panning(side).playback_rate(pitch);
            let s = if looped { s.loop_region(..) } else { s };
            self.manager.play(s).map(Handle::Short).map_err(|e| e.to_string())
        };
        match handle {
            Ok(handle) => {
                self.note(&noise, &format!("{} gain {gain:.2} side {side:.2}", choice.file));
                let looped = looped.then_some(0.0);
                self.playing.push(Playing { noise, choice, handle, looped, last: (start, side) });
            }
            Err(error) => self.note(&noise, &error),
        }
    }

    fn wear(&mut self, jar: &Path, mods: &[PathBuf], packs: &[PathBuf]) {
        // What is wrong with one of them is said where the pictures are loaded.
        self.pack = Pack::open(jar, mods).ok();
        self.list.clone_from(&self.usual);
        self.known.clear();
        if let Some(pack) = &mut self.pack {
            packs.iter().for_each(|p| drop(pack.put_on(p)));
            for (space, own) in pack.every_json_of("sounds.json") {
                add_sounds(&mut self.list, &space, &own);
            }
        }
    }

    /// A file of a sound, from a resource pack or from Minecraft.
    fn file(&mut self, name: &str) -> Option<Vec<u8>> {
        let own = self.pack.as_mut().and_then(|p| p.read(name));
        own.or_else(|| std::fs::read(self.files.path(name)?).ok())
    }

    fn note(&mut self, noise: &Noise, text: &str) {
        // Only scripts ask for it.
        if self.report.len() < 1000 {
            self.report.push(format!("{} ({}): {text}", noise.name, SOURCES[usize::from(noise.source).min(10)]));
        }
    }

    /// Once in each tick.
    fn hear(&mut self, ears: Ears) {
        if ears.paused != self.ears.paused {
            for p in self.playing.iter_mut().filter(|p| p.noise.source != MUSIC && p.noise.source != 10) {
                p.handle.pause(ears.paused);
            }
        }
        self.ears = ears;
        if self.ears.paused {
            return;
        }
        let wanted = self.ears.loops.clone();
        for noise in wanted {
            let known =
                self.playing.iter_mut().find(|p| p.looped.is_some() && p.noise.name == noise.name && p.noise.at == noise.at);
            match known {
                Some(known) => {
                    if (known.noise.pitch - noise.pitch).abs() > 0.01 {
                        known.handle.pitch((noise.pitch * known.choice.pitch).clamp(0.5, 2.0), tween(GAP));
                    }
                    known.noise = noise;
                }
                None => self.play(noise, true),
            }
        }
        let volumes: Vec<f32> = (0..11).map(|s| self.volume(s)).collect();
        for p in &mut self.playing {
            let at = match &p.noise.at {
                Place::At(at) => Some(*at),
                Place::Here => None,
                Place::With(id) => match self.ears.places.get(id) {
                    Some(at) => Some(*at),
                    // It has gone, so the sound stays where it was. What goes on forever ends.
                    None if p.looped.is_none() => continue,
                    None => None,
                },
            };
            let loudness = p.noise.volume * p.choice.volume;
            let (near, side) = heard(self.ears.eyes, self.ears.right, at, p.choice.reach * loudness.max(1.0));
            let mut gain = near * loudness.min(1.0) * volumes[usize::from(p.noise.source).min(10)];
            if let Some(fade) = &mut p.looped {
                let stays = self.ears.loops.iter().any(|l| l.name == p.noise.name && l.at == p.noise.at);
                *fade = (*fade + if stays { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
                gain *= *fade;
                if !stays && *fade <= 0.0 {
                    p.handle.stop(tween(GAP));
                    continue;
                }
            }
            if (gain - p.last.0).abs() > 0.004 || (side - p.last.1).abs() > 0.01 {
                p.last = (gain, side);
                p.handle.set(gain, side, tween(GAP));
            }
        }
        self.playing.retain(|p| p.handle.state() != PlaybackState::Stopped);
        self.music();
    }

    fn music(&mut self) {
        if self.playing.iter().any(|p| p.noise.source == MUSIC) {
            self.pause = None;
            return;
        }
        let Some((name, [least, most])) = self.ears.music.clone() else { return };
        let pause = match self.pause {
            Some(pause) => pause.min(most),
            None => least + (self.random() * most.saturating_sub(least) as f32) as u32,
        };
        self.pause = pause.checked_sub(1);
        if pause == 0 {
            self.play(Noise { name, at: Place::Here, source: MUSIC, volume: 1.0, pitch: 1.0 }, false);
        }
    }

    fn run(mut self, orders: &Receiver<Order>) {
        while let Ok(order) = orders.recv() {
            match order {
                Order::Play(noise) => self.play(noise, false),
                Order::Hear(ears) => self.hear(*ears),
                Order::Stop { name, source } => {
                    for p in &mut self.playing {
                        let fits = name.as_ref().is_none_or(|n| local(n) == local(&p.noise.name));
                        if fits && source.is_none_or(|s| s == p.noise.source) {
                            p.handle.stop(tween(GAP));
                        }
                    }
                }
                Order::Volumes(volumes) => self.volumes = volumes,
                Order::Wear { jar, mods, packs } => self.wear(&jar, &mods, &packs),
                Order::Report(answer) => drop(answer.send(std::mem::take(&mut self.report))),
            }
        }
    }
}

/// The way to the thread that plays. Without sound files or a device the game is silent.
pub struct Audio {
    orders: Option<Sender<Order>>,
}

impl Audio {
    pub fn open(files: Option<&Files>, volumes: [f32; 11]) -> Self {
        let Some(files) = files.cloned() else { return Self { orders: None } };
        let loaded = files.path("sounds.json").ok_or("the index has no sounds.json".to_owned()).and_then(|list| {
            let list = serde_json::from_str(&crate::facts::read(&list)?).map_err(|e| format!("sounds.json: {e}"))?;
            Ok((files, list))
        });
        let (files, list) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                eprintln!("no sound: {error}");
                return Self { orders: None };
            }
        };
        let (orders, received) = channel();
        let work = move || {
            let settings = AudioManagerSettings {
                main_track_builder: MainTrackBuilder::new().sound_capacity(MOST + 8),
                ..AudioManagerSettings::default()
            };
            match AudioManager::<DefaultBackend>::new(settings) {
                Ok(manager) => {
                    let player = Player {
                        manager,
                        files,
                        usual: Value::clone(&list),
                        list,
                        pack: None,
                        known: HashMap::new(),
                        playing: Vec::new(),
                        volumes,
                        ears: Ears::default(),
                        pause: Some(100),
                        seed: std::process::id(),
                        report: Vec::new(),
                    };
                    player.run(&received);
                }
                Err(error) => eprintln!("no sound: {error}"),
            }
        };
        let started = std::thread::Builder::new().name("audio".into()).spawn(work);
        Self { orders: started.ok().map(|_| orders) }
    }

    pub fn send(&self, order: Order) {
        if let Some(orders) = &self.orders {
            // The thread has ended if there is no device.
            let _ = orders.send(order);
        }
    }

    pub fn report(&self) -> Vec<String> {
        let (answer, lines) = channel();
        self.send(Order::Report(answer));
        lines.recv_timeout(Duration::from_secs(5)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sound_is_one_of_its_files_by_weight() {
        let list = json!({
            "a": {"sounds": ["x", {"name": "minecraft:y", "weight": 3, "volume": 0.5, "stream": true}]},
            "b": {"sounds": [{"name": "a", "type": "event", "pitch": 2.0, "volume": 0.5}]},
            "c": {"sounds": [{"name": "c", "type": "event"}]},
        });
        assert_eq!(choose(&list, "minecraft:a", &mut || 0.2).unwrap().file, "x");
        let y = choose(&list, "a", &mut || 0.3).unwrap();
        assert_eq!((y.file.as_str(), y.volume, y.stream), ("y", 0.5, true));
        let b = choose(&list, "b", &mut || 0.9).unwrap();
        assert_eq!((b.file.as_str(), b.volume, b.pitch), ("y", 0.25, 2.0));
        assert_eq!(choose(&list, "c", &mut || 0.0), None, "a circle ends");
        assert_eq!(choose(&list, "nothing", &mut || 0.0), None);
    }

    #[test]
    fn far_sounds_are_quiet_and_come_from_their_side() {
        let hear = |at| heard(DVec3::ZERO, Vec3::X, Some(at), 16.0);
        assert_eq!(hear(DVec3::X * 8.0), (0.5, 1.0));
        assert_eq!(hear(DVec3::NEG_X * 4.0), (0.75, -1.0));
        assert_eq!(hear(DVec3::Z * 20.0), (0.0, 0.0));
        assert_eq!(heard(DVec3::ZERO, Vec3::X, None, 16.0), (1.0, 0.0));
    }
}
