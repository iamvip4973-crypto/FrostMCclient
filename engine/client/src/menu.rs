//! Frost's own pages: the main menu, servers, settings and the pause menu.
//!
//! Drawing a page notes what can be clicked and where. A press then looks at the notes of the last frame, so that the
//! layout is written down once.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use frost_assets::Image;
use frost_net::{V26_4_1, before, version};
use frost_render::{Atlas, BRIGHT, NO_FOG, Point};
use frost_resolver::{Loader, Status};
use glam::{Mat4, Vec3};
use winit::keyboard::KeyCode;

use crate::backdrop;
use crate::font::{CAPITAL, Face};
use crate::game::Game;
use crate::java_mods::{self, JavaMod, Runs};
use crate::keys::{self, ACTS, Act, Bind};
use crate::loaders;
use crate::market::Change;
use crate::modules::{MODULES, Section, Spot};
use crate::packs::{self, ResourcePack};
use crate::panels::{self, Area};
use crate::screen::{Held, Line, Press, inside};
use crate::servers::{self, Asker, Server, Servers, State};
use crate::settings::{self, CHOICES, Group, Kind, Settings, is_player_name};
use crate::text::{Span, joined, plain};
use crate::ui::{Ui, WHITE};
use crate::watch::Ending;
use crate::worlds::{self, Birth, COMMANDS, Copying, OURS, QUESTIONS, World};

mod looks;
mod shop;

pub use looks::Lighter;
use looks::{Looks, Wear};
use shop::{Ask, Goods, Shop, state_word};

const fn color(rgb: u32, alpha: u8) -> [u8; 4] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r, g, b, alpha]
}

// The same colours as in the launcher.
const BACKGROUND: u32 = 0x0f1214;
const PANEL: [u8; 4] = color(0x14191c, 255);
const RAISED: [u8; 4] = color(0x1c2327, 255);
const HOVER: [u8; 4] = color(0x252e33, 255);
const LINE: [u8; 4] = color(0x283136, 255);
const STRONG_LINE: [u8; 4] = color(0x3b484f, 255);
const TEXT: [u8; 4] = color(0xe7eef1, 255);
const MUTED: [u8; 4] = color(0x9caab1, 255);
const FAINT: [u8; 4] = color(0x7b8a92, 255);
const ICE: [u8; 4] = color(0x8ccbf0, 255);
const BRIGHT_ICE: [u8; 4] = color(0xb9e0f8, 255);
const DEEP_ICE: [u8; 4] = color(0x213e51, 255);
const ON_ICE: [u8; 4] = color(0x061c2b, 255);
const WARNING: [u8; 4] = color(0xe9bd6b, 255);

const NORMAL: (Face, f32) = (Face::Body, 15.0);
const STRONG: (Face, f32) = (Face::Strong, 15.0);
const SMALL: (Face, f32) = (Face::Body, 13.0);
const TITLE: (Face, f32) = (Face::Display, 30.0);

pub enum Page {
    Home,
    /// `own` for a world on this computer.
    Pause {
        own: bool,
    },
    Worlds,
    NewWorld,
    ChangeWorld(Box<World>),
    /// What the server has counted.
    Statistics,
    /// Minecraft's own worlds, to copy from.
    Saves,
    /// Fabric mods for the own worlds.
    JavaMods,
    ResourcePacks,
    ShaderPacks,
    /// What can be set in the pack that is on: one of its own pages, the first without a name.
    ShaderSettings(String),
    /// Frost Discover: the list, and one project of it.
    Shop,
    Goods,
    Languages,
    Light(Lighter),
    /// Minecraft's licence, before the first world: what is started when the player agrees.
    Licence(Box<(World, Option<Birth>)>),
    /// This world has things of mods that are off.
    Lacking(Box<World>, Vec<String>),
    /// A world that is opened or saved.
    World {
        name: String,
        doing: String,
        /// Whether the player may stop it.
        cancel: bool,
    },
    Servers,
    /// Adding a server, or changing the one with this number.
    Edit(Option<usize>),
    Settings,
    Modules,
    /// What can be changed about one.
    Module(usize),
    /// Moving the parts of the HUD, over the game itself.
    Arrange,
    /// Settings kept under names.
    Profiles,
    Joining(String),
    /// Whether the resource packs of the server are used.
    ServerPacks {
        address: String,
        /// Where they come from.
        source: String,
        forced: bool,
        prompt: Vec<Span>,
    },
    /// What the server wants from its players.
    Rules {
        text: String,
        agreed: bool,
    },
    Message {
        title: String,
        text: Vec<Span>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Field {
    Player,
    ServerName,
    Address,
    Profile,
    Search,
    WorldName,
    Seed,
}

/// Something with a value: one of [`CHOICES`], whether a module is on, or one of its knobs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Choice(usize),
    On(usize),
    Knob(usize, usize),
    /// One of [`QUESTIONS`] about a new world. Its value is not one of the settings.
    Question(usize),
}

impl Target {
    fn kind(self) -> &'static Kind {
        match self {
            Self::Choice(i) => &CHOICES[i].kind,
            Self::On(_) => &Kind::Switch,
            Self::Question(i) => &QUESTIONS[i].2,
            Self::Knob(module, i) => MODULES[module].knobs().nth(i).map_or(&Kind::Switch, |k| &k.kind),
        }
    }

    fn get(self, settings: &Settings) -> f32 {
        match self {
            Self::Choice(i) => (CHOICES[i].get)(settings),
            Self::Question(i) => QUESTIONS[i].3,
            Self::On(i) => f32::from(u8::from(settings.modules.on(MODULES[i].id))),
            Self::Knob(module, i) => {
                MODULES[module].knobs().nth(i).map_or(0.0, |k| settings.modules.value(MODULES[module].id, k.id))
            }
        }
    }

    fn set(self, settings: &mut Settings, value: f32) {
        match self {
            Self::Choice(i) => (CHOICES[i].set)(settings, value),
            Self::Question(_) => {}
            Self::On(i) => settings.modules.set_on(MODULES[i].id, value > 0.5),
            Self::Knob(module, i) => {
                if let Some(knob) = MODULES[module].knobs().nth(i) {
                    settings.modules.set(MODULES[module].id, knob.id, value);
                }
            }
        }
    }
}

/// A panel that is being moved: which one, how far the mouse is from its corner, and the lines that it sticks to.
#[derive(Clone, Copy, Debug)]
struct Dragged {
    module: usize,
    grip: [f32; 2],
    guides: [Option<f32>; 2],
}

/// Distance of the lines of the grid, in the units of Frost's pages.
const GRID: f32 = 16.0;

/// What a click does.
#[derive(Clone, Debug, PartialEq)]
enum Do {
    GetLoader(Loader),
    /// Leaves Safe Mode.
    Usual,
    Reports,
    Worlds,
    NewWorld,
    ChangeWorld(usize),
    /// The world on the page, new or changed.
    CreateWorld,
    Saves,
    CopyWorld(usize),
    StopCopying,
    Statistics,
    /// A group of them.
    Counts(usize),
    JavaMods,
    ModFolder,
    Shop(Ask),
    ResourcePacks,
    PackFolder,
    Shaders(Wear),
    Languages,
    /// By number in the list.
    Speak(usize),
    AllowPacks(bool),
    NextPacks,
    Dialog,
    AcceptRules,
    SwitchPack(usize),
    RaisePack(usize),
    Play(usize),
    RemoveWorld(usize),
    ReadLicence,
    OpenAnyway,
    Agree,
    Servers,
    Settings,
    Back,
    Quit,
    Leave,
    Join(String),
    Edit(Option<usize>),
    Remove(usize),
    SaveServer,
    Refresh,
    Group(Group),
    Section(Section),
    Modules,
    Module(usize),
    ResetModule(usize),
    /// The next scene, the one before, or with 0 another landscape of the same.
    Banner(i32),
    Profiles,
    LoadProfile(String),
    SaveProfile(Option<String>),
    RemoveProfile(String),
    Arrange,
    Grid,
    Preview,
    ResetSpots,
    /// Turns on or off, or takes the next of a few.
    Next(Target),
    Slider(Target),
    Rebind(Act),
    ResetKeys,
    Advanced(bool),
    Focus(Field),
}

/// What the rest of the client has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Join(String),
    World(Box<World>, Option<Birth>),
    Leave,
    /// Leaves Safe Mode.
    Usual,
    Quit,
    /// The settings are different now.
    Changed,
    /// Shows what the server adds to the pause menu.
    Dialog,
    /// Asks the server what it has counted.
    Statistics,
    /// Files of mods are going to change: nothing may hold them.
    LetGo,
    GetLoader(Loader),
    /// Shows the shader pack and the resource packs that are chosen now.
    Dress,
    /// Begins or ends the search for light settings.
    Light(bool),
    /// Closes the world for a change of the mods, and opens it again.
    Restart,
    /// Something was clicked.
    Click,
}

pub struct Menu {
    /// What the server calls its addition to the pause menu.
    pub extra: String,
    pages: Vec<Page>,
    folder: PathBuf,
    hits: Vec<([f32; 4], Do)>,
    /// Picked with the keyboard.
    chosen: Option<usize>,
    /// Rows that are above the first one shown, and whether there are more below.
    scroll: usize,
    /// Codes and names of Minecraft's languages.
    pub languages: Vec<(String, String)>,
    more: bool,
    group: Group,
    worlds: Vec<World>,
    /// Folders with Minecraft's own worlds, and what is in them.
    pub saves_in: Vec<PathBuf>,
    saves: Vec<(PathBuf, World)>,
    /// Which of them is being copied.
    copying: Option<(usize, Copying)>,
    /// Minecraft's, for the number of its resource packs.
    jar: PathBuf,
    packs: Vec<ResourcePack>,
    pub looks: Looks,
    /// Frost will stand still for some seconds.
    pub busy: bool,
    pub counts: crate::statistics::Rows,
    counts_of: usize,
    /// What was answered to servers that are not on the list, and what is chosen on the page of a server.
    answers_to: BTreeMap<String, bool>,
    edited_packs: Option<bool>,
    /// What is done while the player joins.
    pub note: Option<String>,
    java_mods: Vec<JavaMod>,
    pub shop: Shop,
    /// For Java mods, the best first.
    pub loaders: Vec<Loader>,
    /// The one that is being installed.
    getting: Option<Loader>,
    /// Resource packs and Java mods are not used now.
    pub safe: bool,
    pub ending: Ending,
    answers: [f32; QUESTIONS.len()],
    servers: Servers,
    asker: Asker,
    focus: Option<Field>,
    /// In the order of [`Field`].
    fields: [Line; 7],
    /// Waits for a key for this.
    rebinding: Option<Act>,
    /// The slider that is being moved, and its track.
    sliding: Option<(Target, [f32; 4])>,
    /// A second click on the same one removes it.
    removing: Option<usize>,
    removing_profile: Option<String>,
    removing_world: Option<usize>,
    /// The places of the HUD were to be reset, and the player is asked again.
    resetting: bool,
    profiles: BTreeMap<String, Settings>,
    error: Option<String>,
    unsaved: bool,
    section: Section,
    /// Where the parts of the HUD were in the last frame, in pixels of the screen.
    pub panels: Vec<Area>,
    dragged: Option<Dragged>,
    /// Panels stick to a grid, not to each other.
    grid: bool,
    /// The HUD without the lines of the editor.
    preview: bool,
    /// The panel that the keyboard moves.
    picked: Option<usize>,
    scenery: Scenery,
    /// Size of the screen in pixels, and pixels for each unit of these pages.
    screen: [f32; 2],
    unit: f32,
}

/// Pixels of the screen for each of these pages.
pub fn scale(size: [u32; 2]) -> f32 {
    let fits = (size[0] as f32 / 1120.0).min(size[1] as f32 / 680.0);
    ((fits * 4.0).floor() / 4.0).clamp(0.75, 4.0)
}

/// A colour of Frost's pages as Minecraft's have it: black glass, grey lines and white.
fn plainer([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    match r.max(g).max(b) {
        _ if r > b.saturating_add(30) => [r, g, b, a],
        0..=39 => [0, 0, 0, a / 3 * 2],
        40..=53 => [90, 90, 90, a / 2],
        54..=90 => [110, 110, 110, a],
        light => [light.saturating_add(14), light.saturating_add(14), light.saturating_add(14), a],
    }
}

impl Ui<'_> {
    /// Pixels of the screen for one of Minecraft's on these pages.
    fn pixel(&self) -> f32 {
        (self.scale * 4.0 / 3.0).round().max(1.0)
    }

    /// One of Minecraft's pictures for buttons and fields, with borders of its own size.
    fn widget(&mut self, name: &str, area: [f32; 4]) {
        let pixel = self.pixel();
        let scale = std::mem::replace(&mut self.scale, pixel);
        let [x, y, right, bottom] =
            [area[0], area[1], area[0] + area[2], area[1] + area[3]].map(|v| (v * scale / self.scale).round());
        self.sprite(&format!("widget/{name}"), [x, y, right - x, bottom - y]);
        self.scale = scale;
    }

    pub fn text_width(&self, (face, size): (Face, f32), text: &str) -> f32 {
        if self.minecraft {
            return self.words.width(&plain(text)) * self.pixel() / self.scale;
        }
        self.art.fonts.width(face, size * self.scale, text) / self.scale
    }

    /// Frost's own letters. `y` is the middle of the capitals, `align` 0 to start at `x`, 1 to end there.
    pub fn label(&mut self, (face, size): (Face, f32), text: &str, [x, y]: [f32; 2], align: f32, color: [u8; 4]) {
        if self.minecraft {
            let color = if color == ON_ICE { WHITE } else { plainer(color) };
            let left = x - self.text_width((face, size), text) * align;
            let pixel = self.pixel();
            let scale = std::mem::replace(&mut self.scale, pixel);
            let place = [left, y].map(|v| (v * scale / self.scale).round());
            self.text(&plain(text), place[0], place[1] - 4.0, color, true);
            self.scale = scale;
            return;
        }
        let size = size * self.scale;
        let left = x * self.scale - self.art.fonts.width(face, size, text) * align;
        let line = y * self.scale + size * CAPITAL / 2.0;
        let Self { art, atlas, batch, depth, .. } = self;
        art.fonts.draw(atlas, (face, size), text, [left, line], |area, picture| batch.rect(area, *depth, picture, color));
    }

    /// As much of a text as fits.
    pub fn fitted(&self, font: (Face, f32), text: &str, width: f32) -> String {
        if self.text_width(font, text) <= width {
            return text.to_owned();
        }
        let mut short: Vec<char> = text.chars().collect();
        while !short.is_empty() {
            short.pop();
            let shown = short.iter().collect::<String>() + "...";
            if self.text_width(font, &shown) <= width {
                return shown;
            }
        }
        String::new()
    }

    /// A rectangle whose edges are on whole pixels, so that thin lines are all alike.
    fn block(&mut self, [x, y, width, height]: [f32; 4], color: [u8; 4]) {
        let color = if self.minecraft { plainer(color) } else { color };
        let s = self.scale;
        let (left, top) = ((x * s).round(), (y * s).round());
        let size = [((x + width) * s).round() - left, ((y + height) * s).round() - top];
        self.batch.fill([left, top, size[0].max(1.0), size[1].max(1.0)], self.depth, color);
    }

    fn outline(&mut self, [x, y, width, height]: [f32; 4], color: [u8; 4]) {
        self.block([x, y, width, 1.0], color);
        self.block([x, y + height - 1.0, width, 1.0], color);
        self.block([x, y, 1.0, height], color);
        self.block([x + width - 1.0, y, 1.0, height], color);
    }

    /// Any four corners, against the clock from the upper left, each with its colour.
    fn shape(&mut self, corners: [[f32; 2]; 4], colors: [[u8; 4]; 4]) {
        let scale = self.scale;
        let colors = if self.minecraft { colors.map(plainer) } else { colors };
        self.batch.quad(std::array::from_fn(|i| Point {
            position: Vec3::new(corners[i][0] * scale, corners[i][1] * scale, self.depth),
            uv: [Atlas::WHITE.x; 2],
            color: colors[i],
            flags: BRIGHT | NO_FOG,
            ..Point::default()
        }));
    }

    /// The small slanted piece of Frost's logo, which marks what is chosen.
    fn shard(&mut self, [x, y]: [f32; 2], height: f32, color: [u8; 4]) {
        let (wide, cut) = (height * 0.27, height * 0.27);
        let top = y - height / 2.0;
        let corners = [[x, top + cut], [x, top + height], [x + wide, top + height - cut], [x + wide, top]];
        self.shape(corners, [color; 4]);
    }

    /// Minecraft's letters at whole pixels, for texts that servers write.
    fn server_text(&mut self, spans: &[Span], [x, y]: [f32; 2]) {
        let scale = self.scale;
        self.scale = (scale * 1.6).round().max(1.0);
        let place = [x, y].map(|v| (v * scale / self.scale).round());
        self.text(spans, place[0], place[1], [170, 170, 170, 255], true);
        self.scale = scale;
    }
}

