//! Minecraft's own client as a guest: it runs without a window next to Frost, hears what the server says to Frost, and
//! runs the player's mods. What they draw comes here. Each loader has a guest of its own. The other end is `engine/guest`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

use frost_net::{Event, Nbt, Reader, V26_1, V26_2, V26_3, V26_4, Writer, before};
use frost_render::Overlay;
use frost_resolver::Loader;
use glam::Vec3;
use winit::keyboard::KeyCode;

use crate::game::{Game, Player};
use crate::hints::Hints;
use crate::keys::Bind;
use crate::loaders;
use crate::screen::Held;
use crate::worlds::{self, Tools};

/// Not everything that the loaders write there is of use, so each has its own.
fn folder_of(loader: Loader) -> &'static str {
    match loader {
        Loader::Fabric => "guest",
        Loader::NeoForge => "guest-neoforge",
        Loader::Forge => "guest-forge",
        Loader::Quilt => "guest-quilt",
    }
}

macro_rules! sources {
    ($($file:literal)*) => { [$(($file, include_str!(concat!("../../guest/", $file)))),*] };
}

/// Goes into the guest as well, to be asked with mods of NeoForge or Forge.
const READER: &str = "mod/dev/frostclient/guest/FrostPrepare.java";

/// Built on the player's computer, with the player's Minecraft.
const SOURCES: [(&str, &str); 26] = sources!(
    "FrostGuest.java"
    "mod/fabric.mod.json"
    "mod/frost-guest.mixins.json"
    "mod/META-INF/mods.toml"
    "mod/META-INF/neoforge.mods.toml"
    "mod/dev/frostclient/guest/Guest.java"
    "mod/dev/frostclient/guest/Shapes.java"
    "mod/dev/frostclient/guest/mixin/BlockEntityTickMixin.java"
    "mod/dev/frostclient/guest/mixin/ClientLevelMixin.java"
    "mod/dev/frostclient/guest/mixin/BarsMixin.java"
    "mod/dev/frostclient/guest/mixin/DeathScreenMixin.java"
    "mod/dev/frostclient/guest/mixin/ExperienceLevelMixin.java"
    "mod/dev/frostclient/guest/mixin/FramerateMixin.java"
    "mod/dev/frostclient/guest/mixin/GameRendererMixin.java"
    "mod/dev/frostclient/guest/mixin/GuiMixin.java"
    "mod/dev/frostclient/guest/mixin/HudMixin.java"
    "mod/dev/frostclient/guest/mixin/LevelExtractorMixin.java"
    "mod/dev/frostclient/guest/mixin/LevelLoadTrackerMixin.java"
    "mod/dev/frostclient/guest/mixin/LevelRendererMixin.java"
    "mod/dev/frostclient/guest/mixin/LocalPlayerMixin.java"
    "mod/dev/frostclient/guest/mixin/MinecraftMixin.java"
    "mod/dev/frostclient/guest/mixin/MouseHandlerMixin.java"
    "mod/dev/frostclient/guest/mixin/PlayerTabOverlayMixin.java"
    "mod/dev/frostclient/guest/mixin/SpectatorGuiMixin.java"
    "mod/dev/frostclient/guest/mixin/ToastManagerMixin.java"
    "mod/dev/frostclient/guest/mixin/WindowMixin.java"
);

/// No questions at the first start, and no sound: Frost plays Minecraft's.
const OPTIONS: &str = "onboardAccessibility:false\nskipMultiplayerWarning:true\ntutorialStep:none\nsoundCategory_master:0.0\n";

/// Files of NeoForge and Forge: no window that shows how far the start is, no questions to their servers, and no page with
/// warnings. While Forge shows that page, its mods hear nothing.
const FML: [(&str, &str); 3] = [
    ("fml.toml", "earlyWindowControl = false\nversionCheck = false\n"),
    ("forge-client.toml", "[client]\n\tshowLoadWarnings = false\n"),
    ("neoforge-client.toml", "showLoadWarnings = false\n"),
];
/// Frost's part, next to the mods.
const OWN: &str = "frost-guest.jar";

