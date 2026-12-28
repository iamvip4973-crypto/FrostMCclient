//! Minecraft's own client as a guest: it runs without a window next to Frost, hears what the server says to Frost, and
//! runs the player's mods. What they draw comes here. Each loader has a guest of its own. The other end is `engine/guest`.

use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

use frost_net::{Nbt, Reader, Writer};
use frost_render::Overlay;
use frost_resolver::Loader;
use winit::keyboard::KeyCode;

use crate::game::Player;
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

/// Built on the player's computer, with the player's Minecraft.
const SOURCES: [(&str, &str); 23] = sources!(
    "FrostGuest.java"
    "mod/fabric.mod.json"
    "mod/frost-guest.mixins.json"
    "mod/META-INF/mods.toml"
    "mod/META-INF/neoforge.mods.toml"
    "mod/dev/frostclient/guest/Guest.java"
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
    Over(String),
}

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
        let start = tools.start_of(loader).ok_or_else(|| format!("{} is not there.", loader.label()))?;
        let place = folder.join(folder_of(loader));
        let failed = |e: std::io::Error| format!("{}: {e}", place.display());
        for (name, text) in SOURCES {
            let file = place.join(name);
            std::fs::create_dir_all(file.parent().unwrap_or(&place)).map_err(failed)?;
            if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
                continue;
            }
            std::fs::write(&file, text).map_err(failed)?;
            // Made of the old ones.
            let _ = std::fs::remove_file(place.join("mods").join(OWN));
        }
        // Only the client's own pictures and words are needed, but Forge wants to see a folder.
        std::fs::create_dir_all(place.join("assets")).map_err(failed)?;
        if !place.join("options.txt").exists() {
            std::fs::write(place.join("options.txt"), OPTIONS).map_err(failed)?;
        }
        if matches!(loader, Loader::NeoForge | Loader::Forge) {
            let config = place.join("config");
            std::fs::create_dir_all(&config).map_err(failed)?;
            for (name, text) in FML.iter().filter(|(name, _)| !config.join(name).exists()) {
                std::fs::write(config.join(name), text).map_err(failed)?;
            }
        }
        gather(&mods, &place.join("mods")).map_err(failed)?;
        let log = File::create(place.join("log.txt")).map_err(failed)?;
        let mut command = Command::new(&tools.java);
        command
            .arg(format!("-Xmx{}M", tools.memory))
            // Several of them may run, so they give back what they do not need.
            .args(["-XX:+UseSerialGC", "-XX:MinHeapFreeRatio=10", "-XX:MaxHeapFreeRatio=25"])
            // Java's own warnings must not get between the pictures.
            .args(["-Xlog:disable", "-Xlog:all=warning:stderr"])
            .arg("--enable-native-access=ALL-UNNAMED")
            .args(&start.jvm)
            .arg("-cp")
            .arg(tools.class_path(Some(loader))?)
            .args(["FrostGuest.java", "mod", &format!("mods/{OWN}"), &start.main])
            .args(["--username", player, "--accessToken", "0", "--offlineDeveloperMode"])
            .args(["--version", &frost_net::version().name, "--gameDir", ".", "--assetsDir", "assets"])
            .args(["--width", &size[0].to_string(), "--height", &size[1].to_string()])
            .args(&start.game);
        command.current_dir(&place).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(log);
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
        // Of SDL, which Minecraft uses.
        let keys = u32::from(held.shift) | u32::from(held.control) << 6 | u32::from(held.alt) << 8;
        match bind {
            Bind::Key(key) => {
                if let Some(code) = usb_code(key) {
                    self.order(3, &[&code.to_be_bytes(), &action, &keys.to_be_bytes()]);
                }
            }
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
    pub fn receive(&mut self, overlay: &mut Overlay, hints: Option<&mut Hints>, size: [u32; 2], scale: u8) -> Option<String> {
        let mut hints = hints;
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
                    if let Some(hints) = hints.as_mut().filter(|h| h.number == number && !lines.is_empty()) {
                        hints.lines.push(lines);
                    }
                }
                News::Over(reason) => return Some(reason),
            }
        }
        None
    }
}

/// Puts the mods into the folder where the loader looks for them, and takes others out.
fn gather(mods: &[PathBuf], place: &Path) -> std::io::Result<()> {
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
        _ => Err(std::io::ErrorKind::InvalidData.into()),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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
