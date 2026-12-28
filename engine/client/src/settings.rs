//! What the player has chosen. Kept as JSON in Frost's own folder.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::keys::Keys;
use crate::modules::Modules;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    /// For servers that need no account.
    pub player: String,
    /// Shows every setting instead of the most important ones.
    pub advanced: bool,
    /// Vertical, in degrees.
    pub fov: f32,
    /// 1 is Minecraft's usual speed of the mouse.
    pub sensitivity: f32,
    pub invert_mouse: bool,
    pub bobbing: bool,
    /// Chunks to each side.
    pub view_distance: u8,
    /// Part of the screen's pixels in each direction that a shader pack draws.
    pub shader_resolution: f32,
    /// Behind the main menu, as the launcher writes it. See [`crate::backdrop::parse`].
    pub banner: String,
    /// What the launcher asked for last, so that its next choice counts and an old one does not come back.
    pub launcher_banner: String,
    pub moving_banner: bool,
    /// Menus as in Minecraft instead of Frost's.
    pub minecraft_menus: bool,
    pub vsync: bool,
    pub fullscreen: bool,
    /// Frames in a second, 0 for as many as possible.
    pub most_frames: u32,
    /// Pixels for each of the interface, 0 for as large as fits.
    pub interface_scale: u32,
    /// Code of a language of Minecraft. Frost's own pages are in English.
    pub language: String,
    /// In the order of [`crate::audio::SOURCES`].
    pub volumes: [f32; 11],
    pub keys: Keys,
    pub modules: Modules,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            player: "Player".into(),
            advanced: false,
            fov: 70.0,
            sensitivity: 1.0,
            invert_mouse: false,
            bobbing: true,
            view_distance: 12,
            shader_resolution: 1.0,
            banner: "peaks:0".into(),
            launcher_banner: String::new(),
            moving_banner: true,
            minecraft_menus: false,
            vsync: true,
            fullscreen: false,
            most_frames: 0,
            interface_scale: 0,
            language: "en_us".into(),
            volumes: [1.0; 11],
            keys: Keys::default(),
            modules: Modules::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Group {
    General,
    Video,
    Sound,
    Controls,
}

pub enum Kind {
    Switch,
    Slider {
        from: f32,
        to: f32,
        step: f32,
        show: fn(f32) -> String,
    },
    /// The number of one of these.
    Pick(&'static [&'static str]),
}

impl Kind {
    /// The nearest possible value.
    pub fn checked(&self, value: f32) -> Option<f32> {
        value.is_finite().then(|| match self {
            Self::Switch => f32::from(u8::from(value > 0.5)),
            Self::Slider { from, to, .. } => value.clamp(*from, *to),
            Self::Pick(names) => value.round().clamp(0.0, names.len() as f32 - 1.0),
        })
    }
}

/// One line of the settings.
pub struct Choice {
    pub group: Group,
    pub name: &'static str,
    pub about: &'static str,
    /// Not shown in the simple mode.
    pub advanced: bool,
    pub kind: Kind,
    pub get: fn(&Settings) -> f32,
    pub set: fn(&mut Settings, f32),
}

fn percent(v: f32) -> String {
    if v == 0.0 { "Off".into() } else { format!("{:.0}%", v * 100.0) }
}

macro_rules! switch {
    ($group:ident, $name:literal, $about:literal, $advanced:literal, $field:ident) => {
        Choice {
            group: Group::$group,
            name: $name,
            about: $about,
            advanced: $advanced,
            kind: Kind::Switch,
            get: |s| f32::from(u8::from(s.$field)),
            set: |s, v| s.$field = v > 0.5,
        }
    };
}

macro_rules! volume {
    ($name:literal, $advanced:literal, $number:literal) => {
        Choice {
            group: Group::Sound,
            name: $name,
            about: "",
            advanced: $advanced,
            kind: Kind::Slider { from: 0.0, to: 1.0, step: 0.05, show: percent },
            get: |s| s.volumes[$number],
            set: |s, v| s.volumes[$number] = v,
        }
    };
}

