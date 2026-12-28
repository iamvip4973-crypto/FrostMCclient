//! What Frost adds to the game. Every module can be switched off alone, and all of them only change what the player sees
//! or how the own keys work. Nothing here tells the server anything that Minecraft would not.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::settings::Kind;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Section {
    Hud,
    View,
    Play,
}

/// Where a part of the HUD stands.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Spot {
    /// 0 for left or top, 1 for the middle, 2 for right or bottom, of the screen and of the part itself.
    pub anchor: [u8; 2],
    /// From there, in the units of Frost's pages.
    pub shift: [f32; 2],
    pub scale: f32,
}

/// One thing that can be changed about a module.
pub struct Knob {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub usual: f32,
}

/// Ids are what the file keeps: never change one.
pub struct Module {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub section: Section,
    /// Not shown in the simple mode.
    pub advanced: bool,
    /// Whether it is on without having been touched.
    pub on: bool,
    /// Only for parts of the HUD. Those with the same one stand below each other until they are moved.
    pub spot: Option<Spot>,
    own: &'static [Knob],
}

const fn switch(id: &'static str, name: &'static str, on: bool) -> Knob {
    Knob { id, name, kind: Kind::Switch, usual: if on { 1.0 } else { 0.0 } }
}

const fn slider(id: &'static str, name: &'static str, range: [f32; 3], show: fn(f32) -> String, usual: f32) -> Knob {
    let [from, to, step] = range;
    Knob { id, name, kind: Kind::Slider { from, to, step, show }, usual }
}

fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

/// Colours to choose from, in the order of [`COLOR_NAMES`].
pub const COLORS: [[u8; 3]; 8] = [
    [231, 238, 241],
    [140, 203, 240],
    [126, 224, 200],
    [150, 220, 130],
    [233, 189, 107],
    [242, 133, 124],
    [190, 160, 240],
    [20, 24, 27],
];
const COLOR_NAMES: &[&str] = &["Snow", "Ice", "Mint", "Moss", "Amber", "Coral", "Violet", "Coal", "Own"];
/// The parts of an own colour. They mean nothing for the others.
const OWN: [&str; 3] = ["red", "green", "blue"];

const fn part(i: usize, name: &'static str) -> Knob {
    slider(OWN[i], name, [0.0, 255.0, 1.0], |v| format!("{v:.0}"), 255.0)
}

const fn color(usual: f32) -> Knob {
    Knob { id: "color", name: "Colour", kind: Kind::Pick(COLOR_NAMES), usual }
}

/// What every part of the HUD has.
const LOOK: &[Knob] = &[
    color(0.0),
    part(0, "Red"),
    part(1, "Green"),
    part(2, "Blue"),
    slider("background", "Background", [0.0, 1.0, 0.05], percent, 0.5),
];

const fn spot(x: u8, y: u8, shift: [f32; 2]) -> Option<Spot> {
    Some(Spot { anchor: [x, y], shift, scale: 1.0 })
}

macro_rules! module {
    ($section:ident, $id:literal, $name:literal, $about:literal, $advanced:literal, $spot:expr, $own:expr) => {
        Module {
            id: $id,
            name: $name,
            about: $about,
            section: Section::$section,
            advanced: $advanced,
            on: false,
            spot: $spot,
            own: $own,
        }
    };
}