/// How a row of settings looks.
enum Row {
    Heading(&'static str),
    Player,
    Choice(usize),
    Key(Act),
    ResetKeys,
}

impl Menu {
    pub fn new(folder: PathBuf, jar: PathBuf) -> Self {
        let servers = settings::load(&folder, servers::FILE);
        let profiles = settings::load(&folder, Settings::PROFILES);
        Self {
            worlds: worlds::list(&folder),
            saves_in: Vec::new(),
            saves: Vec::new(),
            copying: None,
            counts: Default::default(),
            counts_of: 0,
            jar,
            shop: Shop::new(folder.clone()),
            packs: Vec::new(),
            looks: Looks::default(),
            busy: false,
            languages: Vec::new(),
            answers_to: BTreeMap::new(),
            extra: String::new(),
            edited_packs: None,
            note: None,
            java_mods: Vec::new(),
            safe: false,
            ending: Ending::Proper,
            loaders: Vec::new(),
            getting: None,
            pages: vec![Page::Home],
            folder,
            hits: Vec::new(),
            chosen: None,
            scroll: 0,
            more: false,
            group: Group::Video,
            servers,
            asker: Asker::default(),
            focus: None,
            fields: Default::default(),
            rebinding: None,
            sliding: None,
            removing: None,
            removing_profile: None,
            removing_world: None,
            resetting: false,
            answers: QUESTIONS.map(|q| q.3),
            profiles,
            error: None,
            unsaved: false,
            section: Section::Hud,
            panels: Vec::new(),
            dragged: None,
            picked: None,
            grid: false,
            preview: false,
            scenery: Scenery::default(),
            screen: [1.0; 2],
            unit: 1.0,
        }
    }

    pub fn is_open(&self) -> bool {
        !self.pages.is_empty()
    }

    pub fn is_arranging(&self) -> bool {
        matches!(self.pages.last(), Some(Page::Arrange))
    }

    /// Shows this page and nothing behind it.
    pub fn show(&mut self, page: Page) {
        self.pages.clear();
        self.open(page);
    }

    pub fn close(&mut self) {
        self.pages.clear();
        self.turn();
    }

    /// Whether light mode is on the screen, looking for settings.
    pub fn is_lightening(&self) -> bool {
        matches!(self.pages.last(), Some(Page::Light(Lighter::Trying(_))))
    }

    pub fn looks_for_a_world(&self) -> bool {
        matches!(self.pages.last(), Some(Page::Worlds | Page::NewWorld))
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self.pages.last(), Some(Page::World { .. }))
    }

    pub fn is_modding(&self) -> bool {
        matches!(self.pages.last(), Some(Page::JavaMods | Page::Shop | Page::Goods))
    }

    /// Where the player is still choosing what the game looks like.
    pub fn is_dressing(&self) -> bool {
        matches!(self.pages.last(), Some(Page::ResourcePacks | Page::Languages | Page::ShaderPacks | Page::ShaderSettings(_)))
            || self.shows_packs()
    }

    /// The world is there: nothing is in front of it any more.
    pub fn entered(&mut self) {
        self.pages.retain(|p| !matches!(p, Page::Joining(_) | Page::World { .. }));
    }

    /// What the page about something wrong says.
    pub fn message(&self) -> Option<String> {
        match self.pages.last() {
            Some(Page::Message { title, text }) => Some(format!("{title}: {}", joined(text))),
            _ => None,
        }
    }

    fn open(&mut self, page: Page) {
        match &page {
            Page::Home => {
                self.worlds = worlds::list(&self.folder);
                if let Some(last) = &self.servers.last {
                    self.asker.ask(last);
                }
            }
            Page::Servers => self.refresh(),
            Page::Worlds => self.worlds = worlds::list(&self.folder),
            // While one is copied its place on the list counts.
            Page::Saves if self.copying.is_none() => self.saves = worlds::found(&self.saves_in),
            Page::ChangeWorld(world) => {
                self.fields[Field::WorldName as usize] = Line::new(&world.name);
                self.answers = world.answers();
            }
            Page::JavaMods => {
                self.java_mods = java_mods::list(&self.folder, &self.loaders);
                self.look_at_goods();
            }
            Page::ResourcePacks => {
                self.packs = packs::list(&self.folder, &self.jar);
                self.look_at_goods();
            }
            Page::ShaderPacks => {
                self.looks.look(&self.folder);
                self.look_at_goods();
            }
            Page::NewWorld => {
                self.fields[Field::WorldName as usize] = Line::new("New world");
                self.fields[Field::Seed as usize] = Line::default();
                self.answers = QUESTIONS.map(|q| q.3);
            }
            Page::Edit(at) => {
                let server = at.and_then(|i| self.servers.list.get(i)).cloned().unwrap_or_default();
                self.fields[Field::ServerName as usize] = Line::new(&server.name);
                self.fields[Field::Address as usize] = Line::new(&server.address);
                self.edited_packs = server.packs;
            }
            _ => {}
        }
        self.focus = matches!(page, Page::Edit(_)).then_some(Field::ServerName);
        self.pages.push(page);
        self.turn();
    }

    /// Another page or part of one: nothing is chosen or half done there.
    fn turn(&mut self) {
        (self.chosen, self.scroll, self.rebinding, self.sliding, self.removing) = (None, 0, None, None, None);
        self.removing_profile = None;
        self.removing_world = None;
        self.resetting = false;
        self.error = None;
        self.shop.said = None;
        (self.shop.waiting, self.shop.fresh) = (None, None);
        self.hits.clear();
    }

    fn back(&mut self) {
        self.pages.pop();
        self.focus = None;
        self.turn();
        match self.pages.last() {
            Some(Page::Shop) => self.back_to_shop(),
            // They may have changed in Frost Discover.
            Some(Page::JavaMods) => self.java_mods = java_mods::list(&self.folder, &self.loaders),
            Some(Page::ResourcePacks) => self.packs = packs::list(&self.folder, &self.jar),
            Some(Page::ShaderPacks) => self.looks.look(&self.folder),
            _ => {}
        }
    }

    fn refresh(&mut self) {
        for server in &self.servers.list {
            self.asker.ask(&server.address);
        }
    }

    /// The world on this computer has been saved.
    pub fn show_worlds(&mut self) {
        self.open(Page::Worlds);
    }

    /// What the server of a world is doing.
    pub fn doing(&mut self, text: String) {
        if let Some(Page::World { doing, .. }) = self.pages.last_mut() {
            *doing = text;
        }
    }

    /// Whether the server waits for an answer of the player.
    pub fn asks(&self) -> bool {
        self.pages.iter().any(|p| matches!(p, Page::ServerPacks { .. } | Page::Rules { .. }))
    }

    /// Asks about the rules of a server, once for each text, and tells it when the player agrees.
    pub fn show_rules(&mut self, game: &mut Game, address: &str) {
        let Some(rules) = &game.rules else { return };
        let server = self.servers.list.iter_mut().find(|s| s.address == address);
        let known = server.as_ref().is_some_and(|s| s.rules.as_ref() == Some(rules));
        let asked = self.pages.iter().position(|p| matches!(p, Page::Rules { .. }));
        let agrees = asked.is_some_and(|i| matches!(self.pages[i], Page::Rules { agreed: true, .. }));
        if known || agrees {
            game.send(&frost_net::send::accept_rules());
            let rules = game.rules.take();
            if let Some(server) = server.filter(|_| !known) {
                server.rules = rules;
                self.save_servers();
            }
            asked.map(|i| self.pages.remove(i));
        } else if asked.is_none() {
            self.open(Page::Rules { text: rules.clone(), agreed: false });
        }
    }

    /// Shows a page in front of the one that is there, which comes back afterwards.
    pub fn show_above(&mut self, page: Page) {
        self.open(page);
    }

    /// What the player has said about the resource packs of a server.
    pub fn allows_packs(&self, address: &str) -> Option<bool> {
        let known = self.servers.list.iter().find(|s| s.address == address).and_then(|s| s.packs);
        known.or_else(|| self.answers_to.get(address).copied())
    }

    /// `world` if it is one on this computer.
    pub fn joined(&mut self, address: &str, world: Option<String>) {
        if world.is_none() {
            self.servers.last = Some(address.to_owned());
        }
        self.servers.last_world = world;
        self.save_servers();
    }

    fn save_profiles(&mut self) {
        self.error = settings::save(&self.folder, Settings::PROFILES, &self.profiles).err();
    }

    fn save_servers(&mut self) {
        self.error = settings::save(&self.folder, servers::FILE, &self.servers).err();
    }

    /// Writes down what was changed elsewhere.
    pub fn keep(&mut self, settings: &Settings) {
        self.unsaved = true;
        self.save_settings(settings);
    }

    fn save_settings(&mut self, settings: &Settings) {
        if std::mem::take(&mut self.unsaved) {
            self.error = settings::save(&self.folder, Settings::FILE, settings).err();
        }
    }

    /// Handles a press while a page is open. `mouse` is in the units of the pages.
    pub fn press(&mut self, press: &Press, held: Held, mouse: [f32; 2], settings: &mut Settings) -> Option<Order> {
        if let Some(act) = self.rebinding {
            let bind = match press {
                Press::Key(KeyCode::Escape) => None,
                Press::Key(KeyCode::Backspace | KeyCode::Delete) => Some(None),
                Press::Key(key) => Some(Some(Bind::Key(*key))),
                Press::Down(button) => Some(Some(Bind::Mouse(*button))),
                _ => return None,
            };
            self.rebinding = None;
            settings.keys.set(act, bind?);
            return Some(self.changed(settings, true));
        }
        if let (Some(field), true) = (self.focus, matches!(press, Press::Key(_) | Press::Text(_))) {
            return self.write(field, press, held, settings);
        }
        if self.is_arranging() {
            return self.arrange(press, held, mouse, settings);
        }
        match press {
            Press::Down(0) => {
                self.focus = None;
                self.chosen = None;
                let (area, what) = self.hits.iter().rev().find(|(area, _)| inside(mouse, *area)).cloned()?;
                if let Do::Slider(target) = what {
                    self.sliding = Some((target, area));
                    return self.slide(mouse[0], settings);
                }
                self.act(what, settings)
            }
            Press::Moved => {
                self.chosen = None;
                self.slide(mouse[0], settings)
            }
            Press::Up(0) => {
                self.sliding = None;
                self.save_settings(settings);
                None
            }
            Press::Wheel(up) => {
                // Lines of a text are lower than the rows of a list.
                let rows = if matches!(self.pages.last(), Some(Page::Goods)) { 3 } else { 1 };
                if *up > 0.0 {
                    self.scroll = self.scroll.saturating_sub(rows);
                } else if self.more {
                    self.scroll += rows;
                }
                None
            }
            Press::Key(key) => self.key(*key, held, settings),
            _ => None,
        }
    }