pub const CHOICES: &[Choice] = &[
    Choice {
        group: Group::Video,
        name: "Render distance",
        about: "How far the world is drawn. The setting with the largest effect on speed and memory.",
        advanced: false,
        kind: Kind::Slider { from: 2.0, to: 32.0, step: 1.0, show: |v| format!("{v} chunks") },
        get: |s| s.view_distance.into(),
        set: |s, v| s.view_distance = v as u8,
    },
    Choice {
        group: Group::Video,
        name: "Field of view",
        about: "The angle that you see from top to bottom.",
        advanced: false,
        kind: Kind::Slider { from: 30.0, to: 110.0, step: 1.0, show: |v| format!("{v}°") },
        get: |s| s.fov,
        set: |s, v| s.fov = v,
    },
    Choice {
        group: Group::Video,
        name: "Shader resolution",
        about: "Only for shader packs. Lower is much faster and less sharp. Texts stay sharp.",
        advanced: false,
        kind: Kind::Slider { from: 0.3, to: 1.0, step: 0.05, show: percent },
        get: |s| s.shader_resolution,
        set: |s, v| s.shader_resolution = v,
    },
    switch!(Video, "Full screen", "Uses the whole screen without a border.", false, fullscreen),
    switch!(Video, "VSync", "Waits for the screen. No torn pictures, but a little more delay.", false, vsync),
    Choice {
        group: Group::Video,
        name: "Frame limit",
        about: "Fewer frames keep the computer cooler and quieter. VSync limits them too.",
        advanced: true,
        kind: Kind::Slider {
            from: 0.0,
            to: 360.0,
            step: 10.0,
            show: |v| if v < 30.0 { "None".into() } else { format!("{v} FPS") },
        },
        get: |s| s.most_frames as f32,
        set: |s, v| s.most_frames = if v < 30.0 { 0 } else { v as u32 },
    },
    Choice {
        group: Group::Video,
        name: "Interface size",
        about: "Of the hotbar, the inventory and the chat.",
        advanced: true,
        kind: Kind::Slider {
            from: 0.0,
            to: 8.0,
            step: 1.0,
            show: |v| if v == 0.0 { "Automatic".into() } else { format!("{v}×") },
        },
        get: |s| s.interface_scale as f32,
        set: |s, v| s.interface_scale = v as u32,
    },
    switch!(Video, "View bobbing", "The view moves a little with every step.", true, bobbing),
    switch!(Video, "Moving banner", "The picture behind the main menu moves and snow falls.", true, moving_banner),
    volume!("Master volume", false, 0),
    volume!("Music", false, 1),
    volume!("Jukebox and note blocks", true, 2),
    volume!("Weather", true, 3),
    volume!("Blocks", true, 4),
    volume!("Hostile creatures", true, 5),
    volume!("Friendly creatures", true, 6),
    volume!("Players", true, 7),
    volume!("Surroundings", true, 8),
    volume!("Voice", true, 9),
    volume!("Interface", true, 10),
    Choice {
        group: Group::Controls,
        name: "Mouse sensitivity",
        about: "How far the view turns with the mouse.",
        advanced: false,
        kind: Kind::Slider { from: 0.05, to: 4.0, step: 0.05, show: percent },
        get: |s| s.sensitivity,
        set: |s, v| s.sensitivity = v,
    },
    switch!(General, "Disable Frost screen", "Menus as in Minecraft, with the buttons of mods.", false, minecraft_menus),
    switch!(Controls, "Inverted mouse", "Moving the mouse up looks down.", true, invert_mouse),
];

/// Reads a file of Frost. A broken one is set aside, not lost.
pub fn load<T: DeserializeOwned + Default>(folder: &Path, name: &str) -> T {
    let file = folder.join(name);
    let Ok(text) = std::fs::read_to_string(&file) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|error| {
        eprintln!("{}: {error}", file.display());
        let _ = std::fs::rename(&file, file.with_extension("broken.json"));
        T::default()
    })
}