pub const MODULES: &[Module] = &[
    module!(
        Hud,
        "fps",
        "Frame rate",
        "Frames in a second.",
        false,
        spot(0, 0, [12.0, 12.0]),
        &[switch("time", "Time of a frame", false), switch("low", "Slowest hundredth", false),]
    ),
    module!(
        Hud,
        "coordinates",
        "Coordinates",
        "Where you are.",
        false,
        spot(0, 0, [12.0, 12.0]),
        &[
            switch("facing", "Direction", true),
            switch("biome", "Biome", false),
            switch("other", "Place in the other dimension", false),
        ]
    ),
    module!(
        Hud,
        "keystrokes",
        "Keystrokes",
        "The keys that you hold.",
        false,
        spot(2, 2, [-12.0, -12.0]),
        &[switch("mouse", "Mouse buttons", true), switch("jump", "Jump", true),]
    ),
    module!(
        Hud,
        "cps",
        "Clicks",
        "Clicks in a second.",
        false,
        spot(2, 0, [-12.0, 12.0]),
        &[switch("right", "Right button", true)]
    ),
    module!(
        Hud,
        "ping",
        "Ping",
        "How long the server takes to answer, as it says itself.",
        false,
        spot(2, 0, [-12.0, 12.0]),
        &[]
    ),
    module!(
        Hud,
        "armor",
        "Armour",
        "What you wear and hold, and how long it lasts.",
        false,
        spot(2, 1, [-12.0, 0.0]),
        &[
            switch("held", "Held item", true),
            Knob { id: "wear", name: "Shown as", kind: Kind::Pick(&["Uses left", "Percent", "Nothing"]), usual: 0.0 },
        ]
    ),
    module!(
        Hud,
        "effects",
        "Effects",
        "Potion effects with the time that they last.",
        false,
        spot(2, 0, [-12.0, 12.0]),
        &[switch("instead", "Instead of Minecraft's symbols", true),]
    ),
    module!(Hud, "compass", "Compass", "A band with the directions.", false, spot(1, 0, [0.0, 12.0]), &[]),
    module!(
        Hud,
        "clock",
        "Clock",
        "The time where you are.",
        false,
        spot(2, 0, [-12.0, 12.0]),
        &[switch("seconds", "Seconds", false), switch("half", "Twelve hours", false),]
    ),
    module!(
        Hud,
        "target",
        "Looking at",
        "Name of the block in front of you.",
        true,
        spot(1, 0, [0.0, 12.0]),
        &[switch("place", "Its place", false),]
    ),
    module!(Hud, "speed", "Speed", "Blocks in a second over the ground.", true, spot(0, 0, [12.0, 12.0]), &[]),
    module!(Hud, "world_time", "World time", "Day and hour in the world.", true, spot(2, 0, [-12.0, 12.0]), &[]),
    module!(
        Hud,
        "server",
        "Server",
        "Address of the server and the time since you joined.",
        true,
        spot(2, 0, [-12.0, 12.0]),
        &[switch("since", "Time since joining", true),]
    ),
    module!(Hud, "performance", "Computer", "Processor and memory that Frost uses.", true, spot(0, 0, [12.0, 12.0]), &[]),
    module!(
        Hud,
        "pulse",
        "Frost Pulse",
        "A bar for every frame, and what makes them slow.",
        true,
        spot(0, 0, [12.0, 12.0]),
        &[
            switch("parts", "What a frame takes", true),
            switch("graphics", "The graphics card", true),
            switch("frost", "Processor and memory of Frost", false),
            switch("world", "The world around you", false),
            switch("server", "Speed of the server", true),
            switch("java", "What the Java programs take", true),
        ]
    ),
    Module {
        id: "minecraft_hud",
        name: "Minecraft's display",
        about: "Hotbar, hearts, scoreboard and the rest. Each part can be hidden.",
        section: Section::Hud,
        advanced: true,
        on: true,
        spot: None,
        own: &[
            switch("crosshair", "Crosshair", true),
            switch("hotbar", "Hotbar", true),
            switch("state", "Hearts, food and experience", true),
            switch("scoreboard", "Scoreboard", true),
            switch("numbers", "Numbers of the scoreboard", true),
            switch("bars", "Boss bars", true),
            switch("effects", "Effects", true),
            switch("titles", "Titles", true),
            switch("advancements", "Notes of advancements and recipes", true),
        ],
    },
    module!(
        View,
        "zoom",
        "Zoom",
        "Brings what is far away closer while the key is held.",
        false,
        None,
        &[
            slider("strength", "Enlargement", [2.0, 10.0, 0.5], |v| format!("{v}×"), 4.0),
            switch("smooth", "Smooth", true),
            switch("wheel", "Wheel changes it", true),
        ]
    ),
    module!(
        View,
        "freelook",
        "Freelook",
        "Look around yourself while you walk on. Some servers forbid it: ask there before you use it.",
        false,
        None,
        &[switch("toggle", "One press keeps it", false), switch("invert", "Upside down", false)]
    ),
    module!(
        View,
        "crosshair",
        "Crosshair",
        "Your own instead of Minecraft's.",
        false,
        None,
        &[
            Knob {
                id: "shape",
                name: "Shape",
                kind: Kind::Pick(&["Cross", "Without the upper line", "Square", "Only a dot"]),
                usual: 0.0
            },
            switch("dot", "Dot in the middle", false),
            slider("size", "Size", [1.0, 12.0, 0.5], |v| format!("{v}"), 4.0),
            slider("gap", "Gap", [0.0, 8.0, 0.5], |v| format!("{v}"), 2.0),
            slider("width", "Width", [0.5, 4.0, 0.5], |v| format!("{v}"), 1.0),
            switch("edge", "Dark edge", true),
            color(0.0),
            part(0, "Red"),
            part(1, "Green"),
            part(2, "Blue"),
            slider("strength", "Strength", [0.1, 1.0, 0.05], percent, 1.0),
        ]
    ),
    module!(
        View,
        "fullbright",
        "Full brightness",
        "Dark places are as bright as day.",
        false,
        None,
        &[slider("strength", "Brightness", [0.1, 1.0, 0.05], percent, 1.0),]
    ),
    module!(View, "clear_weather", "Clear weather", "Rain and snow are not drawn.", false, None, &[]),
    module!(
        View,
        "fixed_time",
        "Time of day",
        "The sky stays at one hour. Only you see it.",
        true,
        None,
        &[slider("hour", "Hour", [0.0, 23.5, 0.5], |v| format!("{:02}:{:02}", v as u32, (v.fract() * 60.0) as u32), 12.0),]
    ),
    module!(
        View,
        "outline",
        "Block outline",
        "The lines around the block that you look at.",
        false,
        None,
        &[
            color(1.0),
            part(0, "Red"),
            part(1, "Green"),
            part(2, "Blue"),
            slider("strength", "Strength", [0.1, 1.0, 0.05], percent, 0.8),
            slider("width", "Width", [1.0, 5.0, 0.5], |v| format!("{v}×"), 1.5),
        ]
    ),
    module!(
        View,
        "calm",
        "Calm camera",
        "Damage and speed move the view less.",
        true,
        None,
        &[
            slider("shake", "Shaking when hurt", [0.0, 1.0, 0.05], percent, 0.0),
            slider("speed", "Wider view when fast", [0.0, 1.0, 0.05], percent, 1.0),
        ]
    ),
    module!(
        View,
        "low_fire",
        "Low fire",
        "Flames cover less of the view when you burn.",
        true,
        None,
        &[slider("height", "Height", [0.1, 1.0, 0.05], percent, 0.5),]
    ),
    module!(
        View,
        "chat",
        "Chat",
        "When each line came, and how dark it is behind them.",
        true,
        None,
        &[switch("time", "Time before new lines", true), slider("background", "Background", [0.0, 1.0, 0.05], percent, 0.5),]
    ),
    module!(
        Play,
        "toggle_sprint",
        "Toggle sprint",
        "One press of the sprint key keeps you sprinting.",
        false,
        spot(0, 0, [12.0, 12.0]),
        &[switch("show", "Show it", true),]
    ),
    module!(
        Play,
        "toggle_sneak",
        "Toggle sneak",
        "One press of the sneak key keeps you sneaking.",
        false,
        spot(0, 0, [12.0, 12.0]),
        &[switch("show", "Show it", true),]
    ),
];