    fn key(&mut self, key: KeyCode, held: Held, settings: &mut Settings) -> Option<Order> {
        let count = self.hits.len();
        match key {
            KeyCode::Escape => {
                // The main menu stays, and so does the way to a server until it is stopped.
                if self.pages.len() > 1
                    || matches!(
                        self.pages.last(),
                        Some(
                            Page::Pause { .. }
                                | Page::Modules
                                | Page::Settings
                                | Page::ShaderPacks
                                | Page::Light(Lighter::Done(..))
                        )
                    )
                {
                    return self.act(Do::Back, settings);
                }
                if let Some(Page::Light(what)) = self.pages.last() {
                    let what = if matches!(what, Lighter::Trying(_)) { Wear::Stop } else { Wear::Heavy };
                    return self.act(Do::Shaders(what), settings);
                }
                if matches!(self.pages.last(), Some(Page::Joining(_) | Page::Message { .. } | Page::World { cancel: true, .. })) {
                    return self.act(Do::Leave, settings);
                }
            }
            KeyCode::Tab | KeyCode::ArrowDown | KeyCode::ArrowUp if count > 0 => {
                let back = key == KeyCode::ArrowUp || (key == KeyCode::Tab && held.shift);
                self.chosen = Some(match (self.chosen, back) {
                    (None, false) => 0,
                    (None, true) => count - 1,
                    (Some(i), false) => (i + 1) % count,
                    (Some(i), true) => (i + count - 1) % count,
                });
            }
            KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                let (_, Do::Slider(target)) = *self.hits.get(self.chosen?)? else { return None };
                let Kind::Slider { from, to, step, .. } = target.kind() else { return None };
                let by = if key == KeyCode::ArrowLeft { -step } else { *step };
                target.set(settings, (target.get(settings) + by).clamp(*from, *to));
                return Some(self.changed(settings, true));
            }
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                let (_, what) = self.hits.get(self.chosen?).cloned()?;
                return self.act(what, settings);
            }
            KeyCode::PageDown if self.more => self.scroll += 4,
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(4),
            _ => {}
        }
        None
    }

    fn write(&mut self, field: Field, press: &Press, held: Held, settings: &mut Settings) -> Option<Order> {
        let line = &mut self.fields[field as usize];
        let most = match field {
            Field::Player => 16,
            Field::Profile | Field::WorldName | Field::Seed => 32,
            Field::Search => 64,
            _ => 128,
        };
        match press {
            Press::Key(KeyCode::KeyV) if held.control => line.insert(&crate::system::pasted().unwrap_or_default(), most),
            Press::Text(text) if !held.control || held.alt => line.insert(text, most),
            Press::Key(key) if line.key(*key) => {}
            Press::Key(KeyCode::Escape) => {
                self.focus = None;
                return self.key(KeyCode::Escape, held, settings);
            }
            Press::Key(KeyCode::Tab) if matches!(field, Field::WorldName | Field::Seed) => {
                self.focus = Some(if field == Field::Seed { Field::WorldName } else { Field::Seed });
            }
            Press::Key(KeyCode::Tab) if matches!(field, Field::ServerName | Field::Address) => {
                self.focus = Some(if field == Field::Address { Field::ServerName } else { Field::Address });
            }
            Press::Key(KeyCode::Enter | KeyCode::NumpadEnter) => {
                self.focus = None;
                return match field {
                    Field::Player => None,
                    Field::Search => self.act(Do::Shop(Ask::Search), settings),
                    Field::Profile => self.act(Do::SaveProfile(None), settings),
                    Field::WorldName | Field::Seed => self.act(Do::CreateWorld, settings),
                    _ => self.act(Do::SaveServer, settings),
                };
            }
            _ => return None,
        }
        if field == Field::Player {
            let name = &self.fields[Field::Player as usize].text;
            if is_player_name(name) && *name != settings.player {
                settings.player.clone_from(name);
                return Some(self.changed(settings, true));
            }
        }
        None
    }

    fn changed(&mut self, settings: &Settings, save: bool) -> Order {
        self.unsaved = true;
        if save {
            self.save_settings(settings);
        }
        Order::Changed
    }

    fn slide(&mut self, x: f32, settings: &mut Settings) -> Option<Order> {
        let (target, [left, _, width, _]) = self.sliding?;
        let Kind::Slider { from, to, step, .. } = *target.kind() else { return None };
        let part = ((x - left) / width).clamp(0.0, 1.0);
        let value = (from + ((to - from) * part / step).round() * step).clamp(from, to);
        if value == target.get(settings) {
            return None;
        }
        target.set(settings, value);
        Some(self.changed(settings, false))
    }

    fn act(&mut self, what: Do, settings: &mut Settings) -> Option<Order> {
        if let Do::Shop(what) = what {
            return self.shop(what);
        }
        let removing = self.removing.take();
        let removing_profile = self.removing_profile.take();
        let removing_world = self.removing_world.take();
        let resetting = std::mem::take(&mut self.resetting);
        match what {
            Do::Shaders(what) => return Some(self.wear(what, settings)),
            Do::Worlds => {
                self.open(Page::Worlds);
            }
            Do::JavaMods => {
                // Its question is asked anew when the world is chosen again.
                self.pages.retain(|p| !matches!(p, Page::Lacking(..)));
                self.open(Page::JavaMods);
            }
            Do::GetLoader(loader) => {
                (self.getting, self.error) = (Some(loader), None);
                return Some(Order::GetLoader(loader));
            }
            Do::ModFolder => self.error = java_mods::open_folder(&self.folder).err(),
            Do::ResourcePacks => self.open(Page::ResourcePacks),
            Do::Languages => self.open(Page::Languages),
            Do::Speak(at) => {
                settings.language.clone_from(&self.languages.get(at)?.0);
                return Some(self.changed(settings, true));
            }
            Do::PackFolder => self.error = packs::open_folder(&self.folder).err(),
            Do::SwitchPack(at) | Do::RaisePack(at) => {
                let change = if matches!(what, Do::SwitchPack(_)) { packs::switch } else { packs::raise };
                self.error = change(&self.folder, self.packs.get(at)?).err();
                self.looks.changed = true;
                self.packs = packs::list(&self.folder, &self.jar);
            }
            Do::NextPacks => {
                self.edited_packs = match self.edited_packs {
                    None => Some(true),
                    Some(true) => Some(false),
                    Some(false) => None,
                }
            }
            Do::AllowPacks(yes) => {
                if let Some(Page::ServerPacks { address, .. }) = self.pages.pop() {
                    match self.servers.list.iter_mut().find(|s| s.address == address) {
                        Some(server) => server.packs = Some(yes),
                        None => drop(self.answers_to.insert(address, yes)),
                    }
                    self.save_servers();
                }
            }
            Do::AcceptRules => {
                if let Some(Page::Rules { agreed, .. }) = self.pages.last_mut() {
                    *agreed = true;
                }
            }
            Do::NewWorld => self.open(Page::NewWorld),
            Do::ChangeWorld(at) => self.open(Page::ChangeWorld(Box::new(self.worlds.get(at)?.clone()))),
            Do::Saves => self.open(Page::Saves),
            Do::Statistics => {
                self.counts = Default::default();
                self.open(Page::Statistics);
                return Some(Order::Statistics);
            }
            Do::Counts(group) => {
                self.counts_of = group;
                self.turn();
            }
            Do::CopyWorld(at) => {
                let (from, world) = self.saves.get(at)?;
                self.copying = Some((at, worlds::copy(from.clone(), &self.folder, &world.name)));
            }
            Do::StopCopying => {
                if let Some((_, copying)) = &self.copying {
                    copying.stop.store(true, Ordering::Relaxed);
                }
            }
            Do::CreateWorld if matches!(self.pages.last(), Some(Page::ChangeWorld(_))) => {
                if let Some(Page::ChangeWorld(world)) = self.pages.pop() {
                    self.error = world.change(&self.folder, &self.fields[Field::WorldName as usize].text, self.answers).err();
                    self.worlds = worlds::list(&self.folder);
                }
            }
            Do::CreateWorld => {
                let [.., name, seed] = &self.fields;
                let (world, birth) = World::new(&self.folder, &name.text, &seed.text, self.answers);
                return Some(self.start(world, Some(birth)));
            }
            Do::Play(at) => {
                let world = self.worlds.get(at)?.clone();
                return Some(self.start(world, None));
            }
            Do::RemoveWorld(at) if removing_world == Some(at) => {
                self.error = worlds::remove(&self.folder, self.worlds.get(at)?).err();
                self.worlds = worlds::list(&self.folder);
            }
            Do::RemoveWorld(at) => self.removing_world = Some(at),
            Do::Usual => return Some(Order::Usual),
            Do::Reports => self.error = crate::system::open_folder(&self.folder).err(),
            Do::ReadLicence => crate::system::open_link("https://aka.ms/MinecraftEULA"),
            Do::Agree => {
                if let Err(error) = worlds::agree(&self.folder) {
                    self.error = Some(error);
                } else if let Some(Page::Licence(wanted)) = self.pages.pop() {
                    let (world, birth) = *wanted;
                    return Some(self.start(world, birth));
                }
            }
            Do::OpenAnyway => {
                if let Some(Page::Lacking(mut world, _)) = self.pages.pop() {
                    world.mods.clear();
                    return Some(self.start(*world, None));
                }
            }
            Do::Next(Target::Question(i)) => {
                let count = match &QUESTIONS[i].2 {
                    // A world cannot become a hardcore one.
                    Kind::Pick(_) if i == 0 && matches!(self.pages.last(), Some(Page::ChangeWorld(_))) => 3,
                    Kind::Pick(names) => names.len(),
                    _ => 2,
                };
                self.answers[i] = (self.answers[i] + 1.0) % count as f32;
                if i == 0 && matches!(self.pages.last(), Some(Page::NewWorld)) {
                    // As in Minecraft, creative worlds have them unless the player says otherwise.
                    self.answers[COMMANDS] = f32::from(u8::from(self.answers[0] == 1.0));
                }
            }
            Do::Servers => self.open(Page::Servers),
            Do::Settings => {
                self.fields[Field::Player as usize] = Line::new(&settings.player);
                self.open(Page::Settings);
            }
            Do::Back => self.back(),
            Do::Dialog => {
                self.pages.clear();
                return Some(Order::Dialog);
            }
            Do::Banner(step) => {
                let (scene, seed) = backdrop::parse(&settings.banner).unwrap_or_default();
                let scene = (scene as i32 + step).rem_euclid(backdrop::SCENES.len() as i32) as usize;
                // Never the same one again.
                let other = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.subsec_micros() % 999);
                let seed = if step == 0 { (seed + 1 + other) % 1000 } else { seed };
                settings.banner = format!("{}:{seed}", backdrop::SCENES[scene].0);
                return Some(self.changed(settings, true));
            }
            Do::Quit => return Some(Order::Quit),
            Do::Leave => return Some(Order::Leave),
            Do::Join(address) => return Some(Order::Join(address)),
            Do::Edit(at) => self.open(Page::Edit(at)),
            Do::Remove(at) if removing == Some(at) => {
                self.servers.list.remove(at);
                self.save_servers();
            }
            Do::Remove(at) => self.removing = Some(at),
            Do::SaveServer => {
                let [_, name, address, ..] = &self.fields;
                let address = address.text.trim().to_owned();
                if servers::split(&address).is_none() {
                    self.error = Some("This is not an address. It looks like play.example.org or 192.168.1.5:25565.".into());
                    return None;
                }
                let name = if name.text.trim().is_empty() { address.clone() } else { name.text.trim().to_owned() };
                let server = Server { name, address, packs: self.edited_packs, rules: None };
                if let Some(Page::Edit(at)) = self.pages.last() {
                    match at.and_then(|i| self.servers.list.get_mut(i)) {
                        Some(old) => *old = server,
                        None => self.servers.list.push(server),
                    }
                }
                self.back();
                self.save_servers();
                self.refresh();
            }
            Do::Refresh => self.refresh(),
            Do::Group(group) => {
                self.group = group;
                self.turn();
            }
            Do::Next(target) => {
                let count = if let Kind::Pick(names) = target.kind() { names.len() } else { 2 };
                target.set(settings, (target.get(settings) + 1.0) % count as f32);
                return Some(self.changed(settings, true));
            }
            Do::Modules => self.open(Page::Modules),
            Do::Module(i) => self.open(Page::Module(i)),
            Do::Grid => self.grid ^= true,
            Do::Preview => self.preview = true,
            Do::ResetSpots if !resetting => self.resetting = true,
            Do::ResetSpots => {
                settings.modules.reset_spots();
                return Some(self.changed(settings, true));
            }
            Do::Arrange => {
                (self.picked, self.preview) = (None, false);
                self.open(Page::Arrange);
            }
            Do::Section(section) => {
                self.section = section;
                self.turn();
            }
            Do::Profiles => {
                self.fields[Field::Profile as usize] = Line::default();
                self.open(Page::Profiles);
            }
            Do::LoadProfile(name) => {
                settings.take(self.profiles.get(&name)?.clone());
                return Some(self.changed(settings, true));
            }
            Do::SaveProfile(name) => {
                let new = self.fields[Field::Profile as usize].text.trim().to_owned();
                let name = name.unwrap_or(new);
                if name.is_empty() {
                    self.focus = Some(Field::Profile);
                    return None;
                }
                self.fields[Field::Profile as usize] = Line::default();
                self.profiles.insert(name, settings.clone());
                self.save_profiles();
            }
            Do::RemoveProfile(name) if removing_profile.as_ref() == Some(&name) => {
                self.profiles.remove(&name);
                self.save_profiles();
            }
            Do::RemoveProfile(name) => self.removing_profile = Some(name),
            Do::ResetModule(i) => {
                settings.modules.reset(MODULES[i].id);
                return Some(self.changed(settings, true));
            }
            Do::Rebind(act) => self.rebinding = Some(act),
            Do::ResetKeys => {
                settings.keys.reset();
                return Some(self.changed(settings, true));
            }
            Do::Advanced(on) => {
                settings.advanced = on;
                self.turn();
                return Some(self.changed(settings, true));
            }
            Do::Focus(field) => self.focus = Some(field),
            Do::Slider(_) | Do::Shop(_) => return None,
        }
        Some(Order::Click)
    }

    /// Opens the world with this name again. Asks first if it needs mods that are gone.
    pub fn reopen(&mut self, name: &str) -> Option<Order> {
        self.show(Page::Home);
        self.open(Page::Worlds);
        let world = self.worlds.iter().find(|w| w.name == name)?.clone();
        Some(self.start(world, None))
    }

    /// Opens a world, after the questions about the licence and about mods that are missing, if there are any.
    fn start(&mut self, mut world: World, birth: Option<Birth>) -> Order {
        if world.ours {
            // Without Minecraft's server and without mods there is nothing to ask.
            return Order::World(Box::new(world), birth);
        }
        let mods =
            if self.loaders.contains(&Loader::Fabric) && !self.safe { java_mods::with_things(&self.folder) } else { Vec::new() };
        let lacking: Vec<_> = world.mods.iter().filter(|m| !mods.contains(m)).cloned().collect();
        if !lacking.is_empty() {
            self.open(Page::Lacking(Box::new(world), lacking));
            return Order::Click;
        }
        world.mods = mods;
        if worlds::has_agreed(&self.folder) {
            return Order::World(Box::new(world), birth);
        }
        self.open(Page::Licence(Box::new((world, birth))));
        Order::Click
    }

    /// Notes a place that can be clicked. `true` if the mouse or the keyboard is there.
    fn hit(&mut self, ui: &Ui, area: [f32; 4], what: Do) -> bool {
        self.hits.push((area, what));
        match self.chosen {
            Some(chosen) => chosen == self.hits.len() - 1,
            None => ui.is_over(area) && self.sliding.is_none() && self.rebinding.is_none(),
        }
    }

    /// `playing` if there is a world behind the pages. `time` in seconds, for what moves.
    pub fn draw(&mut self, ui: &mut Ui, settings: &Settings, playing: bool, time: f32) {
        self.asker.receive(ui.words);
        if let Some(result) = self.copying.as_ref().and_then(|c| c.1.result.try_recv().ok()) {
            let stopped = self.copying.take().is_some_and(|c| c.1.stop.load(Ordering::Relaxed));
            self.worlds = worlds::list(&self.folder);
            if matches!(self.pages.last(), Some(Page::Saves)) && result.is_ok() {
                self.pages.pop();
                self.turn();
            }
            self.error = result.err().filter(|_| !stopped);
        }
        let Some(page) = self.pages.pop() else { return };
        self.receive_goods(&page);
        self.hits.clear();
        (self.screen, self.unit) = (ui.size.map(|s| s * ui.scale), ui.scale);
        if !playing {
            self.scenery.draw(ui, settings, time);
        } else {
            self.scenery.frames.clear();
        }
        match &page {
            Page::Home => self.draw_home(ui, settings),
            Page::Pause { own } => self.draw_pause(ui, *own),
            Page::Worlds => self.draw_worlds(ui, playing),
            Page::NewWorld => self.draw_new_world(ui, settings, playing, None),
            Page::ChangeWorld(world) => self.draw_new_world(ui, settings, playing, Some(world)),
            Page::Saves => self.draw_saves(ui, playing),
            Page::Statistics => self.draw_counts(ui, playing),
            Page::JavaMods => self.draw_java_mods(ui, playing),
            Page::ResourcePacks => self.draw_packs(ui, playing),
            Page::ShaderPacks => self.draw_shader_packs(ui, playing),
            Page::Light(what) => self.draw_light(ui, what),
            Page::ShaderSettings(screen) => self.draw_shader_settings(ui, settings, screen, playing),
            Page::Shop => self.draw_shop(ui, playing),
            Page::Goods => self.draw_goods(ui, playing),
            Page::Languages => self.draw_languages(ui, settings, playing),
            Page::Licence(_) => {
                let [left, _] = self.sheet(ui, "Before your first world", playing);
                let lines = [
                    "Worlds on this computer run on Minecraft's own server, which Frost starts from your Minecraft files.",
                    "Its use is covered by the Minecraft End User License Agreement.",
                ];
                for (i, line) in lines.iter().enumerate() {
                    ui.label(NORMAL, line, [left, 124.0 + 24.0 * i as f32], 0.0, TEXT);
                }
                self.button(ui, [left, 188.0, 190.0, 38.0], "Read the agreement", Do::ReadLicence, false);
                self.button(ui, [left + 202.0, 188.0, 190.0, 38.0], "I agree, play", Do::Agree, true);
            }
            Page::Lacking(world, mods) => {
                let [left, right] = self.sheet(ui, "Mods are missing", playing);
                let first = format!("\u{201c}{}\u{201d} was played with mods that are not on now:", world.name);
                let first = ui.fitted(NORMAL, &first, right - left);
                ui.label(NORMAL, &first, [left, 124.0], 0.0, TEXT);
                let names = ui.fitted(NORMAL, &mods.join(", "), right - left);
                ui.label(NORMAL, &names, [left, 148.0], 0.0, ICE);
                ui.label(
                    NORMAL,
                    "Without them, their blocks and items disappear from the world for good.",
                    [left, 172.0],
                    0.0,
                    TEXT,
                );
                self.button(ui, [left, 212.0, 190.0, 38.0], "Java mods", Do::JavaMods, true);
                self.button(ui, [left + 202.0, 212.0, 190.0, 38.0], "Open without them", Do::OpenAnyway, false);
            }
            Page::World { name, doing, cancel } => {
                self.shade(ui, playing);
                let [width, height] = ui.size;
                let name = ui.fitted(TITLE, name, width - 128.0);
                ui.label(TITLE, &name, [width / 2.0, height / 2.0 - 40.0], 0.5, TEXT);
                ui.label(NORMAL, doing, [width / 2.0, height / 2.0], 0.5, MUTED);
                waiting(ui, time);
                if *cancel {
                    self.button(ui, [width / 2.0 - 60.0, height / 2.0 + 72.0, 120.0, 36.0], "Cancel", Do::Leave, false);
                }
            }
            Page::Servers => self.draw_servers(ui, playing),
            Page::Edit(at) => self.draw_edit(ui, at.is_some(), playing),
            Page::Settings => self.draw_settings(ui, settings, playing),
            Page::Modules => self.draw_modules(ui, settings, playing),
            Page::Module(i) => self.draw_module(ui, settings, *i, playing),
            Page::Arrange => self.draw_arranging(ui, settings),
            Page::Profiles => self.draw_profiles(ui, settings, playing),
            Page::Joining(address) => {
                self.shade(ui, playing);
                let [width, height] = ui.size;
                ui.label(TITLE, "Joining", [width / 2.0, height / 2.0 - 40.0], 0.5, TEXT);
                ui.label(NORMAL, address, [width / 2.0, height / 2.0], 0.5, MUTED);
                waiting(ui, time);
                if let Some(note) = &self.note {
                    ui.label(SMALL, note, [width / 2.0, height / 2.0 + 130.0], 0.5, MUTED);
                }
                self.button(ui, [width / 2.0 - 60.0, height / 2.0 + 72.0, 120.0, 36.0], "Cancel", Do::Leave, false);
            }
            Page::ServerPacks { source, forced, prompt, .. } => {
                let [left, width] = self.sheet(ui, "The server has a resource pack", playing);
                let about =
                    "It changes pictures, models, letters and sounds while you are there. Your answer is kept for this server.";
                ui.label(NORMAL, about, [left, 124.0], 0.0, TEXT);
                let source = ui.fitted(NORMAL, &format!("It is downloaded from {source}."), width);
                ui.label(NORMAL, &source, [left, 148.0], 0.0, MUTED);
                self.button(ui, [left, 180.0, 160.0, 38.0], "Use it", Do::AllowPacks(true), true);
                if *forced {
                    self.button(ui, [left + 172.0, 180.0, 160.0, 38.0], "Leave", Do::Leave, false);
                    ui.label(SMALL, "This server is only for players who use it.", [left + 348.0, 199.0], 0.0, WARNING);
                } else {
                    self.button(ui, [left + 172.0, 180.0, 160.0, 38.0], "Play without it", Do::AllowPacks(false), false);
                }
                let zoom = (ui.scale * 1.6).round().max(1.0) / ui.scale;
                for (i, line) in ui.words.wrap(prompt, width / zoom).iter().take(14).enumerate() {
                    ui.server_text(line, [left, 250.0 + 10.0 * zoom * i as f32]);
                }
            }
            Page::Rules { text, .. } => {
                let [left, width] = self.sheet(ui, "The rules of this server", playing);
                self.button(ui, [left, 112.0, 160.0, 38.0], "Agree and play", Do::AcceptRules, true);
                self.button(ui, [left + 172.0, 112.0, 160.0, 38.0], "Leave", Do::Leave, false);
                let zoom = (ui.scale * 1.6).round().max(1.0) / ui.scale;
                let lines: Vec<_> = text
                    .lines()
                    .map(|l| if l.is_empty() { " " } else { l })
                    .flat_map(|l| ui.words.wrap(&plain(l), width / zoom))
                    .collect();
                let rows = ((ui.size[1] - 190.0) / (10.0 * zoom)) as usize;
                self.scroll = self.scroll.min(lines.len().saturating_sub(rows));
                self.more = self.scroll + rows < lines.len();
                for (i, line) in lines.iter().skip(self.scroll).take(rows).enumerate() {
                    ui.server_text(line, [left, 176.0 + 10.0 * zoom * i as f32]);
                }
            }
            Page::Message { title, text } => {
                self.shade(ui, playing);
                let [width, height] = ui.size;
                ui.label(TITLE, title, [width / 2.0, height / 2.0 - 80.0], 0.5, TEXT);
                let zoom = (ui.scale * 1.6).round().max(1.0) / ui.scale;
                let lines = ui.words.wrap(text, 620.0 / zoom);
                let lines = &lines[..lines.len().min(14)];
                for (i, line) in lines.iter().enumerate() {
                    let left = (width - ui.words.width(line) * zoom) / 2.0;
                    ui.server_text(line, [left, height / 2.0 - 40.0 + 10.0 * zoom * i as f32]);
                }
                let below = (10.0 * zoom * lines.len() as f32 - 12.0).max(90.0);
                self.button(ui, [width / 2.0 - 90.0, height / 2.0 + below, 180.0, 36.0], "Back to the menu", Do::Leave, true);
            }
        }
        self.draw_change(ui, playing);
        if let Some(error) = self.error.clone() {
            let [width, height] = ui.size;
            let error = ui.fitted(NORMAL, &error, width - 128.0);
            ui.block([0.0, height - 36.0, width, 36.0], color(0x4a2320, 255));
            ui.label(NORMAL, &error, [64.0, height - 18.0], 0.0, TEXT);
        }
        self.pages.push(page);
        self.draw_busy(ui);
    }

    /// Also without a page, before Frost stands still.
    pub fn draw_busy(&self, ui: &mut Ui) {
        if self.busy {
            let [middle, y] = [ui.size[0] / 2.0, ui.size[1] / 2.0];
            ui.block([middle - 230.0, y - 32.0, 460.0, 64.0], RAISED);
            ui.block([middle - 230.0, y - 32.0, 3.0, 64.0], ICE);
            ui.label(STRONG, "Getting the new look ready. This takes a few seconds.", [middle, y], 0.5, TEXT);
        }
    }

    /// Darkens what is behind a page.
    fn shade(&self, ui: &mut Ui, playing: bool) {
        let size = ui.size;
        ui.block([0.0, 0.0, size[0], size[1]], color(BACKGROUND, if playing { 215 } else { 235 }));
    }

    fn button(&mut self, ui: &mut Ui, area @ [x, y, width, height]: [f32; 4], text: &str, what: Do, main: bool) -> bool {
        let over = self.hit(ui, area, what);
        if ui.minecraft {
            ui.widget(if over { "button_highlighted" } else { "button" }, area);
            let text = ui.fitted(STRONG, text, width - 6.0);
            ui.label(STRONG, &text, [x + width / 2.0, y + height / 2.0], 0.5, WHITE);
            return over;
        }
        let (back, front) = match (main, over) {
            (true, true) => (BRIGHT_ICE, ON_ICE),
            (true, false) => (ICE, ON_ICE),
            (false, true) => (HOVER, TEXT),
            (false, false) => (RAISED, TEXT),
        };
        ui.block(area, back);
        if !main {
            ui.outline(area, STRONG_LINE);
        }
        ui.label(STRONG, text, [x + width / 2.0, y + height / 2.0], 0.5, front);
        over
    }

    /// The large list at the left of the main menu and the pause menu.
    fn entries(&mut self, ui: &mut Ui, x: f32, mut y: f32, entries: &[(&str, Do)]) {
        for (text, what) in entries {
            let font = (Face::Display, 28.0);
            let width = ui.text_width(font, text);
            let over = self.hit(ui, [x - 24.0, y - 22.0, width + 48.0, 44.0], what.clone());
            if over {
                ui.shard([x - 20.0, y], 24.0, ICE);
            }
            ui.label(font, text, [x, y], 0.0, if over { WHITE } else { color(0xc4d2d9, 255) });
            y += 48.0;
        }
    }

    /// Minecraft's column of buttons, whose first row is at `top`. Two in a row are half as wide.
    fn column(&mut self, ui: &mut Ui, top: f32, rows: &[&[(String, Do)]]) {
        // One of Minecraft's pixels.
        let u = ui.pixel() / ui.scale;
        for (i, row) in rows.iter().enumerate() {
            let wide = (204.0 / row.len() as f32 - 4.0) * u;
            for (k, (text, what)) in row.iter().enumerate() {
                let x = ui.size[0] / 2.0 - 100.0 * u + k as f32 * (wide + 4.0 * u);
                self.button(ui, [x, top + i as f32 * 24.0 * u, wide, 20.0 * u], text, what.clone(), false);
            }
        }
    }

    fn draw_title(&mut self, ui: &mut Ui) {
        let [width, height] = ui.size;
        let u = ui.pixel() / ui.scale;
        for (name, [w, h], y) in [("minecraft", [256.0, 44.0], 30.0), ("edition", [128.0, 14.0], 67.0)] {
            if let Some(whole) = ui.art.texture(ui.atlas, &format!("gui/title/{name}")) {
                let seen = whole.part(0.0, 0.0, whole.width, whole.width * h / w);
                ui.picture([width / 2.0 - w * u / 2.0, y * u, w * u, h * u], seen, WHITE);
            }
        }
        let say = |key: &str| ui.words.say(key);
        let rows: [&[_]; 4] = [
            &[(say("menu.singleplayer"), Do::Worlds)],
            &[(say("menu.multiplayer"), Do::Servers)],
            &[("Mods".into(), Do::JavaMods)],
            &[(say("menu.options"), Do::Settings), (say("menu.quit"), Do::Quit)],
        ];
        self.column(ui, (height / 4.0 + 48.0 * u).max(88.0 * u), &rows);
        let about = format!("Frost Native {}  /  Minecraft {}", env!("CARGO_PKG_VERSION"), version().name);
        ui.label(SMALL, &about, [4.0, height - 6.0 * u], 0.0, WHITE);
        if self.safe {
            self.draw_safe_mode(ui);
        }
    }

    /// Changes the banner while the player looks at it.
    fn draw_banner_choice(&mut self, ui: &mut Ui, settings: &Settings) {
        let (scene, _) = backdrop::parse(&settings.banner).unwrap_or_default();
        let [x, y] = [ui.size[0] - 72.0 - 372.0, if self.safe { 236.0 } else { 72.0 }];
        for (left, step, side) in [(0.0, -1, -1.0), (180.0, 1, 1.0)] {
            self.button(ui, [x + left, y, 36.0, 36.0], "", Do::Banner(step), false);
            let (tip, middle) = (x + left + 18.0 + 4.0 * side, y + 18.0);
            let back = tip - 8.0 * side;
            ui.shape([[back, middle - 6.0], [back, middle + 6.0], [tip, middle], [tip, middle]], [TEXT; 4]);
        }
        ui.block([x + 36.0, y, 144.0, 36.0], PANEL);
        ui.label(NORMAL, backdrop::SCENES[scene].1, [x + 108.0, y + 18.0], 0.5, TEXT);
        self.button(ui, [x + 228.0, y, 144.0, 36.0], "New landscape", Do::Banner(0), false);
    }

    fn draw_safe_mode(&mut self, ui: &mut Ui) {
        // Minecraft's name is above.
        let top = if ui.minecraft { ui.size[1] - 172.0 } else { 72.0 };
        let [x, y, wide, high] = [ui.size[0] - 72.0 - 420.0, top, 420.0, 148.0];
        ui.block([x, y, wide, high], PANEL);
        ui.block([x, y, 3.0, high], ICE);
        ui.label((Face::Strong, 18.0), "Safe Mode", [x + 20.0, y + 26.0], 0.0, TEXT);
        let why = match self.ending {
            Ending::Proper => "Frost runs without some things for now.",
            Ending::Cut => "Frost was closed before it could finish last time.",
            Ending::Crashed => "Frost crashed last time. What happened is in crash.txt.",
        };
        ui.label(NORMAL, why, [x + 20.0, y + 52.0], 0.0, TEXT);
        ui.label(NORMAL, "Your packs, shaders and Java mods are not used.", [x + 20.0, y + 74.0], 0.0, MUTED);
        self.button(ui, [x + 20.0, y + 96.0, 170.0, 36.0], "Leave Safe Mode", Do::Usual, true);
        if self.ending == Ending::Crashed {
            self.button(ui, [x + 202.0, y + 96.0, 150.0, 36.0], "Show the report", Do::Reports, false);
        }
    }

    fn draw_home(&mut self, ui: &mut Ui, settings: &Settings) {
        if ui.minecraft {
            return self.draw_title(ui);
        }
        let [width, height] = ui.size;
        // Dark at the left, where the words are.
        let (dark, clear) = (color(BACKGROUND, 235), color(BACKGROUND, 0));
        ui.shape([[0.0, 0.0], [0.0, height], [width * 0.62, height], [width * 0.62, 0.0]], [dark, dark, clear, clear]);
        logo(ui, [72.0, 72.0], 64.0);
        let top = (height * 0.42).max(230.0);
        self.entries(
            ui,
            72.0,
            top,
            &[
                ("Worlds", Do::Worlds),
                ("Servers", Do::Servers),
                ("Discover", Do::Shop(Ask::Open(Goods::Mod))),
                ("Modules", Do::Modules),
                ("Settings", Do::Settings),
                ("Quit", Do::Quit),
            ],
        );
        let about = format!("Frost Native {}  /  Minecraft {}", env!("CARGO_PKG_VERSION"), version().name);
        ui.label(SMALL, &about, [72.0, height - 40.0], 0.0, FAINT);
        if self.safe {
            self.draw_safe_mode(ui);
        }
        self.draw_banner_choice(ui, settings);
        let world = self.servers.last_world.as_ref().and_then(|name| self.worlds.iter().position(|w| w.name == *name));
        let (name, (state, tone), what) = match (world, self.servers.last.clone()) {
            (Some(i), _) => (self.worlds[i].name.clone(), (self.worlds[i].about(), MUTED), Do::Play(i)),
            (None, Some(last)) => {
                let name = self.servers.list.iter().find(|s| s.address == last).map_or(last.clone(), |s| s.name.clone());
                (name, self.state_line(&last), Do::Join(last))
            }
            (None, None) => return,
        };
        let area = [width - 72.0 - 320.0, height - 40.0 - 84.0, 320.0, 92.0];
        let [x, y, ..] = area;
        let over = self.hit(ui, area, what);
        ui.block(area, if over { RAISED } else { PANEL });
        ui.outline(area, if over { ICE } else { STRONG_LINE });
        ui.label(SMALL, &format!("Play again as {}", settings.player), [x + 20.0, y + 22.0], 0.0, MUTED);
        let shown = ui.fitted((Face::Strong, 18.0), &name, 250.0);
        ui.label((Face::Strong, 18.0), &shown, [x + 20.0, y + 46.0], 0.0, TEXT);
        let state = ui.fitted(SMALL, &state, 250.0);
        ui.label(SMALL, &state, [x + 20.0, y + 70.0], 0.0, tone);
        let (tip, middle) = (x + 296.0, y + 46.0);
        let tone = if over { BRIGHT_ICE } else { ICE };
        ui.shape([[tip - 14.0, middle - 9.0], [tip - 14.0, middle + 9.0], [tip, middle], [tip, middle]], [tone; 4]);
    }

    fn state_line(&self, address: &str) -> (String, [u8; 4]) {
        match self.asker.states.get(address) {
            None => (String::new(), MUTED),
            Some(State::Asking) => ("Asking...".into(), FAINT),
            Some(State::Away(reason)) => (reason.clone(), WARNING),
            Some(State::Here(a)) => {
                let players = a.players.map_or(String::new(), |[now, most]| format!("{now} of {most} players, "));
                (format!("{players}{} ms", a.ping), MUTED)
            }
        }
    }

    fn draw_pause(&mut self, ui: &mut Ui, own: bool) {
        let [width, height] = ui.size;
        if ui.minecraft {
            let u = ui.pixel() / ui.scale;
            ui.block([0.0, 0.0, width, height], color(BACKGROUND, 215));
            ui.label(TITLE, &ui.words.say("menu.game"), [width / 2.0, 44.0 * u], 0.5, WHITE);
            let say = |key: &str| ui.words.say(key);
            let back = [(say("menu.returnToGame"), Do::Back)];
            let middle = [(say("menu.options"), Do::Settings), (say("gui.stats"), Do::Statistics)];
            let discover = [("Discover".to_owned(), Do::Shop(Ask::Open(Goods::Mod)))];
            let extra = [(self.extra.clone(), Do::Dialog)];
            let leave = [(say(if own { "menu.returnToMenu" } else { "menu.disconnect" }), Do::Leave)];
            let rows: [&[_]; 5] = [&back, &middle, &discover, &extra, &leave];
            let rows: Vec<_> = rows.into_iter().filter(|r| !r[0].0.is_empty()).collect();
            return self.column(ui, height / 4.0 + 8.0 * u, &rows);
        }
        let (dark, clear) = (color(BACKGROUND, 240), color(BACKGROUND, 110));
        ui.shape([[0.0, 0.0], [0.0, height], [width, height], [width, 0.0]], [dark, dark, clear, clear]);
        logo(ui, [72.0, 72.0], 44.0);
        let extra = self.extra.clone();
        let entries = [
            ("Back to the game", Do::Back),
            ("Discover", Do::Shop(Ask::Open(Goods::Mod))),
            ("Modules", Do::Modules),
            ("Settings", Do::Settings),
            ("Statistics", Do::Statistics),
            (&extra, Do::Dialog),
            (if own { "Save and leave" } else { "Leave the server" }, Do::Leave),
        ];
        let entries: Vec<_> = entries.into_iter().filter(|e| !e.0.is_empty()).collect();
        self.entries(ui, 72.0, (height * 0.42).max(200.0), &entries);
    }

    /// Title, way back and the dark sheet of a page. Gives the left edge and the width for its content.
    fn sheet(&mut self, ui: &mut Ui, title: &str, playing: bool) -> [f32; 2] {
        self.shade(ui, playing);
        let width = (ui.size[0] - 128.0).min(1040.0);
        let left = ((ui.size[0] - width) / 2.0).floor();
        let over = self.hit(ui, [left - 8.0, 34.0, 40.0, 40.0], Do::Back);
        let tone = if over { BRIGHT_ICE } else { MUTED };
        // An arrow of two slanted pieces.
        let (x, y) = (left + 2.0, 54.0);
        ui.shape([[x, y], [x + 4.0, y], [x + 14.0, y - 10.0], [x + 10.0, y - 10.0]], [tone; 4]);
        ui.shape([[x, y], [x + 10.0, y + 10.0], [x + 14.0, y + 10.0], [x + 4.0, y]], [tone; 4]);
        ui.label(TITLE, title, [left + 34.0, 54.0], 0.0, TEXT);
        ui.block([left, 88.0, width, 1.0], LINE);
        [left, width]
    }

    /// Which rows are to be seen between `top` and `bottom`, and where.
    fn visible(&mut self, ui: &mut Ui, heights: &[f32], [x, top, bottom]: [f32; 3]) -> Vec<(usize, f32)> {
        // Not farther than until the last row is at the bottom.
        let mut room = bottom - top;
        let fitting = heights
            .iter()
            .rev()
            .take_while(|h| {
                room -= **h;
                room >= 0.0
            })
            .count();
        self.scroll = self.scroll.min(heights.len() - fitting);
        let mut y = top;
        let mut out = Vec::new();
        for (i, height) in heights.iter().enumerate().skip(self.scroll) {
            if y + height > bottom {
                break;
            }
            out.push((i, y));
            y += height;
        }
        self.more = self.scroll + out.len() < heights.len();
        if out.len() < heights.len() {
            let part = |rows: usize| (bottom - top) * rows as f32 / heights.len() as f32;
            ui.block([x, top, 3.0, bottom - top], RAISED);
            ui.block([x, top + part(self.scroll), 3.0, part(out.len())], STRONG_LINE);
        }
        out
    }

    fn draw_worlds(&mut self, ui: &mut Ui, playing: bool) {
        let [left, width] = self.sheet(ui, "Worlds", playing);
        self.button(ui, [left + width - 124.0, 36.0, 124.0, 36.0], "New world", Do::NewWorld, true);
        self.button(ui, [left + width - 260.0, 36.0, 124.0, 36.0], "Java mods", Do::JavaMods, false);
        self.button(ui, [left + width - 412.0, 36.0, 140.0, 36.0], "From Minecraft", Do::Saves, false);
        if self.worlds.is_empty() {
            ui.label(NORMAL, "No worlds yet. Make one and it is saved on this computer.", [left, 128.0], 0.0, MUTED);
            return;
        }
        let worlds = std::mem::take(&mut self.worlds);
        let bottom = ui.size[1] - 32.0;
        for (i, y) in self.visible(ui, &vec![76.0; worlds.len()], [left + width + 12.0, 100.0, bottom]) {
            let world = &worlds[i];
            let area = [left, y, width, 68.0];
            let over = self.hit(ui, area, Do::Play(i));
            let inside = over || ui.is_over(area);
            ui.block(area, if inside { RAISED } else { PANEL });
            if over {
                ui.block([left, y, 3.0, 68.0], ICE);
            }
            let name = ui.fitted((Face::Strong, 17.0), &world.name, 460.0);
            ui.label((Face::Strong, 17.0), &name, [left + 20.0, y + 22.0], 0.0, TEXT);
            ui.label(SMALL, &world.about(), [left + 20.0, y + 46.0], 0.0, MUTED);
            let right = left + width - 16.0;
            if inside {
                let text = if self.removing_world == Some(i) { "Sure?" } else { "Remove" };
                self.button(ui, [right - 80.0, y + 18.0, 80.0, 32.0], text, Do::RemoveWorld(i), false);
                self.button(ui, [right - 168.0, y + 18.0, 80.0, 32.0], "Change", Do::ChangeWorld(i), false);
                self.button(ui, [right - 248.0, y + 18.0, 72.0, 32.0], "Play", Do::Play(i), true);
            } else {
                ui.label(SMALL, &worlds::ago(world.played), [right, y + 22.0], 1.0, MUTED);
                let other = world.version != version().name;
                ui.label(SMALL, &world.version, [right, y + 46.0], 1.0, if other { WARNING } else { FAINT });
            }
        }
        self.worlds = worlds;
    }

    fn draw_saves(&mut self, ui: &mut Ui, playing: bool) {
        let [left, width] = self.sheet(ui, "Worlds of Minecraft", playing);
        let text = if self.saves.is_empty() {
            "Minecraft has no worlds on this computer."
        } else {
            "Frost plays a copy. The world in Minecraft stays as it is, and what you do in one is not in the other."
        };
        ui.label(SMALL, text, [left, 108.0], 0.0, MUTED);
        let saves = std::mem::take(&mut self.saves);
        let bottom = ui.size[1] - 32.0;
        for (i, y) in self.visible(ui, &vec![76.0; saves.len()], [left + width + 12.0, 130.0, bottom]) {
            let world = &saves[i].1;
            ui.block([left, y, width, 68.0], PANEL);
            let name = ui.fitted((Face::Strong, 17.0), &world.name, 460.0);
            ui.label((Face::Strong, 17.0), &name, [left + 20.0, y + 22.0], 0.0, TEXT);
            let about = format!("{}, {}, {}", world.about(), world.version, worlds::ago(world.played));
            ui.label(SMALL, &about, [left + 20.0, y + 46.0], 0.0, MUTED);
            let right = left + width - 16.0;
            match &self.copying {
                Some((at, copying)) if *at == i => {
                    let text = format!("Copying, {}%", copying.percent());
                    ui.label(NORMAL, &text, [right - 92.0, y + 34.0], 1.0, ICE);
                    self.button(ui, [right - 80.0, y + 18.0, 80.0, 32.0], "Cancel", Do::StopCopying, false);
                }
                _ if world.is_too_new() => {
                    ui.label(SMALL, "Made with a later version of Minecraft", [right, y + 34.0], 1.0, WARNING);
                }
                Some(_) => {}
                None => {
                    self.button(ui, [right - 80.0, y + 18.0, 80.0, 32.0], "Copy", Do::CopyWorld(i), true);
                }
            }
        }
        self.saves = saves;
    }

    fn draw_counts(&mut self, ui: &mut Ui, playing: bool) {
        let [left, width] = self.sheet(ui, "Statistics", playing);
        for (i, name) in crate::statistics::GROUPS.into_iter().enumerate() {
            let x = left + width - 112.0 * (3 - i) as f32 + 8.0;
            self.button(ui, [x, 36.0, 104.0, 36.0], name, Do::Counts(i), self.counts_of == i);
        }
        let counts = std::mem::take(&mut self.counts);
        let rows = &counts[self.counts_of];
        if rows.is_empty() {
            ui.label(NORMAL, "Nothing has been counted yet.", [left, 128.0], 0.0, MUTED);
        }
        let bottom = ui.size[1] - 32.0;
        for (i, y) in self.visible(ui, &vec![33.0; rows.len()], [left + width + 12.0, 100.0, bottom]) {
            let (name, value) = &rows[i];
            ui.label(NORMAL, &ui.fitted(NORMAL, name, width * 0.45), [left, y + 16.0], 0.0, TEXT);
            ui.label(NORMAL, &ui.fitted(NORMAL, value, width * 0.5), [left + width, y + 16.0], 1.0, MUTED);
            ui.block([left, y + 32.0, width, 1.0], RAISED);
        }
        self.counts = counts;
    }

    /// What can be done with all mods or packs that are installed.
    fn goods_buttons(&mut self, ui: &mut Ui, right: f32, goods: Goods, find: &str, folder: Do) {
        self.button(ui, [right - 116.0, 36.0, 116.0, 36.0], find, Do::Shop(Ask::Open(goods)), true);
        self.button(ui, [right - 240.0, 36.0, 116.0, 36.0], "Update all", Do::Shop(Ask::Change(goods, Change::Update)), false);
        self.button(ui, [right - 388.0, 36.0, 140.0, 36.0], "Open the folder", folder, false);
        if self.shop.can_undo {
            let undo = Do::Shop(Ask::Change(goods, Change::Undo));
            self.button(ui, [right - 544.0, 36.0, 148.0, 36.0], "Undo last change", undo, false);
        }
    }

    fn remove_button(&mut self, ui: &mut Ui, goods: Goods, at: usize, [right, middle]: [f32; 2]) {
        let text = if self.removing == Some(at) { "Sure?" } else { "Remove" };
        self.button(ui, [right - 72.0, middle - 16.0, 72.0, 32.0], text, Do::Shop(Ask::Remove(goods, at)), false);
    }

    /// The loaders that there are now, and why one of them is not.
    pub fn got_loader(&mut self, loaders: Vec<Loader>, problem: Option<String>) {
        (self.loaders, self.getting) = (loaders, None);
        self.java_mods = java_mods::list(&self.folder, &self.loaders);
        self.error = problem;
    }

    fn draw_java_mods(&mut self, ui: &mut Ui, playing: bool) {
        let [left, width] = self.sheet(ui, "Java mods", playing);
        self.goods_buttons(ui, left + width, Goods::Mod, "Find mods", Do::ModFolder);
        let lines = if !self.loaders.is_empty() {
            [
                "Your own worlds run Fabric mods. What you see on every server can come from mods of every loader.",
                "Each loader with something to show needs a Minecraft client next to Frost, and about a gigabyte of memory.",
            ]
        } else {
            [
                "Java mods need Fabric. Install it for this version of Minecraft and start Frost again.",
                "Without it, worlds open without mods.",
            ]
        };
        for (i, line) in lines.iter().enumerate() {
            ui.label(SMALL, line, [left, 114.0 + 20.0 * i as f32], 0.0, if self.loaders.is_empty() { WARNING } else { MUTED });
        }
        self.mod_rows(ui, [left, width], 156.0);
    }

    fn mod_rows(&mut self, ui: &mut Ui, [left, width]: [f32; 2], top: f32) {
        if self.java_mods.is_empty() {
            let text = "No mods yet. Find some, or put their files into the folder.";
            ui.label(NORMAL, text, [left, top + 22.0], 0.0, MUTED);
            return;
        }
        let mods = std::mem::take(&mut self.java_mods);
        let bottom = ui.size[1] - 44.0;
        for (i, y) in self.visible(ui, &vec![76.0; mods.len()], [left + width + 12.0, top, bottom]) {
            let java_mod = &mods[i];
            ui.block([left, y, width, 68.0], PANEL);
            let name = ui.fitted((Face::Strong, 17.0), &java_mod.name, 420.0);
            ui.label((Face::Strong, 17.0), &name, [left + 20.0, y + 22.0], 0.0, TEXT);
            let beside = left + 32.0 + ui.text_width((Face::Strong, 17.0), &name);
            let made_for = java_mod.loader.map_or("", Loader::label);
            ui.label(SMALL, format!("{}  {made_for}", java_mod.version).trim(), [beside, y + 23.0], 0.0, FAINT);
            let (right, middle) = (left + width - 16.0, y + 34.0);
            let (line, color) = match &java_mod.problem {
                Some(problem) => (format!("{} {}", problem.what, problem.help), WARNING),
                None if java_mod.about.is_empty() || java_mod.runs == Runs::Unknown => (java_mod.note.clone(), MUTED),
                None => (java_mod.about.clone(), MUTED),
            };
            let line = ui.fitted(SMALL, &line, width - 330.0);
            ui.label(SMALL, &line, [left + 20.0, y + 46.0], 0.0, color);
            self.remove_button(ui, Goods::Mod, i, [right, middle]);
            let right = right - 88.0;
            if java_mod.status != Status::Incompatible && java_mod.runs != Runs::Unknown {
                let (state, color) = state_word(java_mod.status);
                ui.label(SMALL, state, [right - 88.0, middle], 1.0, color);
            }
            let wanted = java_mod.loader.filter(|l| java_mod.runs == Runs::Unknown && loaders::can_install(*l));
            match java_mod.runs {
                Runs::Unknown if wanted.is_some() && wanted == self.getting => {
                    ui.label(SMALL, "Installing, a minute or two", [right, middle], 1.0, ICE)
                }
                Runs::Unknown if let Some(loader) = wanted => {
                    let area = [right - 136.0, middle - 16.0, 136.0, 32.0];
                    self.button(ui, area, &format!("Get {}", loader.label()), Do::GetLoader(loader), true);
                }
                Runs::InWorlds | Runs::InClient | Runs::Everywhere => {
                    let name = java_mod.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let what = Do::Shop(Ask::Change(Goods::Mod, Change::Switch(name, !java_mod.on)));
                    self.switch(ui, java_mod.on, what, [right, middle])
                }
                Runs::Nowhere => ui.label(SMALL, "Only for Minecraft's own drawing", [right, middle], 1.0, FAINT),
                Runs::Unknown => ui.label(SMALL, "Does not run here", [right, middle], 1.0, WARNING),
            };
        }
        self.java_mods = mods;
    }

    fn draw_packs(&mut self, ui: &mut Ui, playing: bool) {
        let [left, width] = self.sheet(ui, "Resource packs", playing);
        self.goods_buttons(ui, left + width, Goods::ResourcePack, "Find packs", Do::PackFolder);
        let line =
            "Other pictures, models, letters and sounds. The upper one counts where two change the same. Go back to see them.";
        ui.label(SMALL, line, [left, 114.0], 0.0, MUTED);
        self.pack_rows(ui, [left, width], 136.0);
    }

    fn pack_rows(&mut self, ui: &mut Ui, [left, width]: [f32; 2], top: f32) {
        if self.packs.is_empty() {
            let text = "No resource packs yet. Find some, or put their files into the folder.";
            ui.label(NORMAL, text, [left, top + 22.0], 0.0, MUTED);
            return;
        }
        let packs = std::mem::take(&mut self.packs);
        let bottom = ui.size[1] - 44.0;
        for (i, y) in self.visible(ui, &vec![76.0; packs.len()], [left + width + 12.0, top, bottom]) {
            let pack = &packs[i];
            ui.block([left, y, width, 68.0], PANEL);
            let name = ui.fitted((Face::Strong, 17.0), &pack.name, width - 330.0);
            ui.label((Face::Strong, 17.0), &name, [left + 20.0, y + 22.0], 0.0, TEXT);
            let (right, middle) = (left + width - 16.0, y + 34.0);
            let (text, color) = match &pack.about {
                Ok(about) => {
                    let text = joined(&ui.words.spans(&crate::servers::nbt(&about.description))).replace('\n', " ");
                    (if about.fits { text } else { format!("Made for another version. {text}") }, MUTED)
                }
                Err(reason) => (reason.clone(), WARNING),
            };
            let text = ui.fitted(SMALL, &text, width - 330.0);
            ui.label(SMALL, &text, [left + 20.0, y + 46.0], 0.0, color);
            if !pack.file.is_dir() {
                self.remove_button(ui, Goods::ResourcePack, i, [right, middle]);
            }
            let right = right - 88.0;
            if pack.about.is_ok() || pack.on {
                self.switch(ui, pack.on, Do::SwitchPack(i), [right, middle]);
            }
            if pack.on && i > 0 {
                self.button(ui, [right - 130.0, y + 18.0, 60.0, 32.0], "Up", Do::RaisePack(i), false);
            }
        }
        self.packs = packs;
    }

    fn draw_languages(&mut self, ui: &mut Ui, settings: &Settings, playing: bool) {
        let [left, width] = self.sheet(ui, "Language", playing);
        let line = "For everything that is Minecraft's: items, chat, advancements. Frost's own pages are in English.";
        ui.label(SMALL, line, [left, 114.0], 0.0, MUTED);
        if self.languages.is_empty() {
            let line = "Minecraft's downloaded files are not here. Start Minecraft once with its launcher.";
            ui.label(NORMAL, line, [left, 158.0], 0.0, WARNING);
            return;
        }
        let languages = std::mem::take(&mut self.languages);
        let bottom = ui.size[1] - 32.0;
        let wide = (width - 8.0) / 2.0;
        let rows = vec![44.0; languages.len().div_ceil(2)];
        for (row, y) in self.visible(ui, &rows, [left + width + 12.0, 136.0, bottom]) {
            for (i, (code, name)) in languages.iter().enumerate().skip(row * 2).take(2) {
                let area = [left + (i % 2) as f32 * (wide + 8.0), y, wide, 36.0];
                let over = self.hit(ui, area, Do::Speak(i));
                ui.block(area, if over { RAISED } else { PANEL });
                let chosen = *code == settings.language;
                if chosen {
                    ui.block([area[0], y, 3.0, 36.0], ICE);
                }
                let name = ui.fitted(NORMAL, name, wide - 40.0);
                ui.label(NORMAL, &name, [area[0] + 20.0, y + 18.0], 0.0, if chosen { ICE } else { TEXT });
            }
        }
        self.languages = languages;
    }

    /// `change` is a world that is there already.
    fn draw_new_world(&mut self, ui: &mut Ui, settings: &Settings, playing: bool, change: Option<&World>) {
        let [left, width] = self.sheet(ui, if change.is_some() { "Change world" } else { "New world" }, playing);
        let advanced = settings.advanced && change.is_none();
        let ours = change.map_or(self.answers[OURS] > 0.5, |w| w.ours);
        let hardcore = change.map_or(self.answers[0] == 3.0, |w| w.hardcore);
        if change.is_none() {
            self.modes(ui, settings, left + width);
        }
        let wide = width.min(640.0);
        ui.label(SMALL, "Name", [left, 114.0], 0.0, MUTED);
        self.field(ui, Field::WorldName, [left, 128.0, wide, 38.0], "New world");
        let mut y = 178.0;
        if advanced {
            ui.label(SMALL, "Seed", [left, y + 8.0], 0.0, MUTED);
            self.field(ui, Field::Seed, [left, y + 22.0, wide, 38.0], "Empty for a random world");
            y += 72.0;
        }
        for (i, (name, about, ..)) in QUESTIONS.iter().enumerate() {
            // The simple mode asks for the mode, the difficulty and commands. Only these can be changed later.
            if !advanced && !matches!(i, 0 | 1 | 5) && !(ours && i == OURS) {
                continue;
            }
            // Frost's own server knows only one kind of world. Who runs a world stays as it is.
            if (ours && matches!(i, 2..=4)) || (i == OURS && (change.is_some() || before(V26_4_1))) {
                continue;
            }
            // Hardcore decides these.
            if hardcore && (change.is_some() || matches!(i, 1 | 5)) {
                continue;
            }
            let middle = y + 24.0;
            ui.label(NORMAL, name, [left, if about.is_empty() { middle } else { middle - 9.0 }], 0.0, TEXT);
            ui.label(SMALL, about, [left, middle + 10.0], 0.0, FAINT);
            if change.is_some() && i == 0 && self.answers[0] == 3.0 {
                // Its place among the questions is that of hardcore.
                let area = [left + wide - 160.0, middle - 15.0, 160.0, 30.0];
                self.button(ui, area, "Spectator", Do::Next(Target::Question(0)), false);
            } else {
                self.control(ui, Target::Question(i), settings, [left + wide, middle]);
            }
            ui.block([left, y + 48.0, wide, 1.0], RAISED);
            y += 49.0;
        }
        self.button(ui, [left, y + 16.0, 140.0, 38.0], if change.is_some() { "Save" } else { "Create" }, Do::CreateWorld, true);
        self.button(ui, [left + 152.0, y + 16.0, 120.0, 38.0], "Cancel", Do::Back, false);
    }

    fn draw_servers(&mut self, ui: &mut Ui, playing: bool) {
        let [left, width] = self.sheet(ui, "Servers", playing);
        self.button(ui, [left + width - 124.0, 36.0, 124.0, 36.0], "Add server", Do::Edit(None), true);
        self.button(ui, [left + width - 232.0, 36.0, 96.0, 36.0], "Refresh", Do::Refresh, false);
        if self.servers.list.is_empty() {
            ui.label(NORMAL, "No servers yet. Add one with its address.", [left, 128.0], 0.0, MUTED);
            return;
        }
        let list = std::mem::take(&mut self.servers.list);
        let bottom = ui.size[1] - 32.0;
        for (i, y) in self.visible(ui, &vec![76.0; list.len()], [left + width + 12.0, 100.0, bottom]) {
            let server = &list[i];
            let area = [left, y, width, 68.0];
            let over = self.hit(ui, area, Do::Join(server.address.clone()));
            let inside = over || ui.is_over(area);
            ui.block(area, if inside { RAISED } else { PANEL });
            if over {
                ui.block([left, y, 3.0, 68.0], ICE);
            }
            let state = self.asker.states.get(&server.address);
            let known = match state {
                Some(State::Here(answer)) => Some(answer),
                _ => None,
            };
            let icon = [left + 14.0, y + 10.0, 48.0, 48.0];
            let picture = known.and_then(|a| a.picture.as_ref());
            // The name changes with the picture.
            let sum = picture.map(|p| p.rgba.iter().flatten().fold(0_u32, |sum, v| sum.wrapping_mul(31) + u32::from(*v)));
            match picture.zip(sum).and_then(|(p, sum)| ui.atlas.get(&format!("server/{sum}"), || Some(p.clone()))) {
                Some(place) => ui.picture(icon, place, WHITE),
                None => {
                    ui.block(icon, DEEP_ICE);
                    let first = server.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                    ui.label((Face::Display, 24.0), &first, [left + 38.0, y + 34.0], 0.5, ICE);
                }
            }
            let name = ui.fitted((Face::Strong, 17.0), &server.name, 300.0);
            ui.label((Face::Strong, 17.0), &name, [left + 78.0, y + 18.0], 0.0, TEXT);
            let after = left + 90.0 + ui.text_width((Face::Strong, 17.0), &name);
            if server.name != server.address {
                let address = ui.fitted(SMALL, &server.address, 220.0);
                ui.label(SMALL, &address, [after, y + 19.0], 0.0, FAINT);
            }
            let right = left + width - 16.0;
            if let Some(answer) = known {
                let zoom = (ui.scale * 1.6).round().max(1.0) / ui.scale;
                for (n, line) in ui.words.wrap(&answer.text, 560.0 / zoom).iter().take(2).enumerate() {
                    ui.server_text(line, [left + 78.0, y + 32.0 + 10.0 * zoom * n as f32]);
                }
                if answer.protocol != i64::from(version().protocol) && !inside {
                    let version = ui.fitted(SMALL, &answer.version, 200.0);
                    ui.label(SMALL, &version, [right, y + 46.0], 1.0, WARNING);
                }
            }
            if inside {
                let sure = self.removing == Some(i);
                self.button(
                    ui,
                    [right - 80.0, y + 18.0, 80.0, 32.0],
                    if sure { "Sure?" } else { "Remove" },
                    Do::Remove(i),
                    false,
                );
                self.button(ui, [right - 148.0, y + 18.0, 60.0, 32.0], "Edit", Do::Edit(Some(i)), false);
                self.button(ui, [right - 228.0, y + 18.0, 72.0, 32.0], "Join", Do::Join(server.address.clone()), true);
            } else {
                let (state, tone) = self.state_line(&server.address);
                let state = ui.fitted(SMALL, &state, 260.0);
                ui.label(SMALL, &state, [right, y + 19.0], 1.0, tone);
            }
        }
        self.servers.list = list;
    }

    fn field(&mut self, ui: &mut Ui, field: Field, area @ [x, y, _, height]: [f32; 4], hint: &str) {
        let over = self.hit(ui, area, Do::Focus(field));
        let focused = self.focus == Some(field);
        if ui.minecraft {
            ui.widget(if focused { "text_field_highlighted" } else { "text_field" }, area);
        } else {
            ui.block(area, PANEL);
            ui.outline(
                area,
                if focused {
                    ICE
                } else if over {
                    FAINT
                } else {
                    STRONG_LINE
                },
            );
        }
        let line = &self.fields[field as usize];
        let middle = y + height / 2.0;
        if line.text.is_empty() {
            ui.label(NORMAL, hint, [x + 12.0, middle], 0.0, FAINT);
        }
        // The end of a long text is what matters while writing.
        let mut start = 0;
        while ui.text_width(NORMAL, &line.text[start..]) > area[2] - 26.0 {
            start += line.text[start..].chars().next().map_or(1, char::len_utf8);
        }
        ui.label(NORMAL, &line.text[start..], [x + 12.0, middle], 0.0, TEXT);
        if focused && (ui.tick / 10).is_multiple_of(2) {
            let at = ui.text_width(NORMAL, line.text.get(start..line.cursor).unwrap_or_default());
            ui.block([x + 12.0 + at, middle - 9.0, 1.0, 18.0], BRIGHT_ICE);
        }
    }

    fn draw_edit(&mut self, ui: &mut Ui, old: bool, playing: bool) {
        let [left, _] = self.sheet(ui, if old { "Edit server" } else { "Add server" }, playing);
        ui.label(SMALL, "Name", [left, 122.0], 0.0, MUTED);
        self.field(ui, Field::ServerName, [left, 138.0, 440.0, 40.0], "How you want to call it");
        ui.label(SMALL, "Address", [left, 204.0], 0.0, MUTED);
        self.field(ui, Field::Address, [left, 220.0, 440.0, 40.0], "play.example.org");
        ui.label(SMALL, "Its resource packs", [left, 286.0], 0.0, MUTED);
        let packs = self.edited_packs.map_or("Ask me", |yes| if yes { "Use them" } else { "Do not use them" });
        self.button(ui, [left, 302.0, 160.0, 36.0], packs, Do::NextPacks, false);
        self.button(ui, [left, 366.0, 120.0, 38.0], "Save", Do::SaveServer, true);
        self.button(ui, [left + 132.0, 366.0, 120.0, 38.0], "Cancel", Do::Back, false);
    }

    fn rows(&self, settings: &Settings) -> Vec<Row> {
        let choices = CHOICES.iter().enumerate();
        let choices = choices.filter(|(_, c)| c.group == self.group && (settings.advanced || !c.advanced));
        let mut rows: Vec<Row> = choices.map(|(i, _)| Row::Choice(i)).collect();
        match self.group {
            Group::General => rows.push(Row::Player),
            Group::Controls => {
                rows.push(Row::Heading("Keys"));
                rows.extend(ACTS.iter().filter(|a| settings.advanced || !matches!(a.0, Act::Slot(_))).map(|a| Row::Key(a.0)));
                rows.push(Row::ResetKeys);
            }
            _ => {}
        }
        rows
    }

    /// Simple or advanced, at the upper right corner of a page.
    fn modes(&mut self, ui: &mut Ui, settings: &Settings, right: f32) {
        let half = 92.0;
        for (i, (name, on)) in [("Simple", false), ("Advanced", true)].into_iter().enumerate() {
            let area = [right - half * (2 - i) as f32, 38.0, half, 32.0];
            let over = self.hit(ui, area, Do::Advanced(on));
            let active = settings.advanced == on;
            ui.block(
                area,
                if active {
                    DEEP_ICE
                } else if over {
                    HOVER
                } else {
                    PANEL
                },
            );
            ui.label(STRONG, name, [area[0] + half / 2.0, 54.0], 0.5, if active { BRIGHT_ICE } else { MUTED });
        }
    }

    /// The parts of a page at its left, with what is shown now marked.
    fn side(&mut self, ui: &mut Ui, left: f32, parts: &[(&str, Do, bool)]) {
        for (i, (name, what, active)) in parts.iter().enumerate() {
            let y = 112.0 + 40.0 * i as f32;
            let over = self.hit(ui, [left, y, 176.0, 36.0], what.clone());
            if *active {
                ui.shard([left + 2.0, y + 18.0], 18.0, ICE);
            }
            let tone = if *active {
                TEXT
            } else if over {
                BRIGHT_ICE
            } else {
                MUTED
            };
            ui.label((Face::Strong, 16.0), name, [left + 18.0, y + 18.0], 0.0, tone);
        }
    }

    fn draw_modules(&mut self, ui: &mut Ui, settings: &Settings, playing: bool) {
        let [left, width] = self.sheet(ui, "Modules", playing);
        self.modes(ui, settings, left + width);
        if playing {
            self.button(ui, [left + width - 336.0, 36.0, 136.0, 36.0], "Arrange HUD", Do::Arrange, true);
        } else {
            ui.label(SMALL, "Join a server to arrange the HUD", [left + width - 208.0, 54.0], 1.0, FAINT);
        }
        let sections = [Section::Hud, Section::View, Section::Play];
        let names = ["HUD", "View", "Controls"];
        self.side(
            ui,
            left,
            &std::array::from_fn::<_, 3, _>(|i| (names[i], Do::Section(sections[i]), self.section == sections[i])),
        );
        let over = self.hit(ui, [left, 248.0, 176.0, 36.0], Do::Profiles);
        ui.block([left + 18.0, 240.0, 140.0, 1.0], LINE);
        ui.label((Face::Strong, 16.0), "Profiles", [left + 18.0, 266.0], 0.0, if over { BRIGHT_ICE } else { MUTED });
        let shown = MODULES.iter().enumerate();
        // One that is on can be found to switch it off, also in the simple mode.
        let shown = shown.filter(|(_, m)| {
            m.section == self.section && (settings.advanced || !m.advanced || m.on != settings.modules.on(m.id))
        });
        let shown: Vec<usize> = shown.map(|(i, _)| i).collect();
        let (x, wide) = (left + 208.0, width - 208.0);
        let bottom = ui.size[1] - 32.0;
        for (row, y) in self.visible(ui, &vec![64.0; shown.len()], [left + width + 12.0, 104.0, bottom]) {
            let module = &MODULES[shown[row]];
            let on = settings.modules.on(module.id);
            ui.block([x, y, wide, 58.0], if on { RAISED } else { PANEL });
            if on {
                ui.block([x, y, 3.0, 58.0], ICE);
            }
            ui.label((Face::Strong, 16.0), module.name, [x + 18.0, y + 20.0], 0.0, TEXT);
            let about = ui.fitted(SMALL, module.about, wide - 250.0);
            ui.label(SMALL, &about, [x + 18.0, y + 40.0], 0.0, MUTED);
            if module.knobs().next().is_some() {
                self.button(ui, [x + wide - 196.0, y + 13.0, 84.0, 32.0], "Options", Do::Module(shown[row]), false);
            }
            self.control(ui, Target::On(shown[row]), settings, [x + wide - 16.0, y + 29.0]);
        }
    }

    fn draw_profiles(&mut self, ui: &mut Ui, settings: &Settings, playing: bool) {
        let [left, width] = self.sheet(ui, "Profiles", playing);
        ui.label(NORMAL, "Keep all settings, keys and modules under a name, and change between them.", [left, 116.0], 0.0, MUTED);
        self.field(ui, Field::Profile, [left, 138.0, 320.0, 38.0], "Name of a new profile");
        self.button(ui, [left + 332.0, 138.0, 180.0, 38.0], "Keep what is set now", Do::SaveProfile(None), true);
        let names: Vec<String> = self.profiles.keys().cloned().collect();
        let bottom = ui.size[1] - 32.0;
        for (i, y) in self.visible(ui, &vec![56.0; names.len()], [left + width + 12.0, 196.0, bottom]) {
            let name = &names[i];
            let mut then = settings.clone();
            then.take(self.profiles[name].clone());
            let same = then == *settings;
            ui.block([left, y, width, 50.0], if same { RAISED } else { PANEL });
            if same {
                ui.block([left, y, 3.0, 50.0], ICE);
            }
            let shown = ui.fitted((Face::Strong, 16.0), name, width - 380.0);
            ui.label((Face::Strong, 16.0), &shown, [left + 18.0, y + 25.0], 0.0, TEXT);
            let right = left + width - 12.0;
            let sure = self.removing_profile.as_ref() == Some(name);
            let remove = if sure { "Sure?" } else { "Remove" };
            self.button(ui, [right - 80.0, y + 9.0, 80.0, 32.0], remove, Do::RemoveProfile(name.clone()), false);
            if same {
                ui.label(SMALL, "In use", [right - 96.0, y + 25.0], 1.0, ICE);
            } else {
                self.button(ui, [right - 188.0, y + 9.0, 100.0, 32.0], "Overwrite", Do::SaveProfile(Some(name.clone())), false);
                self.button(ui, [right - 268.0, y + 9.0, 72.0, 32.0], "Use", Do::LoadProfile(name.clone()), true);
            }
        }
    }

    fn draw_module(&mut self, ui: &mut Ui, settings: &Settings, number: usize, playing: bool) {
        let module = &MODULES[number];
        let [left, width] = self.sheet(ui, module.name, playing);
        self.button(ui, [left + width - 180.0, 36.0, 180.0, 36.0], "Reset its options", Do::ResetModule(number), false);
        let right = left + width;
        ui.label(NORMAL, module.about, [left, 122.0], 0.0, MUTED);
        self.control(ui, Target::On(number), settings, [right, 122.0]);
        ui.block([left, 147.0, width, 1.0], LINE);
        let bottom = ui.size[1] - 32.0;
        let knobs: Vec<_> = module.knobs().enumerate().filter(|(_, k)| settings.modules.matters(module.id, k.id)).collect();
        let count = knobs.len();
        for (row, y) in self.visible(ui, &vec![46.0; count], [right + 12.0, 150.0, bottom]) {
            let (i, knob) = knobs[row];
            ui.label(NORMAL, knob.name, [left, y + 23.0], 0.0, TEXT);
            self.control(ui, Target::Knob(number, i), settings, [right, y + 23.0]);
            if row + 1 < count {
                ui.block([left, y + 45.0, width, 1.0], RAISED);
            }
        }
    }

    /// Lines around the panels, over the game.
    fn draw_arranging(&mut self, ui: &mut Ui, settings: &Settings) {
        let [width, height] = ui.size;
        if self.preview {
            return;
        }
        ui.block([0.0, 0.0, width, height], color(BACKGROUND, 70));
        let scale = ui.scale;
        if self.grid {
            let line = color(0xe7eef1, 22);
            (1..(width / GRID) as u32).for_each(|i| ui.block([i as f32 * GRID, 0.0, 1.0, height], line));
            (1..(height / GRID) as u32).for_each(|i| ui.block([0.0, i as f32 * GRID, width, 1.0], line));
        }
        let active = self.dragged.map(|d| d.module).or(self.picked);
        for (module, area) in self.panels.clone() {
            let area = area.map(|v| v / scale);
            let over = active == Some(module) || (active.is_none() && ui.is_over(area));
            ui.outline(area, if over { ICE } else { color(0xe7eef1, 110) });
            if over {
                let size = settings.modules.spot(MODULES[module].id).map_or(1.0, |s| s.scale);
                let text = format!("{}  {:.0}%", MODULES[module].name, size * 100.0);
                // Above the panel, or below it at the top of the screen.
                let y = if area[1] > 24.0 { area[1] - 11.0 } else { area[1] + area[3] + 12.0 };
                let half = ui.text_width(SMALL, &text) / 2.0 + 6.0;
                let x = (area[0] + area[2] / 2.0).clamp(half, width - half);
                ui.block([x - half, y - 10.0, half * 2.0, 20.0], DEEP_ICE);
                ui.label(SMALL, &text, [x, y], 0.5, BRIGHT_ICE);
            }
        }
        if let Some(Dragged { guides: [x, y], .. }) = self.dragged {
            if let Some(x) = x {
                ui.block([x / scale, 0.0, 1.0, height], ICE);
            }
            if let Some(y) = y {
                ui.block([0.0, y / scale, width, 1.0], ICE);
            }
        }
        let text = if self.panels.is_empty() {
            "No part of Frost's HUD is on. Escape goes back to the modules."
        } else {
            "Drag to move, wheel to resize, right click for colours and options, Delete to hide. Tab and arrows work as well."
        };
        // Out of the way of what is being moved.
        if self.dragged.is_some() {
            return;
        }
        let half = (ui.text_width(NORMAL, text) / 2.0 + 18.0).max(300.0);
        let y = (height * 0.62).round();
        let area = [width / 2.0 - half, y - 20.0, half * 2.0, 92.0];
        ui.block(area, PANEL);
        ui.outline(area, STRONG_LINE);
        ui.label(NORMAL, text, [width / 2.0, y], 0.5, TEXT);
        let grid = if self.grid { "Grid: on" } else { "Grid: off" };
        let buttons = [
            (grid, Do::Grid),
            ("Preview", Do::Preview),
            (if self.resetting { "Sure?" } else { "Reset places" }, Do::ResetSpots),
            ("Done", Do::Back),
        ];
        for (i, (text, what)) in buttons.into_iter().enumerate() {
            let main = what == Do::Back;
            self.button(ui, [width / 2.0 - 284.0 + 144.0 * i as f32, y + 24.0, 136.0, 34.0], text, what, main);
        }
    }

    fn arrange(&mut self, press: &Press, held: Held, mouse: [f32; 2], settings: &mut Settings) -> Option<Order> {
        let unit = self.unit;
        let mouse = mouse.map(|m| m * unit);
        let screen = self.screen;
        let under = |panels: &[Area]| panels.iter().rev().find(|(_, area)| inside(mouse, *area)).copied();
        if self.preview {
            self.preview = !matches!(press, Press::Key(_) | Press::Down(_));
            return None;
        }
        match press {
            Press::Key(KeyCode::KeyG) => self.grid ^= true,
            Press::Key(KeyCode::KeyP) => self.preview = true,
            Press::Down(1) => {
                let (module, _) = under(&self.panels)?;
                return self.act(Do::Module(module), settings);
            }
            Press::Key(KeyCode::Escape) => {
                self.dragged = None;
                return self.act(Do::Back, settings);
            }
            Press::Down(0) => {
                let at = mouse.map(|m| m / unit);
                if let Some((_, what)) = self.hits.iter().rev().find(|(area, _)| inside(at, *area)).cloned() {
                    return self.act(what, settings);
                }
                let found = under(&self.panels);
                self.picked = found.map(|f| f.0);
                self.dragged =
                    found.map(|(module, [x, y, ..])| Dragged { module, grip: [mouse[0] - x, mouse[1] - y], guides: [None; 2] });
            }
            Press::Moved => {
                let mut dragged = self.dragged?;
                let (_, [_, _, width, height]) = *self.panels.iter().find(|p| p.0 == dragged.module)?;
                let size = [width, height];
                let others: Vec<[f32; 4]> = self.panels.iter().filter(|p| p.0 != dragged.module).map(|p| p.1).collect();
                let mut at = [0.0; 2];
                for i in 0..2 {
                    let wanted = (mouse[i] - dragged.grip[i]).clamp(0.0, (screen[i] - size[i]).max(0.0));
                    // Held control places it freely.
                    (at[i], dragged.guides[i]) = if held.control {
                        (wanted, None)
                    } else if self.grid {
                        (((wanted / unit / GRID).round() * GRID * unit).round().min((screen[i] - size[i]).max(0.0)), None)
                    } else {
                        snapped(wanted, size[i], screen[i], unit, &others, i)
                    };
                }
                self.dragged = Some(dragged);
                let id = MODULES[dragged.module].id;
                let scale = settings.modules.spot(id).map_or(1.0, |s| s.scale);
                settings.modules.set_spot(id, panels::spot(at, size, screen, unit, scale));
                return Some(self.changed(settings, false));
            }
            Press::Up(0) => {
                self.dragged = None;
                self.save_settings(settings);
            }
            Press::Wheel(up) => {
                let module = self.dragged.map(|d| d.module).or(under(&self.panels).map(|f| f.0)).or(self.picked)?;
                return Some(self.resize(module, if *up > 0.0 { 0.1 } else { -0.1 }, settings));
            }
            Press::Key(KeyCode::Tab) if !self.panels.is_empty() => {
                let count = self.panels.len();
                let now = self.panels.iter().position(|p| Some(p.0) == self.picked);
                let next = now.map_or(0, |i| (i + if held.shift { count - 1 } else { 1 }) % count);
                self.picked = Some(self.panels[next].0);
            }
            Press::Key(key) => {
                let module = self.picked?;
                let id = MODULES[module].id;
                let step = if held.shift { 10.0 } else { 1.0 };
                let way = match key {
                    KeyCode::ArrowLeft => [-step, 0.0],
                    KeyCode::ArrowRight => [step, 0.0],
                    KeyCode::ArrowUp => [0.0, -step],
                    KeyCode::ArrowDown => [0.0, step],
                    KeyCode::Equal | KeyCode::NumpadAdd => return Some(self.resize(module, 0.1, settings)),
                    KeyCode::Minus | KeyCode::NumpadSubtract => return Some(self.resize(module, -0.1, settings)),
                    KeyCode::Delete | KeyCode::Backspace => {
                        settings.modules.set_on(id, false);
                        self.picked = None;
                        return Some(self.changed(settings, true));
                    }
                    _ => return None,
                };
                let (_, [x, y, width, height]) = *self.panels.iter().find(|p| p.0 == module)?;
                let size = [width, height];
                let at = [x + way[0] * unit, y + way[1] * unit];
                let at = std::array::from_fn(|i| at[i].clamp(0.0, (screen[i] - size[i]).max(0.0)));
                let scale = settings.modules.spot(id).map_or(1.0, |s| s.scale);
                settings.modules.set_spot(id, panels::spot(at, size, screen, unit, scale));
                return Some(self.changed(settings, true));
            }
            _ => {}
        }
        None
    }

    fn resize(&mut self, module: usize, by: f32, settings: &mut Settings) -> Order {
        let id = MODULES[module].id;
        if let Some(spot) = settings.modules.spot(id) {
            let scale = (((spot.scale + by) * 10.0).round() / 10.0).clamp(0.5, 3.0);
            // One that was not moved yet stands where there was room for it, and stays there.
            let area = self.panels.iter().find(|p| p.0 == module).map(|p| p.1);
            let at = |[x, y, width, height]: [f32; 4]| panels::spot([x, y], [width, height], self.screen, self.unit, scale);
            settings.modules.set_spot(id, area.map_or(Spot { scale, ..spot }, at));
        }
        self.changed(settings, true)
    }

    fn draw_settings(&mut self, ui: &mut Ui, settings: &Settings, playing: bool) {
        let [left, width] = self.sheet(ui, "Settings", playing);
        self.modes(ui, settings, left + width);
        self.button(ui, [left + width - 344.0, 36.0, 144.0, 36.0], "Resource packs", Do::ResourcePacks, false);
        self.button(ui, [left + width - 448.0, 36.0, 96.0, 36.0], "Shaders", Do::Shaders(Wear::List), false);
        self.button(ui, [left + width - 564.0, 36.0, 108.0, 36.0], "Language", Do::Languages, false);
        let groups = [Group::Video, Group::Sound, Group::Controls, Group::General];
        let names = ["Video", "Sound", "Controls", "General"];
        self.side(ui, left, &std::array::from_fn::<_, 4, _>(|i| (names[i], Do::Group(groups[i]), self.group == groups[i])));
        let (x, wide) = (left + 208.0, width - 208.0);
        let rows = self.rows(settings);
        let height = |row: &Row| match row {
            Row::Heading(_) => 44.0,
            Row::Player => 72.0,
            Row::Choice(i) if !CHOICES[*i].about.is_empty() => 60.0,
            Row::Choice(_) => 46.0,
            Row::Key(_) => 42.0,
            Row::ResetKeys => 56.0,
        };
        let heights: Vec<f32> = rows.iter().map(height).collect();
        let bottom = ui.size[1] - 32.0;
        for (i, y) in self.visible(ui, &heights, [left + width + 12.0, 104.0, bottom]) {
            let middle = y + heights[i] / 2.0;
            let right = x + wide;
            match rows[i] {
                Row::Heading(text) => ui.label((Face::Display, 18.0), text, [x, y + 26.0], 0.0, TEXT),
                Row::Player => {
                    ui.label(NORMAL, "Player name", [x, middle - 9.0], 0.0, TEXT);
                    ui.label(
                        SMALL,
                        "For servers that need no account. 3 to 16 letters, digits or _.",
                        [x, middle + 11.0],
                        0.0,
                        FAINT,
                    );
                    self.field(ui, Field::Player, [right - 220.0, middle - 19.0, 220.0, 38.0], "Name");
                }
                Row::Choice(number) => {
                    let choice = &CHOICES[number];
                    let name = if choice.about.is_empty() { middle } else { middle - 9.0 };
                    ui.label(NORMAL, choice.name, [x, name], 0.0, TEXT);
                    if !choice.about.is_empty() {
                        let about = ui.fitted(SMALL, choice.about, wide - 330.0);
                        ui.label(SMALL, &about, [x, middle + 11.0], 0.0, FAINT);
                    }
                    self.control(ui, Target::Choice(number), settings, [right, middle]);
                }
                Row::Key(act) => {
                    let name = ACTS.iter().find(|a| a.0 == act).map_or("", |a| a.2);
                    ui.label(NORMAL, name, [x, middle], 0.0, TEXT);
                    let bind = settings.keys.of(act);
                    let shared = bind.is_some_and(|b| settings.keys.on(b).count() > 1);
                    let area = [right - 160.0, middle - 15.0, 160.0, 30.0];
                    let over = self.hit(ui, area, Do::Rebind(act));
                    let waiting = self.rebinding == Some(act);
                    ui.block(area, if over { HOVER } else { RAISED });
                    ui.outline(
                        area,
                        if waiting {
                            ICE
                        } else if shared {
                            WARNING
                        } else {
                            STRONG_LINE
                        },
                    );
                    let text = if waiting { "Press a key".into() } else { keys::name(bind) };
                    let tone = if waiting {
                        BRIGHT_ICE
                    } else if shared {
                        WARNING
                    } else {
                        TEXT
                    };
                    ui.label(NORMAL, &text, [right - 80.0, middle], 0.5, tone);
                    if waiting {
                        ui.label(SMALL, "Escape keeps the old one, Backspace takes it away", [right - 176.0, middle], 1.0, FAINT);
                    } else if shared {
                        ui.label(SMALL, "Used twice", [right - 176.0, middle], 1.0, WARNING);
                    }
                }
                Row::ResetKeys => {
                    self.button(ui, [x, middle - 18.0, 160.0, 36.0], "Reset all keys", Do::ResetKeys, false);
                }
            }
            if i + 1 < rows.len() && !matches!(rows[i], Row::Heading(_)) {
                ui.block([x, y + heights[i] - 1.0, wide, 1.0], color(0x1c2327, 255));
            }
        }
    }

    /// The part of a setting that is moved, with its right end at `right`.
    fn switch(&mut self, ui: &mut Ui, on: bool, what: Do, [right, middle]: [f32; 2]) {
        let area = [right - 44.0, middle - 11.0, 44.0, 22.0];
        if ui.minecraft {
            let text = ui.words.say(if on { "options.on" } else { "options.off" });
            self.button(ui, area, &text, what, false);
            return;
        }
        let over = self.hit(ui, area, what);
        ui.block(
            area,
            if on {
                ICE
            } else if over {
                HOVER
            } else {
                RAISED
            },
        );
        ui.outline(area, if on { ICE } else { STRONG_LINE });
        let knob = [if on { right - 20.0 } else { right - 42.0 }, middle - 9.0, 18.0, 18.0];
        ui.block(knob, if on { ON_ICE } else { MUTED });
        ui.label(SMALL, if on { "On" } else { "Off" }, [right - 56.0, middle], 1.0, MUTED);
    }

    fn control(&mut self, ui: &mut Ui, target: Target, settings: &Settings, [right, middle]: [f32; 2]) {
        let value = if let Target::Question(i) = target { self.answers[i] } else { target.get(settings) };
        match *target.kind() {
            Kind::Switch => self.switch(ui, value > 0.5, Do::Next(target), [right, middle]),
            Kind::Pick(names) => {
                let area = [right - 160.0, middle - 15.0, 160.0, 30.0];
                self.button(ui, area, names.get(value as usize).unwrap_or(&""), Do::Next(target), false);
                let is_color = matches!(target, Target::Knob(m, i) if MODULES[m].knobs().nth(i).is_some_and(|k| k.id == "color"));
                if let (true, Target::Knob(module, _)) = (is_color, target) {
                    let [r, g, b] = settings.modules.color(MODULES[module].id);
                    ui.block([right - 192.0, middle - 10.0, 20.0, 20.0], [r, g, b, 255]);
                    ui.outline([right - 192.0, middle - 10.0, 20.0, 20.0], STRONG_LINE);
                }
            }
            Kind::Slider { from, to, show, .. } => {
                let track = 200.0;
                let area = [right - track, middle - 14.0, track, 28.0];
                let over = self.hit(ui, area, Do::Slider(target)) || self.sliding.is_some_and(|s| s.0 == target);
                let filled = track * ((value - from) / (to - from)).clamp(0.0, 1.0);
                let at = (right - track + filled - 4.0).clamp(right - track, right - 8.0);
                if ui.minecraft {
                    ui.widget("slider", area);
                    let handle = if over { "slider_handle_highlighted" } else { "slider_handle" };
                    ui.widget(handle, [at, area[1], 8.0, area[3]]);
                } else {
                    ui.block([right - track, middle - 2.0, track, 4.0], STRONG_LINE);
                    ui.block([right - track, middle - 2.0, filled.max(0.5), 4.0], ICE);
                    ui.block([at, middle - 9.0, 8.0, 18.0], if over { WHITE } else { BRIGHT_ICE });
                }
                ui.label(NORMAL, &show(value), [right - track - 16.0, middle], 1.0, TEXT);
            }
        }
    }
}