enum News {
    /// Rows of the picture: its size, the first row, and the colours.
    Picture([u32; 2], u32, Vec<u8>),
    /// Whether a mod shows a page of its own.
    Page(bool),
    /// The lines of what Frost has asked about with this number.
    Hint(i32, Vec<Nbt>),
    /// It is in the world too.
    Here,
    Chosen(Chosen),
    /// What of mods is near. None if it looks as before.
    Shapes(Near),
    /// A sound or particles that a mod makes without the server.
    Effect(Event),
    Over(String),
}

/// Something that only a mod's own code can draw.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Drawn {
    /// Its number in the world.
    Creature(i32),
    Block([i32; 3]),
}

/// What it looks like at the moment.
#[derive(Debug)]
pub struct Shape {
    /// Whose mod draws it.
    pub loader: Loader,
    pub layers: Vec<Layer>,
}

#[derive(Debug, PartialEq)]
pub struct Layer {
    pub texture: String,
    pub translucent: bool,
    pub bright: bool,
    pub quads: Vec<Quad>,
}

/// From the feet of a creature or the corner of a block, in blocks.
#[derive(Debug, PartialEq)]
pub struct Quad {
    pub corners: [(Vec3, [f32; 2]); 4],
    pub normal: Vec3,
    pub color: [u8; 4],
}

pub type Shapes = HashMap<Drawn, Shape>;
/// All that are near now. None if it looks the same as before.
type Near = Vec<(Drawn, Option<Vec<Layer>>)>;

/// What the player wants from Frost in Minecraft's pause menu.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Chosen {
    Leave,
    Options,
}

pub struct Guest {
    child: Child,
    orders: Sender<Vec<u8>>,
    news: Receiver<News>,
    pub loader: Loader,
    pub mods: Vec<PathBuf>,
    /// A mod has opened a page, which gets keyboard and mouse.
    pub page: bool,
    /// It is in the world, so that it can show Minecraft's pause menu.
    pub here: bool,
    pub chosen: Option<Chosen>,
    size: ([u32; 2], u8),
    /// Number of the last item that it was asked about.
    asked: i32,
}

impl Drop for Guest {
    fn drop(&mut self) {
        // It has nothing to save.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Guest {
    /// Number of the Java program.
    pub fn process(&self) -> u32 {
        self.child.id()
    }

    pub fn start(
        tools: &Tools,
        (loader, mods): (Loader, Vec<PathBuf>),
        folder: &Path,
        player: &str,
        size: [u32; 2],
    ) -> Result<Self, String> {
        let place = folder.join(folder_of(loader));
        let mut command = command(tools, (loader, &mods), &[], &place, player, size)?;
        let failed = |e: std::io::Error| format!("{}: {e}", place.display());
        let log = File::create(place.join("log.txt")).map_err(failed)?;
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(log);
        crate::system::hide_window(&mut command, true);
        let mut child = command.spawn().map_err(|e| format!("Java did not start ({}): {e}", tools.java.display()))?;
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("Java did not start".into());
        };
        let (orders, waiting) = channel::<Vec<u8>>();
        // It does not listen while it starts, and Frost must not wait for it.
        std::thread::spawn(move || {
            while let Ok(order) = waiting.recv() {
                if input.write_all(&order).and_then(|()| input.flush()).is_err() {
                    break;
                }
            }
        });
        let (sender, news) = channel();
        std::thread::spawn(move || {
            let mut output = BufReader::with_capacity(1 << 16, output);
            while let Ok(news) = read(&mut output) {
                if sender.send(news).is_err() {
                    return;
                }
            }
            let _ = sender.send(News::Over(worlds::reason(&[], &place.join("log.txt"))));
        });
        Ok(Self { child, orders, news, loader, mods, page: false, here: false, chosen: None, size: (size, 0), asked: 0 })
    }

    fn order(&self, kind: u8, fields: &[&[u8]]) {
        // If it has ended, the news say so.
        let _ = self.orders.send([&[kind], fields.concat().as_slice()].concat());
    }

    /// Lets it listen to the server's packets at this port.
    pub fn join(&mut self, port: u16) {
        (self.here, self.chosen) = (false, None);
        self.order(1, &[&port.to_be_bytes()]);
    }

    /// Opens Minecraft's pause menu.
    pub fn pause(&self) {
        self.order(10, &[]);
    }