/// The old file stays whole until the new one is.
pub fn save(folder: &Path, name: &str, content: &impl Serialize) -> Result<(), String> {
    let file = folder.join(name);
    let new = file.with_extension("new");
    let text = serde_json::to_string_pretty(content).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&new, text))
        .and_then(|()| std::fs::rename(&new, &file))
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// Where Frost keeps its own files.
pub fn usual_folder() -> PathBuf {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")).map(PathBuf::from);
    let base = base.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default().join("FrostNative")
}

/// Whether a server without accounts would take this name.
pub fn is_player_name(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl Settings {
    pub const FILE: &str = "settings.json";

    pub const PROFILES: &str = "profiles.json";

    /// Everything of a profile, but the player stays who they are and keeps the banner.
    pub fn take(&mut self, profile: Self) {
        let [player, banner, launcher_banner] =
            [&mut self.player, &mut self.banner, &mut self.launcher_banner].map(std::mem::take);
        *self = Self { player, banner, launcher_banner, advanced: self.advanced, ..profile }.checked();
    }

    /// The banner of the instance in the launcher. The latest choice counts, wherever it was made.
    pub fn offer_banner(&mut self, banner: &str) {
        if self.launcher_banner != banner {
            self.launcher_banner = banner.into();
            self.banner = banner.into();
        }
    }

    /// The file may have been written by hand.
    pub fn checked(mut self) -> Self {
        let usual = Self::default();
        for choice in CHOICES {
            let value = choice.kind.checked((choice.get)(&self)).unwrap_or_else(|| (choice.get)(&usual));
            (choice.set)(&mut self, value);
        }
        if !is_player_name(&self.player) {
            self.player = usual.player;
        }
        if crate::backdrop::parse(&self.banner).is_none() {
            self.banner = usual.banner;
        }
        // It becomes a part of a path.
        if !self.language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            self.language = usual.language;
        }
        self.modules.check();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_and_broken_ones_are_set_aside() {
        let folder = std::env::temp_dir().join(format!("frost-settings-{}", std::process::id()));
        let settings =
            Settings { fov: 90.0, view_distance: 200, player: "no name".into(), language: "../x".into(), ..Settings::default() };
        save(&folder, Settings::FILE, &settings).unwrap();
        let loaded = load::<Settings>(&folder, Settings::FILE);
        assert_eq!(loaded, settings);
        assert_eq!(loaded.checked(), Settings { fov: 90.0, view_distance: 32, ..Settings::default() });
        std::fs::write(folder.join(Settings::FILE), "{\"fov\": ").unwrap();
        assert_eq!(load::<Settings>(&folder, Settings::FILE), Settings::default());
        assert!(folder.join("settings.broken.json").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_latest_banner_counts() {
        let mut settings = Settings::default();
        settings.offer_banner("aurora:7");
        assert_eq!(settings.banner, "aurora:7");
        settings.banner = "dawn:3".into();
        settings.offer_banner("aurora:7");
        assert_eq!(settings.banner, "dawn:3", "chosen in Frost");
        settings.offer_banner("cabin:1");
        assert_eq!(settings.banner, "cabin:1", "chosen in the launcher after that");
        settings.take(Settings { fov: 90.0, ..Settings::default() });
        assert_eq!((settings.fov, settings.banner.as_str()), (90.0, "cabin:1"));
        settings.offer_banner("volcano:1");
        assert_eq!(settings.checked().banner, "peaks:0");
    }

    #[test]
    fn every_choice_changes_what_it_shows() {
        for choice in CHOICES {
            let mut settings = Settings::default();
            let new = match choice.kind {
                Kind::Switch => 1.0 - (choice.get)(&settings),
                Kind::Pick(_) => 1.0,
                Kind::Slider { from, to, step, .. } => from + ((to - from) / step / 2.0).round() * step,
            };
            (choice.set)(&mut settings, new);
            assert!(((choice.get)(&settings) - new).abs() < 0.001, "{}", choice.name);
        }
    }
}