/// Moves something to a line that is near: the edges and the middle of the screen, and the edges of other panels.
/// Gives where it starts then, and the line.
fn snapped(at: f32, size: f32, screen: f32, unit: f32, others: &[[f32; 4]], axis: usize) -> (f32, Option<f32>) {
    let margin = 12.0 * unit;
    let mut places = vec![(margin, margin), (screen - margin - size, screen - margin), ((screen - size) / 2.0, screen / 2.0)];
    for other in others {
        let (start, end) = (other[axis], other[axis] + other[axis + 2]);
        let gap = 6.0 * unit;
        places.extend([(start, start), (end - size, end), (end + gap, end), (start - gap - size, start)]);
    }
    let near = places.into_iter().map(|(to, line)| ((to - at).abs(), to, line)).filter(|p| p.0 <= 8.0 * unit);
    let near = near.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|p| p.1 >= 0.0 && p.1 + size <= screen);
    near.map_or((at, None), |(_, to, line)| (to, Some(line)))
}

/// Frost's name with its mark, `height` tall.
fn waiting(ui: &mut Ui, time: f32) {
    let [width, height] = ui.size;
    // Three pieces of ice that light up one after another.
    for i in 0..3 {
        let light = ((time * 1.6 - i as f32 * 0.33).rem_euclid(1.0) * 2.0 - 1.0).abs();
        let [r, g, b, _] = ICE;
        let at = [width / 2.0 - 18.0 + 14.0 * i as f32, height / 2.0 + 36.0];
        ui.shard(at, 18.0, [r, g, b, (60.0 + 195.0 * light) as u8]);
    }
}