    /// Once in a tick.
    pub fn follow(&self, player: &Player, sneaking: bool, sprinting: bool) {
        let mut fields: Vec<u8> = player.body.position.to_array().iter().flat_map(|v| v.to_be_bytes()).collect();
        fields.extend([player.yaw, player.pitch].iter().flat_map(|v| v.to_be_bytes()));
        fields.extend([player.body.on_ground.into(), sneaking.into(), sprinting.into(), player.slot as u8]);
        self.order(2, &[&fields]);
    }

    pub fn hold(&self, bind: Bind, down: bool, repeat: bool, held: Held) {
        let action = [if !down {
            0
        } else if repeat {
            0xFF
        } else {
            1
        }];
        // Minecraft uses SDL, and before that GLFW.
        let old = before(V26_3);
        let action = if old && repeat && down { [2] } else { action };
        let [control, alt] = if old { [1, 2] } else { [6, 8] };
        let keys = u32::from(held.shift) | u32::from(held.control) << control | u32::from(held.alt) << alt;
        match bind {
            Bind::Key(key) => {
                if let Some(code) = usb_code(key).and_then(|code| if old { glfw(code) } else { Some(code) }) {
                    self.order(3, &[&code.to_be_bytes(), &action, &keys.to_be_bytes()]);
                }
            }
            Bind::Mouse(button) if old => self.order(5, &[&[button], &action, &keys.to_be_bytes()]),
            Bind::Mouse(button) => {
                let button = [1, 3, 2].get(usize::from(button)).copied().unwrap_or(button.saturating_add(1));
                self.order(5, &[&[button], &action, &keys.to_be_bytes()]);
            }
        }
    }

    pub fn point(&self, [x, y]: [f32; 2]) {
        self.order(4, &[&x.to_be_bytes(), &y.to_be_bytes()]);
    }

    pub fn wheel(&self, up: f32) {
        self.order(6, &[&up.to_be_bytes()]);
    }

    pub fn write(&self, text: &str) {
        // Java's own form of UTF-8, which differs only for characters outside of the basic plane and for zero.
        let text: String = text.chars().filter(|c| !c.is_control() && *c <= '\u{FFFF}').take(1000).collect();
        self.order(7, &[&(text.len() as u16).to_be_bytes(), text.as_bytes()]);
    }

    /// Asks about an item once.
    pub fn explain(&mut self, hints: &Hints) {
        if let Some(item) = hints.item.as_ref().filter(|_| self.asked != hints.number) {
            self.asked = hints.number;
            let item = item.write(Writer(Vec::new())).0;
            self.order(9, &[&hints.number.to_be_bytes(), &(item.len() as u32).to_be_bytes(), &item]);
        }
    }

    /// Takes in the size of the screen, and what has come. Gives the reason if it has ended.
    pub fn receive(&mut self, overlay: &mut Overlay, mut game: Option<&mut Game>, size: [u32; 2], scale: u8) -> Option<String> {
        if self.size != (size, scale) && !size.contains(&0) {
            self.size = (size, scale);
            let [w, h] = size.map(|s| (s.min(0xFFFF) as u16).to_be_bytes());
            self.order(8, &[&w, &h, &[scale]]);
        }
        for news in self.news.try_iter() {
            match news {
                News::Picture(size, y, rgba) => overlay.write(size, y, &rgba),
                News::Page(open) => self.page = open,
                News::Here => self.here = true,
                News::Chosen(what) => self.chosen = Some(what),
                News::Hint(number, lines) => {
                    let hints = game.as_mut().map(|g| g.hints.get_mut());
                    if let Some(hints) = hints.filter(|h| h.number == number && !lines.is_empty()) {
                        hints.lines.push(lines);
                    }
                }
                News::Shapes(near) => {
                    let Some(shapes) = game.as_mut().map(|g| &mut g.shapes) else { continue };
                    shapes.retain(|which, shape| shape.loader != self.loader || near.iter().any(|(n, _)| n == which));
                    for (which, layers) in near {
                        if let Some(layers) = layers {
                            shapes.insert(which, Shape { loader: self.loader, layers });
                        }
                    }
                }
                News::Effect(event) => {
                    if let Some(game) = &mut game {
                        game.sound_or_particles(event);
                    }
                }
                News::Over(reason) => return Some(reason),
            }
        }
        None
    }
}