impl Module {
    pub fn knobs(&self) -> impl Iterator<Item = &'static Knob> + use<> {
        self.own.iter().chain(if self.spot.is_some() { LOOK } else { &[] })
    }

    fn of(id: &str) -> Option<&'static Self> {
        MODULES.iter().find(|m| m.id == id)
    }
}

/// What the player changed about one module.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Change {
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spot: Option<Spot>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    knobs: BTreeMap<String, f32>,
}

/// Only what differs from [`MODULES`].
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Modules(BTreeMap<String, Change>);

impl Modules {
    pub fn on(&self, id: &str) -> bool {
        self.0.get(id).and_then(|c| c.on).unwrap_or_else(|| Module::of(id).is_some_and(|m| m.on))
    }

    pub fn value(&self, id: &str, knob: &str) -> f32 {
        let usual = || Module::of(id).and_then(|m| m.knobs().find(|k| k.id == knob)).map_or(0.0, |k| k.usual);
        self.0.get(id).and_then(|c| c.knobs.get(knob)).copied().unwrap_or_else(usual)
    }

    /// The module is on, and this about it as well.
    pub fn has(&self, id: &str, knob: &str) -> bool {
        self.on(id) && self.value(id, knob) > 0.5
    }

    /// A value of a module that is on.
    pub fn active(&self, id: &str, knob: &str) -> Option<f32> {
        self.on(id).then(|| self.value(id, knob))
    }