fn logo(ui: &mut Ui, [x, y]: [f32; 2], height: f32) {
    let scale = ui.scale;
    let mut part = |words: bool, left: f32, top: f32, width: f32| {
        let pixels = (width * scale).round() as usize;
        if let Some(place) = ui.atlas.get(&format!("logo/{words}/{pixels}"), || Some(backdrop::logo(words, pixels))) {
            let area = [(left * scale).round(), (top * scale).round(), place.width, place.height];
            ui.batch.rect(area, ui.depth, place, WHITE);
        }
    };
    let mark = height * 272.5 / 234.0;
    part(false, x, y, mark);
    let words = height * 0.52;
    part(true, x + mark + height * 0.34, y + (height - words) / 2.0, words * 593.0 / 64.0);
}

/// The pictures of a banner's loop, eight in a second for six seconds, as in the launcher.
const FRAMES: usize = 48;

/// The banner behind the main menu. Each picture is painted once and then only shown again.
#[derive(Default)]
struct Scenery {
    /// Banner and size of the pictures.
    of: (String, [i32; 2]),
    frames: BTreeMap<usize, Image>,
    /// The picture that is in the atlas now, and the atlas's generation.
    shown: (usize, u32),
}

/// Minecraft's landscape behind its main menu: a cube seen from inside, that turns slowly.
fn panorama(ui: &mut Ui, time: f32) {
    const PARTS: usize = 16;
    let [width, height] = ui.size.map(|v| v * ui.scale);
    // Half of 85 degrees fits between the middle and the upper edge.
    let zoom = height / 2.0 / 42.5f32.to_radians().tan();
    let turn = Mat4::from_rotation_x(-10f32.to_radians()) * Mat4::from_rotation_y((time * 1.5).to_radians());
    for face in 0..6 {
        let file = format!("textures/gui/title/background/panorama_{face}.png");
        let Ui { art, atlas, words, .. } = ui;
        let picture = atlas.get(&file, || {
            // Minecraft's own is not in its program, which has a single pixel instead.
            let of_packs = art.file(&file).and_then(|f| Image::decode(&f)).filter(|i| i.width > 1);
            let own = || Image::decode(&std::fs::read(words.unifont().files.as_ref()?.path(&file)?).ok()?);
            let mut image = of_packs.or_else(own)?;
            while image.width > 512 {
                image = image.halved();
            }
            Some(image)
        });
        let Some(whole) = picture else { continue };
        // Where a place of the picture is on the screen, unless it is behind the eyes.
        let place = |i: usize, k: usize| {
            let [u, v] = [i, k].map(|n| n as f32 * 2.0 / PARTS as f32 - 1.0);
            let at = match face {
                4 => Vec3::new(u, 1.0, v),
                5 => Vec3::new(u, -1.0, -v),
                side => Mat4::from_rotation_y((side as f32 * 90.0).to_radians()).transform_point3(Vec3::new(u, -v, 1.0)),
            };
            let at = turn.transform_point3(at);
            (at.z > 0.1).then(|| Vec3::new(width / 2.0 + at.x / at.z * zoom, height / 2.0 - at.y / at.z * zoom, ui.depth))
        };
        let part = whole.width / PARTS as f32;
        for (i, k) in (0..PARTS * PARTS).map(|n| (n % PARTS, n / PARTS)) {
            let [Some(a), Some(b), Some(c), Some(d)] = [place(i, k), place(i, k + 1), place(i + 1, k + 1), place(i + 1, k)]
            else {
                continue;
            };
            let uv = whole.part(i as f32 * part, k as f32 * part, part, part).corners();
            let corners = [a, b, c, d];
            ui.batch.quad(std::array::from_fn(|n| Point {
                position: corners[n],
                uv: uv[n],
                color: WHITE,
                flags: BRIGHT | NO_FOG,
                ..Point::default()
            }));
        }
    }
}