/// The lines of a source that are for this version of Minecraft. `Guest.java` tells how they are marked.
fn fit(source: &str, protocol: i32) -> String {
    let number = |name: &str, none| match name {
        "26.2" => V26_2,
        "26.3" => V26_3,
        "26.4" => V26_4,
        _ => none,
    };
    // Whether the lines are for this version, and whether for the newest, which has no slashes in front of them.
    let (mut ours, mut plain) = (true, true);
    let mut fitting = String::with_capacity(source.len());
    for line in source.lines() {
        if let Some(versions) = line.trim_start().strip_prefix("//? ") {
            let (from, to) = versions.trim_end().split_once("..").unwrap_or_default();
            ours = (number(from, V26_1)..number(to, i32::MAX)).contains(&protocol);
            plain = to.is_empty();
        } else if ours {
            fitting += &if plain { line.to_owned() } else { line.replacen("//", "", 1) };
            fitting.push('\n');
        }
    }
    fitting
}

/// Minecraft's client with a loader and mods, as it is started in the folder `place`, which gets all that it needs.
pub fn command(
    tools: &Tools,
    (loader, mods): (Loader, &[PathBuf]),
    jvm: &[String],
    place: &Path,
    player: &str,
    size: [u32; 2],
) -> Result<Command, String> {
    let start = tools.start_of(loader).ok_or_else(|| format!("{} is not there.", loader.label()))?;
    let failed = |e: std::io::Error| format!("{}: {e}", place.display());
    let sources = SOURCES.map(|(name, text)| (name, fit(text, frost_net::version().protocol)));
    let reader = format!("package dev.frostclient.guest;\n{}", crate::contents::READER);
    for (name, text) in sources.into_iter().chain([(READER, reader)]) {
        let file = place.join(name);
        std::fs::create_dir_all(file.parent().unwrap_or(place)).map_err(failed)?;
        if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
            continue;
        }
        std::fs::write(&file, &text).map_err(failed)?;
        // Made of the old ones.
        let _ = std::fs::remove_file(place.join("mods").join(OWN));
    }
    // Only the client's own pictures and words are needed, but Forge wants to see a folder.
    std::fs::create_dir_all(place.join("assets")).map_err(failed)?;
    if !place.join("options.txt").exists() {
        std::fs::write(place.join("options.txt"), OPTIONS).map_err(failed)?;
    }
    if matches!(loader, Loader::NeoForge | Loader::Forge) {
        configure(place).map_err(failed)?;
    }
    gather(mods, &place.join("mods")).map_err(failed)?;
    let mut command = Command::new(&tools.java);
    command
        .arg(format!("-Xmx{}M", tools.memory))
        // Several of them may run, so they give back what they do not need.
        .args(["-XX:+UseSerialGC", "-XX:MinHeapFreeRatio=10", "-XX:MaxHeapFreeRatio=25"])
        // Java's own warnings must not get between the pictures.
        .args(["-Xlog:disable", "-Xlog:all=warning:stderr"])
        .arg("--enable-native-access=ALL-UNNAMED")
        .args(&start.jvm)
        .args(jvm)
        .arg("-cp")
        .arg(tools.class_path(Some(loader))?)
        .args(["FrostGuest.java", "mod", &format!("mods/{OWN}"), &start.main])
        .args(["--username", player, "--accessToken", "0", "--offlineDeveloperMode"])
        .args(["--version", &frost_net::version().name, "--gameDir", ".", "--assetsDir", "assets"])
        .args(["--width", &size[0].to_string(), "--height", &size[1].to_string()])
        .args(&start.game);
    command.current_dir(place);
    Ok(command)
}

/// Writes the files of NeoForge and Forge that are not there yet.
pub fn configure(place: &Path) -> std::io::Result<()> {
    let config = place.join("config");
    std::fs::create_dir_all(&config)?;
    for (name, text) in FML.iter().filter(|(name, _)| !config.join(name).exists()) {
        std::fs::write(config.join(name), text)?;
    }
    Ok(())
}