    pub fn color(&self, id: &str) -> [u8; 3] {
        let own = || OWN.map(|part| self.value(id, part) as u8);
        COLORS.get(self.value(id, "color") as usize).copied().unwrap_or_else(own)
    }

    /// Whether this one does something as the others are.
    pub fn matters(&self, id: &str, knob: &str) -> bool {
        !OWN.contains(&knob) || self.value(id, "color") as usize >= COLORS.len()
    }

    /// The player chose the place of this one.
    pub fn is_moved(&self, id: &str) -> bool {
        self.0.get(id).is_some_and(|c| c.spot.is_some())
    }

    pub fn spot(&self, id: &str) -> Option<Spot> {
        self.0.get(id).and_then(|c| c.spot).or_else(|| Module::of(id)?.spot)
    }

    fn change(&mut self, id: &str) -> &mut Change {
        self.0.entry(id.to_owned()).or_default()
    }

    pub fn set_on(&mut self, id: &str, on: bool) {
        self.change(id).on = Some(on);
    }

    pub fn set(&mut self, id: &str, knob: &str, value: f32) {
        self.change(id).knobs.insert(knob.to_owned(), value);
    }

    /// Every part of the HUD goes back to where it was at first.
    pub fn reset_spots(&mut self) {
        self.0.values_mut().for_each(|c| c.spot = None);
    }

    pub fn set_spot(&mut self, id: &str, spot: Spot) {
        self.change(id).spot = Some(spot);
    }

    /// Everything but whether it is on.
    pub fn reset(&mut self, id: &str) {
        let on = self.on(id);
        self.0.insert(id.to_owned(), Change { on: Some(on), ..Change::default() });
    }

    /// The file may have been written by hand, or by a newer Frost: what is unknown stays as it is.
    pub fn check(&mut self) {
        for module in MODULES {
            let Some(change) = self.0.get_mut(module.id) else { continue };
            for knob in module.knobs() {
                if let Some(value) = change.knobs.get_mut(knob.id) {
                    *value = knob.kind.checked(*value).unwrap_or(knob.usual);
                }
            }
            change.spot = change.spot.filter(|s| s.shift.iter().all(|v| v.is_finite()) && s.scale.is_finite());
            if let Some(spot) = &mut change.spot {
                spot.anchor = spot.anchor.map(|a| a.min(2));
                spot.scale = spot.scale.clamp(0.5, 3.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_are_kept_and_bad_values_are_corrected() {
        let mut modules = Modules::default();
        assert!(!modules.on("zoom") && modules.has("minecraft_hud", "crosshair"));
        assert_eq!(serde_json::to_string(&modules).unwrap(), "{}");
        modules.set_on("zoom", true);
        modules.set("zoom", "strength", 700.0);
        modules.set("armor", "wear", f32::NAN);
        modules.set_spot("fps", Spot { anchor: [9, 1], shift: [f32::INFINITY, 0.0], scale: 1.0 });
        modules.check();
        assert_eq!(modules.active("zoom", "strength"), Some(10.0));
        assert_eq!(modules.value("armor", "wear"), 0.0);
        assert_eq!(modules.spot("fps"), Module::of("fps").unwrap().spot);
        let text = serde_json::to_string(&modules).unwrap();
        assert_eq!(serde_json::from_str::<Modules>(&text).unwrap(), modules);
        modules.reset("zoom");
        assert_eq!(modules.active("zoom", "strength"), Some(4.0));
        modules.set("fps", "red", 10.0);
        assert!(modules.color("fps") == COLORS[0] && !modules.matters("fps", "red"));
        modules.set("fps", "color", 8.0);
        assert!(modules.color("fps") == [10, 255, 255] && modules.matters("fps", "red"));
    }

    #[test]
    fn ids_are_unique_and_usual_values_possible() {
        for (i, module) in MODULES.iter().enumerate() {
            assert!(MODULES[..i].iter().all(|m| m.id != module.id), "{}", module.id);
            for (n, knob) in module.knobs().enumerate() {
                assert!(module.knobs().take(n).all(|k| k.id != knob.id), "{} {}", module.id, knob.id);
                assert_eq!(knob.kind.checked(knob.usual), Some(knob.usual), "{} {}", module.id, knob.id);
            }
        }
    }
}