impl Scenery {
    fn draw(&mut self, ui: &mut Ui, settings: &Settings, time: f32) {
        if ui.minecraft {
            self.frames.clear();
            return panorama(ui, if settings.moving_banner { time } else { 0.0 });
        }
        let [width, height] = ui.size.map(|v| v * ui.scale);
        let pixel = (height / 150.0).round().max(2.0);
        let size @ [w, h] = [(width / pixel).ceil() as i32, (height / pixel).ceil() as i32];
        if (&self.of.0, self.of.1) != (&settings.banner, size) {
            *self = Self { of: (settings.banner.clone(), size), ..Self::default() };
        }
        let now = if settings.moving_banner { (time * 8.0) as usize % FRAMES } else { 0 };
        let banner = backdrop::parse(&settings.banner).unwrap_or_default();
        let frame = self.frames.entry(now).or_insert_with(|| backdrop::scene(banner, w, h, now as f64 / FRAMES as f64));
        let Some(place) = ui.atlas.get(&format!("banner/{w}x{h}"), || Some(frame.clone())) else { return };
        if self.shown != (now, ui.atlas.generation) {
            ui.atlas.replace(place, frame);
            self.shown = (now, ui.atlas.generation);
        }
        ui.batch.rect([0.0, 0.0, place.width * pixel, place.height * pixel], ui.depth, place, WHITE);
    }
}