/// Puts the mods into the folder where the loader looks for them, and takes others out.
pub fn gather(mods: &[PathBuf], place: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(place)?;
    for old in std::fs::read_dir(place)?.flatten().filter(|f| f.file_name() != OWN) {
        // Loaders make folders of their own there.
        if old.file_type()?.is_file() {
            std::fs::remove_file(old.path())?;
        }
    }
    for file in mods {
        loaders::link(file, &place.join(file.file_name().unwrap_or_default()))?;
    }
    Ok(())
}

fn read(from: &mut impl Read) -> std::io::Result<News> {
    let mut kind = [0];
    from.read_exact(&mut kind)?;
    match kind {
        [1] => {
            let mut head = [0; 8];
            from.read_exact(&mut head)?;
            let [width, height, y, rows] = [0, 2, 4, 6].map(|i| u32::from(u16::from_be_bytes([head[i], head[i + 1]])));
            let mut rgba = vec![0; (width * rows * 4) as usize];
            from.read_exact(&mut rgba)?;
            Ok(News::Picture([width, height], y, rgba))
        }
        [2] => {
            let mut open = [0];
            from.read_exact(&mut open)?;
            Ok(News::Page(open != [0]))
        }
        [3] => {
            let mut head = [0; 8];
            from.read_exact(&mut head)?;
            let [number, length] = [0, 4].map(|i| i32::from_be_bytes(std::array::from_fn(|k| head[i + k])));
            let mut lines = Vec::new();
            from.take(length.max(0) as u64).read_to_end(&mut lines)?;
            // What cannot be read counts as no answer.
            Ok(News::Hint(number, Reader::new(&lines).list(Reader::nbt).unwrap_or_default()))
        }
        [4] => Ok(News::Here),
        [5] => Ok(News::Chosen(Chosen::Leave)),
        [6] => Ok(News::Chosen(Chosen::Options)),
        [kind @ (7 | 8)] => {
            let mut length = [0; 4];
            from.read_exact(&mut length)?;
            let mut all = Vec::new();
            from.take(u32::from_be_bytes(length).into()).read_to_end(&mut all)?;
            let r = &mut Reader::new(&all);
            let news = if kind == 7 { shapes(r).map(News::Shapes) } else { frost_net::effect(r).map(News::Effect) };
            Ok(news.map_err(|_| std::io::ErrorKind::InvalidData)?)
        }
        _ => Err(std::io::ErrorKind::InvalidData.into()),
    }
}

/// The other end is `Shapes.java`.
fn shapes(r: &mut Reader) -> Result<Near, frost_net::Bad> {
    let mut near = Vec::new();
    for _ in 0..r.u16()? {
        let number = r.i64()?;
        let which = if r.bool()? {
            Drawn::Block(Reader::new(&number.to_be_bytes()).block_pos()?)
        } else {
            Drawn::Creature(number as i32)
        };
        near.push((which, if r.bool()? { Some(layers(r)?) } else { None }));
    }
    Ok(near)
}

fn layers(r: &mut Reader) -> Result<Vec<Layer>, frost_net::Bad> {
    let mut layers = Vec::new();
    for _ in 0..r.u16()? {
        let length = r.u16()?.into();
        let texture = String::from_utf8_lossy(r.take(length)?).into_owned();
        let flags = r.u8()?;
        let mut quads = Vec::new();
        for _ in 0..r.i32()? / 4 {
            let mut quad = Quad { corners: Default::default(), normal: Vec3::ZERO, color: [255; 4] };
            for corner in &mut quad.corners {
                *corner = (Vec3::new(r.f32()?, r.f32()?, r.f32()?), [r.f32()?, r.f32()?]);
                quad.color = [r.u8()?, r.u8()?, r.u8()?, r.u8()?];
                quad.normal = Vec3::new(r.u8()? as i8 as f32, r.u8()? as i8 as f32, r.u8()? as i8 as f32);
            }
            quads.push(quad);
        }
        layers.push(Layer { texture, translucent: flags & 1 != 0, bright: flags & 2 != 0, quads });
    }
    Ok(layers)
}

/// The number of a key on a USB keyboard, which SDL uses as well.
fn usb_code(key: KeyCode) -> Option<u32> {
    use KeyCode as K;
    const RUNS: [(u32, &[KeyCode]); 4] = [
        (
            4,
            &[
                K::KeyA,
                K::KeyB,
                K::KeyC,
                K::KeyD,
                K::KeyE,
                K::KeyF,
                K::KeyG,
                K::KeyH,
                K::KeyI,
                K::KeyJ,
                K::KeyK,
                K::KeyL,
                K::KeyM,
                K::KeyN,
                K::KeyO,
                K::KeyP,
                K::KeyQ,
                K::KeyR,
                K::KeyS,
                K::KeyT,
                K::KeyU,
                K::KeyV,
                K::KeyW,
                K::KeyX,
                K::KeyY,
                K::KeyZ,
                K::Digit1,
                K::Digit2,
                K::Digit3,
                K::Digit4,
                K::Digit5,
                K::Digit6,
                K::Digit7,
                K::Digit8,
                K::Digit9,
                K::Digit0,
                K::Enter,
                K::Escape,
                K::Backspace,
                K::Tab,
                K::Space,
                K::Minus,
                K::Equal,
                K::BracketLeft,
                K::BracketRight,
                K::Backslash,
            ],
        ),
        (
            51,
            &[
                K::Semicolon,
                K::Quote,
                K::Backquote,
                K::Comma,
                K::Period,
                K::Slash,
                K::CapsLock,
                K::F1,
                K::F2,
                K::F3,
                K::F4,
                K::F5,
                K::F6,
                K::F7,
                K::F8,
                K::F9,
                K::F10,
                K::F11,
                K::F12,
                K::PrintScreen,
                K::ScrollLock,
                K::Pause,
                K::Insert,
                K::Home,
                K::PageUp,
                K::Delete,
                K::End,
                K::PageDown,
                K::ArrowRight,
                K::ArrowLeft,
                K::ArrowDown,
                K::ArrowUp,
                K::NumLock,
                K::NumpadDivide,
                K::NumpadMultiply,
                K::NumpadSubtract,
                K::NumpadAdd,
                K::NumpadEnter,
                K::Numpad1,
                K::Numpad2,
                K::Numpad3,
                K::Numpad4,
                K::Numpad5,
                K::Numpad6,
                K::Numpad7,
                K::Numpad8,
                K::Numpad9,
                K::Numpad0,
                K::NumpadDecimal,
                K::IntlBackslash,
            ],
        ),
        (104, &[K::F13, K::F14, K::F15, K::F16, K::F17, K::F18, K::F19, K::F20, K::F21, K::F22, K::F23, K::F24]),
        (
            224,
            &[K::ControlLeft, K::ShiftLeft, K::AltLeft, K::SuperLeft, K::ControlRight, K::ShiftRight, K::AltRight, K::SuperRight],
        ),
    ];
    RUNS.iter().find_map(|(first, keys)| Some(first + keys.iter().position(|k| *k == key)? as u32))
}