/// For a page about something that went wrong.
pub fn message(title: &str, text: impl Into<String>) -> Page {
    Page::Message { title: title.to_owned(), text: plain(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_does_not_lose_things_of_mods_unasked() {
        let folder = std::env::temp_dir().join(format!("frost-lacking-{}", std::process::id()));
        worlds::agree(&folder).unwrap();
        let mut menu = Menu::new(folder.clone(), PathBuf::new());
        let (mut world, _) = World::new(&folder, "a", "", QUESTIONS.map(|q| q.3));
        assert!(matches!(menu.start(world.clone(), None), Order::World(..)));
        world.mods = vec!["Some mod".into()];
        assert!(matches!(menu.start(world.clone(), None), Order::Click));
        assert!(matches!(menu.pages.last(), Some(Page::Lacking(_, mods)) if *mods == world.mods));
        menu.hits = vec![([0.0, 0.0, 9.0, 9.0], Do::OpenAnyway)];
        let order = menu.press(&Press::Down(0), Held::default(), [5.0, 5.0], &mut Settings::default());
        assert!(matches!(order, Some(Order::World(world, None)) if world.mods.is_empty()));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn sliders_keys_and_servers_change_what_is_kept() {
        let folder = std::env::temp_dir().join(format!("frost-menu-{}", std::process::id()));
        let mut settings = Settings::default();
        let mut menu = Menu::new(folder.clone(), PathBuf::new());
        let free = Held::default();
        let distance = CHOICES.iter().position(|c| c.name == "Render distance").unwrap();
        menu.hits =
            vec![([0.0, 0.0, 300.0, 10.0], Do::Slider(Target::Choice(distance))), ([0.0, 20.0, 9.0, 9.0], Do::Rebind(Act::Jump))];
        assert_eq!(menu.press(&Press::Down(0), free, [150.0, 5.0], &mut settings), Some(Order::Changed));
        assert_eq!(settings.view_distance, 17);
        menu.press(&Press::Moved, free, [900.0, 5.0], &mut settings);
        menu.press(&Press::Up(0), free, [900.0, 5.0], &mut settings);
        menu.press(&Press::Moved, free, [0.0, 5.0], &mut settings);
        assert_eq!(settings.view_distance, 32);
        menu.press(&Press::Down(0), free, [5.0, 25.0], &mut settings);
        menu.press(&Press::Key(KeyCode::KeyK), free, [5.0, 25.0], &mut settings);
        assert_eq!(settings.keys.of(Act::Jump), Some(Bind::Key(KeyCode::KeyK)));
        assert_eq!(settings::load::<Settings>(&folder, Settings::FILE), settings);

        menu.open(Page::Edit(None));
        menu.press(&Press::Key(KeyCode::Tab), free, [0.0; 2], &mut settings);
        menu.press(&Press::Text("127.0.0.1:x".into()), free, [0.0; 2], &mut settings);
        menu.press(&Press::Key(KeyCode::Enter), free, [0.0; 2], &mut settings);
        assert!(menu.error.is_some() && menu.servers.list.is_empty());
        menu.focus = Some(Field::Address);
        menu.press(&Press::Key(KeyCode::Backspace), free, [0.0; 2], &mut settings);
        menu.press(&Press::Text("1".into()), free, [0.0; 2], &mut settings);
        menu.press(&Press::Key(KeyCode::Enter), free, [0.0; 2], &mut settings);
        let kept: Servers = settings::load(&folder, servers::FILE);
        assert_eq!(kept.list, [Server { name: "127.0.0.1:1".into(), address: "127.0.0.1:1".into(), ..Server::default() }]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