/// The number of the same key in GLFW.
fn glfw(usb: u32) -> Option<u32> {
    // From ISO keyboards' extra key on they are in runs of their own there.
    const FROM_MINUS: [u32; 27] = [
        45, 61, 91, 93, 92, 0, 59, 39, 96, 44, 46, 47, 280, 290, 291, 292, 293, 294, 295, 296, 297, 298, 299, 300, 301, 283, 281,
    ];
    const FROM_PAUSE: [u32; 17] = [284, 260, 268, 266, 261, 269, 267, 262, 263, 264, 265, 282, 331, 332, 333, 334, 335];
    let code = match usb {
        4..=29 => usb + 61,
        30..=38 => usb + 19,
        39 => 48,
        40..=44 => [257, 256, 259, 258, 32][usb as usize - 40],
        45..=71 => FROM_MINUS[usb as usize - 45],
        72..=88 => FROM_PAUSE[usb as usize - 72],
        89..=97 => usb + 232,
        98 => 320,
        99 => 330,
        100 => 161,
        104..=115 => usb + 198,
        224..=231 => [341, 340, 342, 343, 345, 344, 346, 347][usb as usize - 224],
        _ => return None,
    };
    (code > 0).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_of_mods_are_read() {
        let sound = Writer(vec![1]).var(5).var(4).raw(&[0, 0, 0, 8, 0, 0, 0, 16, 0xFF, 0xFF, 0xFF, 0xF8]);
        let sound = sound.raw(&0.5f32.to_be_bytes()).raw(&2f32.to_be_bytes()).raw(&[0; 8]).0;
        let bytes = [&[8], (sound.len() as u32).to_be_bytes().as_slice(), &sound].concat();
        let Ok(News::Effect(Event::Sound { id, source, at, volume, pitch, .. })) = read(&mut bytes.as_slice()) else { panic!() };
        assert!(matches!(at, frost_net::SoundPlace::At([1.0, 2.0, -1.0])));
        assert_eq!((id, source), (Some(4), 4));
        assert_eq!((volume, pitch), (0.5, 2.0));
        assert!(read(&mut &bytes[..20]).is_err());
    }

    #[test]
    fn shapes_are_read() {
        let mut quad = Writer(Vec::new());
        for i in 0..4 {
            quad = [i as f32, 1.0, 2.0, 0.5, 0.25].into_iter().fold(quad, Writer::f32).raw(&[9, 8, 7, 255, 0, 127, 0x81]);
        }
        let block = Writer(Vec::new()).block_pos([-3, 70, 5]).0;
        let near = [&[0, 2][..], &[0, 0, 0, 0, 0, 0, 1, 2, 0, 0], &block, &[1, 1, 0, 1, 0, 3], b"a:b", &[2, 0, 0, 0, 4], &quad.0];
        let news = near.concat();
        let read = shapes(&mut Reader::new(&news)).unwrap();
        assert_eq!(read[0], (Drawn::Creature(258), None));
        assert_eq!(read[1].0, Drawn::Block([-3, 70, 5]));
        let layer = &read[1].1.as_ref().unwrap()[0];
        assert_eq!((layer.texture.as_str(), layer.translucent, layer.bright, layer.quads.len()), ("a:b", false, true, 1));
        let quad = &layer.quads[0];
        assert_eq!((quad.corners[3], quad.color), ((Vec3::new(3.0, 1.0, 2.0), [0.5, 0.25]), [9, 8, 7, 255]));
        assert_eq!(quad.normal, Vec3::new(0.0, 127.0, -127.0));
        assert!(shapes(&mut Reader::new(&news[..news.len() - 1])).is_err());
    }

    #[test]
    fn sources_fit_the_version() {
        let source = "a\n\t//? 26.4..\n\tnew\n\t//? 26.3..26.4\n\t//three // x\n\t//? ..26.3\n\t//old\n\t//? end\n// b";
        let of = |protocol| fit(source, protocol);
        assert_eq!(of(V26_4), "a\n\tnew\n// b\n");
        assert_eq!(of(V26_3), "a\n\tthree // x\n// b\n");
        assert_eq!([V26_1, V26_2].map(of), ["a\n\told\n// b\n"; 2]);
        // K, 0, escape, the F keys, the keypad and the left shift key, from Minecraft's list.
        assert_eq!([14, 39, 41, 58, 69, 89, 104, 225].map(glfw), [75, 48, 256, 290, 301, 321, 302, 340].map(Some));
    }

    #[test]
    fn keys_have_the_numbers_of_usb() {
        // Known from Minecraft's own list: K, escape, the left shift key. The others are at the ends of the runs.
        let codes =
            [KeyCode::KeyK, KeyCode::Escape, KeyCode::ShiftLeft, KeyCode::Backslash, KeyCode::IntlBackslash, KeyCode::F24];
        assert_eq!(codes.map(usb_code), [14, 41, 225, 49, 100, 115].map(Some));
    }

    #[test]
    fn news_are_read() {
        let bytes = [1, 0, 2, 0, 3, 0, 1, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8, 2, 1, 4, 6, 9];
        let mut from = &bytes[..];
        assert!(matches!(read(&mut from), Ok(News::Picture([2, 3], 1, rgba)) if rgba == [1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(matches!(read(&mut from), Ok(News::Page(true))));
        assert!(matches!(read(&mut from), Ok(News::Here)));
        assert!(matches!(read(&mut from), Ok(News::Chosen(Chosen::Options))));
        assert!(read(&mut from).is_err());
    }
}
