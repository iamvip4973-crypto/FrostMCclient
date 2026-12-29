//! What lives longer than one world: the pages of Frost, the settings, the sound, and the way into a server and out.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use frost_assets::ColorMaps;
use frost_discover::Kind;
use frost_net::{Connection, Cookies, Options, Relay};
use frost_render::{Look, Overlay, Renderer, Scene, Sky, View};
use frost_resolver::Loader;
use glam::Mat4;
use winit::keyboard::KeyCode;

use crate::account::Login;
use crate::art::Art;
use crate::audio::{self, Audio, Ears, Noise, Place};
use crate::bodies::Stage;
use crate::contents::{Contents, Set};
use crate::facts::Facts;
use crate::files::{Files, Unifont};
use crate::font::Face;
use crate::game::{Controls, Game};
use crate::guest::{Chosen, Guest};
use crate::hotbars::Hotbars;
use crate::input::Input;
use crate::interact;
use crate::java_mods;
use crate::keys::{Act, Bind};
use crate::lighter::{self, Gauge, Ladder, Rung};
use crate::loaders::{self, Start};
use crate::market::Change;
use crate::menu::{self, Lighter, Menu, Order, Page};
use crate::packs;
use crate::panels::{Area, Meter, Sources};
use crate::screen::{Press, Screen, Wish};
use crate::server_packs::Sent;
use crate::servers;
use crate::settings::Settings;
use crate::shaders::{self, Worn};
use crate::text::Words;
use crate::ui::{self, Ui};
use crate::worlds::{self, Birth, Local, News, Tools, World};

/// A connection that is being made: where to, and what comes of it.
type Joining = (String, Receiver<Result<Connection, String>>);

/// The name of a screenshot, or why there is none.
type Shot = Result<String, String>;

pub struct Shell {
    pub art: Art,
    pub audio: Audio,
    pub settings: Settings,
    pub input: Input,
    pub menu: Menu,
    pub game: Option<Game>,
    pub quit: bool,
    pub login: Option<Login>,
    look: Arc<Look>,
    words: Rc<Words>,
    facts: Rc<Facts>,
    colors: Rc<ColorMaps>,
    /// Minecraft's jar and the facts about it.
    plain: [PathBuf; 2],
    /// Mods whose blocks and items are loaded, and those that the way into the next world needs.
    worn: Option<Set>,
    /// Not even Minecraft's own blocks and items are there yet.
    bare: bool,
    /// The next connection was asked for by the server before, and what that wanted to be kept.
    transferred: bool,
    cookies: Cookies,
    wanted: Option<Set>,
    /// Letters and languages, which stay the same with other contents.
    letters: Rc<Unifont>,
    /// Resource packs that are on now, the lowest first, and those that should be.
    pub packs: Vec<PathBuf>,
    wanted_packs: Vec<PathBuf>,
    chosen_packs: Vec<PathBuf>,
    /// What was asked for when the renderer got its shader pack.
    shaders: Option<Worn>,
    wanted_shaders: Option<Worn>,
    /// Those of the server.
    sent: Sent,
    /// The page of resource packs or of languages is open.
    dressing: bool,
    /// What is chosen now is to be seen at once, also on the pages where it is chosen.
    apply: bool,
    /// Another window slows the frames down, so nothing is measured.
    pub focused: bool,
    /// How fast the shader pack is, after joining and after it was changed. None once that is known.
    gauge: Option<Gauge>,
    tuning: Option<Tuning>,
    /// Light mode looks for its settings in the next world.
    lighten: bool,
    restart: Option<Restart>,
    /// How often the graphics driver gave a shader pack up since Frost started.
    losses: u8,
    /// The facts of `wanted` are being read.
    reading: Option<Receiver<Result<(), String>>>,
    /// Where to go once the right blocks and items are loaded.
    next: Option<String>,
    joining: Option<Joining>,
    folder: PathBuf,
    /// For worlds on this computer.
    pub tools: Tools,
    /// The loaders for mods, kept here while Safe Mode does without them.
    unused: Vec<Start>,
    /// Whether the server was told to get ready since the player looks for a world.
    warmed: bool,
    /// The server of a world on this computer.
    local: Option<Local>,
    /// Minecraft's own client, for mods that show something. One for each loader.
    guests: Vec<Guest>,
    /// A loader is being installed.
    getting: Option<Receiver<Result<(), String>>>,
    /// A screenshot is wanted, and what has become of those before.
    shoot: bool,
    shots: (Sender<Shot>, Receiver<Shot>),
    /// What is said once the world is saved.
    after: Option<Page>,
    /// The world stands still while a page is open.
    frozen: bool,
    /// The settings changed since the last frame.
    changed: bool,
    meter: Meter,
    /// Of the last tick, for the panel that shows them.
    keys: Controls,
    scene: Scene,
    start: Instant,
    ticks: u64,
}

/// Light mode is looking for the best settings.
struct Tuning {
    before: shaders::Light,
    ladder: Ladder,
    gauge: Gauge,
}

/// Mods change while the world is closed, and then it opens again.
struct Restart {
    /// None once it has begun.
    change: Option<(Kind, Change)>,
    /// A world on this computer, or the address of a server.
    to: Result<String, String>,
}

impl Shell {
    pub fn new(contents: Contents, plain: [PathBuf; 2], audio: Audio, settings: Settings, folder: PathBuf) -> Self {
        let Contents { look, art, facts, words, colors } = contents;
        let letters = Rc::clone(words.unifont());
        let mut menu = Menu::new(folder.clone(), plain[0].clone());
        menu.languages = letters.files.as_ref().map(Files::languages).unwrap_or_default();
        Self {
            letters,
            look,
            art,
            audio,
            settings,
            input: Input::default(),
            menu,
            game: None,
            quit: false,
            login: None,
            words: Rc::new(words),
            facts: Rc::new(facts),
            colors: Rc::new(colors),
            bare: !plain[1].exists(),
            transferred: false,
            cookies: Cookies::default(),
            plain,
            worn: None,
            wanted: None,
            wanted_packs: Vec::new(),
            chosen_packs: packs::chosen(&folder),
            shaders: None,
            wanted_shaders: shaders::worn(&folder),
            sent: Sent::default(),
            packs: Vec::new(),
            dressing: false,
            apply: false,
            focused: true,
            gauge: None,
            tuning: None,
            lighten: false,
            restart: None,
            losses: 0,
            reading: None,
            next: None,
            joining: None,
            folder,
            tools: Tools::default(),
            unused: Vec::new(),
            local: None,
            guests: Vec::new(),
            getting: None,
            shoot: false,
            shots: channel(),
            after: None,
            warmed: false,
            frozen: false,
            changed: true,
            meter: Meter::default(),
            keys: Controls::default(),
            scene: Scene::default(),
            start: Instant::now(),
            ticks: 0,
        }
    }

    /// Whether the mouse moves a pointer instead of the view.
    pub fn has_pages(&self) -> bool {
        self.menu.is_open() || self.mod_page().is_some() || self.game.as_ref().is_none_or(|g| g.has_screen() || !g.ready)
    }

    /// Whether a world on this computer still lacks much of its terrain, as after joining and far teleports.
    pub fn is_loading(&self, on_this_computer: bool) -> bool {
        // A full view has 4.4 chunks for each square of the distance at 12, and 3.6 at 32.
        let lacks = |g: &Game| g.map.len() < 3 * g.view_distance.pow(2).unsigned_abs() as usize;
        (on_this_computer || self.local.is_some()) && self.game.as_ref().is_some_and(lacks)
    }

    /// Without resource packs and Java mods, one of which may be why Frost crashed.
    pub fn enter_safe_mode(&mut self) {
        self.menu.safe = true;
        self.chosen_packs.clear();
        self.wanted_shaders = None;
        self.unused = std::mem::take(&mut self.tools.loaders);
    }

    fn leave_safe_mode(&mut self) {
        self.menu.safe = false;
        self.chosen_packs = packs::chosen(&self.folder);
        self.wanted_shaders = shaders::worn(&self.folder);
        self.tools.loaders = std::mem::take(&mut self.unused);
        // It may be getting ready without mods.
        self.local = None;
    }

    /// The guest, if keyboard and mouse belong to a page of a mod.
    fn mod_page(&self) -> Option<&Guest> {
        self.guests.iter().find(|g| g.page && !self.menu.is_open() && self.game.as_ref().is_some_and(|g| g.ready))
    }

    /// One that has stopped is not waited for.
    pub fn mods_are_here(&self) -> bool {
        self.guests.iter().all(|g| g.here)
    }

    /// The world's server speaks to clients of its loader only. Then the guest answers it.
    fn guided(&self) -> bool {
        self.local.as_ref().and_then(|l| l.loader).is_some_and(|l| l != Loader::Fabric)
    }

    /// Starts Minecraft's client if the next server has or shows something for it, and ends the ones that are not needed.
    fn call_guests(&mut self) -> Result<(), String> {
        // Frost's own server does not say everything that Minecraft's client needs.
        let ours = self.local.as_ref().is_some_and(|l| l.world.is_some() && l.process().is_none());
        let kinds = self.tools.kinds();
        let mut wanted = if ours { Vec::new() } else { java_mods::for_guests(&self.folder, &kinds) };
        // Clients of other loaders do not know what the mods of this world bring.
        if let Some(set) = &self.wanted {
            wanted.retain(|(l, _)| *l == set.loader || (*l, set.loader) == (Loader::Quilt, Loader::Fabric));
            if wanted.is_empty() && self.guided() {
                wanted.push((set.loader, set.mods.clone()));
            }
        }
        self.guests.retain(|g| wanted.iter().any(|(loader, mods)| (*loader, mods) == (g.loader, &g.mods)));
        for (loader, mods) in wanted {
            if self.guests.iter().all(|g| g.loader != loader) {
                let (player, size) = (&self.settings.player, self.input.screen_size);
                self.guests.push(Guest::start(&self.tools, (loader, mods), &self.folder, player, size)?);
            }
        }
        Ok(())
    }

    /// Minecraft's client hears the next server as well.
    fn invite(&mut self) -> Result<Vec<Relay>, String> {
        self.call_guests()?;
        let relay = |guest: &mut Guest| {
            let (relay, port) = Relay::open(matches!(guest.loader, Loader::Fabric | Loader::Quilt)).map_err(|e| e.to_string())?;
            guest.join(port);
            Ok(relay)
        };
        self.guests.iter_mut().map(relay).collect()
    }

    /// A loader that was wanted is there, or cannot be.
    fn look_for_loader(&mut self) {
        let Some(answer) = self.getting.as_ref().and_then(|g| g.try_recv().ok()) else { return };
        self.getting = None;
        let new = loaders::find(&[], &self.folder);
        let own = &mut self.tools.loaders;
        own.extend(new.into_iter().filter(|n| own.iter().all(|o| o.loader != n.loader)).collect::<Vec<_>>());
        self.menu.got_loader(self.tools.kinds(), answer.err());
    }

    pub fn join(&mut self, address: String) {
        self.local = None;
        self.menu.show(Page::Joining(address.clone()));
        // shortcut: servers of others get no mods, so one with new blocks turns Frost away. Needs a list of mods for each server.
        self.want(None);
        self.next = Some(address);
    }

    fn want(&mut self, set: Option<Set>) {
        if self.wanted != set {
            (self.wanted, self.reading) = (set, None);
        }
    }

    /// The player's resource packs may have changed, also in the middle of a game.
    fn change_clothes(&mut self, renderer: &mut Renderer) {
        for problem in renderer.problems() {
            eprintln!("shader pack: {problem}");
            self.menu.looks.problems.push(problem);
        }
        // Only once for each loss: making the pack anew may have to wait.
        let lost = renderer.lost_pack() && self.shaders.is_some() && self.wanted_shaders.is_some();
        if lost {
            self.losses += 1;
            eprintln!("the graphics driver gave the shader pack up, time {}", self.losses);
        }
        let looks = self.menu.is_dressing();
        if (std::mem::replace(&mut self.dressing, looks) && !looks || self.apply) && !self.menu.safe {
            self.chosen_packs = packs::chosen(&self.folder);
            self.wanted_shaders = shaders::worn(&self.folder);
        }
        if lost && self.losses < 3 {
            // As if it were not on yet, so that it is made anew.
            self.shaders = None;
        } else if lost {
            self.wanted_shaders = None;
            let _ = shaders::wear(&self.folder, None);
            let reason = "Your graphics driver stopped several times while it drew this pack, so Frost has turned it off.";
            self.menu.show(menu::message("The shader pack is off", reason));
        }
        if let Some(game) = &mut self.game {
            self.menu.show_rules(game, &self.meter.address);
        }
        self.sent.hear(self.game.as_mut(), &mut self.menu, &self.meter.address, &self.folder);
        self.wanted_packs = self.chosen_packs.iter().cloned().chain(self.sent.files()).collect();
        if looks && !self.apply || self.next.is_some() || self.joining.is_some() {
            return;
        }
        if self.wanted_packs == self.packs && self.words.code == self.settings.language && self.wanted_shaders == self.shaders {
            (self.apply, self.menu.looks.changed) = (false, false);
            return self.sent.worn(self.game.as_ref(), true);
        }
        // It takes seconds in which nothing moves, so the player is told in the frame before.
        if !std::mem::replace(&mut self.menu.busy, true) {
            return;
        }
        (self.menu.busy, self.apply, self.menu.looks.changed) = (false, false, false);
        self.gauge = Some(Gauge::default());
        // The blocks stay as they are: a world of its own mods is still running.
        self.wanted.clone_from(&self.worn);
        match self.dress(renderer) {
            Ok(_) => {
                if let Some(game) = &mut self.game {
                    game.dress(&self.look, &self.words, &self.colors, &mut renderer.terrain);
                }
                self.sent.worn(self.game.as_ref(), true);
            }
            Err(reason) => {
                // Those from before are still on. Without the server's and the player's new ones it goes on.
                self.sent.worn(self.game.as_ref(), false);
                self.chosen_packs.retain(|p| self.packs.contains(p));
                self.menu.show(menu::message("These resource packs cannot be used", reason));
            }
        }
    }

    /// Shows what is chosen now. `anew` also if it is the same, because the files of the pack may be different.
    fn dress_now(&mut self, anew: bool) {
        self.apply = true;
        if anew {
            self.shaders = None;
        }
    }

    /// A key for the shader packs, with the same meaning as in Iris.
    fn shader_key(&mut self, act: Act) {
        let line = match act {
            Act::ShaderPacks => return self.menu.show(Page::ShaderPacks),
            _ if self.menu.safe => "Safe Mode leaves shader packs off.".to_owned(),
            Act::ReloadShaders if self.wanted_shaders.is_none() => "No shader pack is on.".to_owned(),
            Act::ReloadShaders => {
                self.dress_now(true);
                "The shader pack is loaded again.".to_owned()
            }
            _ => match shaders::switch(&self.folder) {
                Ok(on) => {
                    let line = match on {
                        Some(name) => format!("Shaders on: {}", name.trim_end_matches(".zip")),
                        None if self.wanted_shaders.is_some() => "Shaders off".to_owned(),
                        None => "There is no shader pack yet. Discover has some.".to_owned(),
                    };
                    self.dress_now(false);
                    line
                }
                Err(reason) => reason,
            },
        };
        if let Some(game) = &mut self.game {
            game.chat.add(game.ticks, crate::text::plain(line));
        }
    }

    /// Light mode begins. Without a world it waits for the next one.
    fn begin_light(&mut self) {
        if self.game.as_ref().is_none_or(|g| !g.ready) {
            self.lighten = true;
            self.menu.shop.said = Some("Light mode finds the best settings when you enter a world.".into());
            return;
        }
        (self.lighten, self.gauge) = (false, None);
        let Some(name) = shaders::worn(&self.folder).map(|w| w.name) else { return };
        let begun = shaders::open(&self.folder, &name).and_then(|pack| {
            let before = shaders::Light { name, choices: pack.written(), resolution: self.settings.shader_resolution };
            // From now on the player can go back, also after a crash.
            shaders::keep_light(&self.folder, Some(before.clone()))?;
            // Whatever comes of it, the player knows about this pack.
            shaders::keep_heavy(&self.folder, before.name.clone())?;
            let limit = if self.settings.most_frames > 0 { self.settings.most_frames as f32 * 0.9 } else { f32::MAX };
            let now = pack.current_profile();
            let ladder = Ladder::new(&pack.profiles(), now.as_deref(), before.resolution, lighter::WANTED.min(limit));
            Ok(Tuning { before, ladder, gauge: Gauge::default() })
        });
        match begun {
            Ok(tuning) => {
                self.tuning = Some(tuning);
                self.menu.show_light(Lighter::Trying("Measuring how fast it is now.".into()));
                self.dress_now(false);
            }
            Err(reason) => self.menu.show(menu::message("Light mode does not work with this pack", reason)),
        }
    }

    /// Light mode ends before it has found something, and everything is as it was.
    fn stop_light(&mut self) {
        let Some(tuning) = self.tuning.take() else { return };
        let _ = self.try_light(&tuning.before, None).and_then(|_| shaders::keep_light(&self.folder, None));
        if self.menu.is_lightening() {
            self.menu.close();
        }
    }

    /// Sets the pack as the player had it, or as `rung` wants it. Gives words for that.
    fn try_light(&mut self, before: &shaders::Light, rung: Option<&Rung>) -> Result<String, String> {
        let mut pack = shaders::open(&self.folder, &before.name)?;
        pack.choose(&before.choices);
        let profile = rung.and_then(|r| r.profile.as_deref());
        if let Some(profile) = profile {
            pack.take_profile(profile);
        }
        shaders::keep_choices(&self.folder, &before.name, &pack.written())?;
        self.settings.shader_resolution = rung.map_or(before.resolution, |r| r.resolution);
        self.menu.keep(&self.settings);
        (self.changed, self.apply) = (true, true);
        let words = pack.words(&self.settings.language);
        let named = |p: &str| words.get(&format!("profile.{p}")).unwrap_or(p).to_owned();
        let profile = profile.map_or("Your own settings".into(), |p| format!("Profile {}", named(p)));
        Ok(format!("{profile}, shader resolution {:.0} %", self.settings.shader_resolution * 100.0))
    }

    /// Measures the shader pack: tells the player if it is too much, and lets light mode go on.
    fn weigh(&mut self, renderer: &Renderer) {
        let ready = self.game.as_ref().is_some_and(|g| g.ready);
        if !ready || self.shaders.is_none() || self.apply {
            if !ready || self.wanted_shaders.is_none() {
                self.stop_light();
            }
            return;
        }
        if self.lighten {
            return self.begin_light();
        }
        let now = Instant::now();
        let calm = self.focused && !self.is_loading(false) && !renderer.terrain.is_busy();
        if let Some(mut tuning) = self.tuning.take() {
            // Some terrain is never finished, for example next to a machine.
            let calm = calm || self.focused && tuning.gauge.age() > Duration::from_secs(15);
            let Some(rate) = tuning.gauge.frame(now, calm) else {
                self.tuning = Some(tuning);
                return;
            };
            let best = tuning.ladder.next(rate);
            let tried = self.try_light(&tuning.before, Some(tuning.ladder.rung()));
            let page = match (tried, best) {
                (Err(reason), _) => {
                    self.tuning = Some(tuning);
                    self.stop_light();
                    return self.menu.show(menu::message("Light mode has stopped", reason));
                }
                (Ok(how), None) => {
                    tuning.gauge = Gauge::default();
                    self.tuning = Some(tuning);
                    Lighter::Trying(format!("{rate:.0} frames a second so far. Now: {how}."))
                }
                (Ok(how), Some(best)) => {
                    let how = if tuning.ladder.is_first() {
                        let _ = shaders::keep_light(&self.folder, None);
                        if best >= lighter::WANTED { "It is fast enough already." } else { "Nothing made it faster." }.into()
                    } else {
                        how
                    };
                    Lighter::Done([tuning.ladder.first_rate(), best], how)
                }
            };
            return self.menu.show_light(page);
        }
        let Some(gauge) = &mut self.gauge else { return };
        let busy = self.menu.is_open() || self.game.as_ref().is_some_and(|g| g.has_screen());
        let rate = gauge.frame(now, calm && !busy);
        // Later the player is in the middle of something.
        let late = gauge.age() > Duration::from_secs(60);
        let Some(name) = self.shaders.as_ref().map(|w| &w.name) else { return };
        if rate.is_some() || late {
            self.gauge = None;
        }
        if let Some(rate) = rate.filter(|r| *r < lighter::TOO_FEW)
            && shaders::light(&self.folder).is_none()
            && !shaders::is_heavy(&self.folder, name)
        {
            self.menu.show_light(Lighter::Heavy(rate));
        }
    }

    /// The mods change as soon as no world needs them, and the world opens again.
    fn come_back(&mut self) {
        let Some(restart) = &mut self.restart else { return };
        if self.game.is_some() || self.local.is_some() || self.menu.shop.market.progress().is_some() {
            return;
        }
        if let Some((kind, change)) = restart.change.take() {
            self.guests.clear();
            self.menu.shop.done = None;
            let name = restart.to.clone().unwrap_or_else(|address| address);
            self.menu.show(Page::World { name, doing: "Changing your mods".into(), cancel: false });
            return self.menu.shop.market.change(kind, change);
        }
        let Some(done) = self.menu.shop.done.take() else { return };
        let to = std::mem::replace(&mut restart.to, Err(String::new()));
        self.restart = None;
        match (done, to) {
            (Err(reason), _) => self.menu.show(menu::message("Your mods did not change", reason)),
            (Ok(()), Err(address)) => self.join(address),
            (Ok(()), Ok(name)) => {
                if let Some(Order::World(world, birth)) = self.menu.reopen(&name) {
                    self.open_world(&world, birth.as_ref());
                }
            }
        }
    }

    /// Reads Minecraft's own blocks and items when Frost starts for the first time.
    fn read_minecraft(&mut self, renderer: &mut Renderer) {
        // After something went wrong it begins again when the player goes back.
        if !self.bare || self.next.is_some() || self.menu.message().is_some() {
            return;
        }
        match self.dress(renderer) {
            Ok(true) => self.menu.show(Page::Home),
            Ok(false) if self.menu.is_waiting() => {}
            Ok(false) => {
                let doing = "Reading your Minecraft. This takes about a minute, and only the first time.".into();
                self.menu.show(Page::World { name: "Welcome to Frost".into(), doing, cancel: false });
            }
            Err(reason) => self.menu.show(menu::message("Frost cannot read your Minecraft", reason)),
        }
    }

    /// Loads the blocks and items that are wanted, and then connects.
    fn get_dressed(&mut self, renderer: &mut Renderer) {
        let Some(address) = self.next.take() else { return };
        match self.dress(renderer) {
            Ok(true) => self.connect(address),
            Ok(false) => {
                self.menu.doing("Reading the blocks and items of your mods, once for this set of mods".into());
                self.next = Some(address);
            }
            Err(reason) => {
                self.wanted = self.worn.clone();
                self.leave_with(menu::message("Frost cannot read the blocks and items of your mods", reason));
            }
        }
    }

    /// Whether the right blocks and items are loaded now.
    fn dress(&mut self, renderer: &mut Renderer) -> Result<bool, String> {
        if !self.bare
            && self.wanted == self.worn
            && self.wanted_packs == self.packs
            && self.words.code == self.settings.language
            && self.wanted_shaders == self.shaders
        {
            return Ok(true);
        }
        if !self.read_mods()? {
            return Ok(false);
        }
        let [jar, data] = &self.plain;
        let set = self.wanted.as_ref();
        let (mods, data) = set.map_or((&[][..], data), |s| (&s.mods, &s.data));
        // Without its shaders the world still looks like Minecraft, so a bad pack is no reason to stop.
        let shaders = self.wanted_shaders.as_ref().map(|w| shaders::open(&self.folder, &w.name)).transpose();
        let (shaders, mut problem) = shaders.map_or_else(|e| (None, Some(e)), |s| (s, None));
        let language = &self.settings.language;
        let (contents, sprites) = Contents::load(jar, mods, &self.wanted_packs, data, &self.letters, language, shaders.as_ref())?;
        problem = renderer.dress(&contents.look, sprites, shaders).err().or(problem);
        self.menu.looks.problems.clear();
        if let Some(problem) = problem {
            // It would fail again at every start.
            self.wanted_shaders = None;
            shaders::wear(&self.folder, None)?;
            self.menu.show(menu::message("This shader pack cannot be used", problem));
        }
        self.shaders.clone_from(&self.wanted_shaders);
        let skins = std::mem::take(&mut self.art.skins);
        (self.look, self.art) = (contents.look, contents.art);
        self.art.skins = skins;
        (self.words, self.facts, self.colors) = (Rc::new(contents.words), Rc::new(contents.facts), Rc::new(contents.colors));
        self.bare = false;
        self.worn.clone_from(&self.wanted);
        self.packs.clone_from(&self.wanted_packs);
        let mods = self.worn.as_ref().map_or_else(Vec::new, |s| s.mods.clone());
        self.audio.send(audio::Order::Wear { jar: self.plain[0].clone(), mods, packs: self.packs.clone() });
        self.changed = true;
        Ok(true)
    }

    /// Whether the facts of the wanted mods are there. Begins to read them if nobody has.
    fn read_mods(&mut self) -> Result<bool, String> {
        let set =
            self.wanted.clone().unwrap_or_else(|| Set { loader: Loader::Fabric, mods: Vec::new(), data: self.plain[1].clone() });
        if set.is_read() {
            return Ok(true);
        }
        match self.reading.get_or_insert_with(|| set.read(&self.tools)).try_recv() {
            Ok(result) => {
                self.reading = None;
                result.map(|()| true)
            }
            Err(TryRecvError::Empty) => Ok(false),
            Err(TryRecvError::Disconnected) => Err("The reading has stopped.".into()),
        }
    }

    fn connect(&mut self, address: String) {
        let Some(place) = servers::split(&address) else {
            return self.menu.show(menu::message("Not an address", address));
        };
        let relays = match self.invite() {
            Ok(relays) => relays,
            Err(reason) => return self.leave_with(menu::message("Java mods do not start", reason)),
        };
        let Settings { player: name, view_distance, language, .. } = self.settings.clone();
        let (sender, answer) = channel();
        let transferred = std::mem::take(&mut self.transferred);
        if !transferred {
            // They were for the servers before.
            self.cookies = Cookies::default();
        }
        let cookies = Arc::clone(&self.cookies);
        let own = self.local.as_ref().is_some_and(|l| l.world.is_some());
        let loader = self.local.as_ref().and_then(|l| l.loader).filter(|_| self.guided());
        let guided = loader.map(Start::mark);
        if let Some(loader) = loader {
            self.menu.doing(format!("Starting the mods for {}", loader.label()));
        }
        // A world on this computer does not check accounts.
        let login = self.login.clone().filter(|_| !own);
        // Looking up the name and connecting can take many seconds.
        std::thread::spawn(move || {
            let name = login.as_ref().map_or(name, |l| l.name.clone());
            let account = login.and_then(|l| l.account());
            let (host, port) = servers::find(place);
            let options =
                Options { guided, host, port, name, view_distance, language, relays, transferred, cookies, own, account };
            drop(sender.send(Connection::open(options).map_err(|e| e.to_string())));
        });
        self.joining = Some((address, answer));
    }

    /// The player looks for a world: much of the server's start can be done meanwhile.
    fn get_ready(&mut self) {
        // Who last played in a world without Java most likely goes on there.
        let ours = worlds::list(&self.folder).first().is_some_and(|w| w.ours);
        if self.local.is_none() && !ours && worlds::has_agreed(&self.folder) {
            // What is wrong is said when a world is chosen.
            self.local = Local::start(&self.tools, &self.folder, self.settings.view_distance).ok();
        }
    }

    /// Starts a world on this computer. `birth` if there is none yet.
    pub fn open_world(&mut self, world: &World, birth: Option<&Birth>) {
        if world.ours {
            // One that is getting ready is not needed.
            self.local = None;
            match Local::ours(&self.plain, &self.folder, world, birth, &self.settings) {
                Ok(local) => {
                    self.menu.show(Page::World { name: world.name.clone(), doing: "Making the land".into(), cancel: true });
                    (self.local, self.frozen) = (Some(local), false);
                    self.want(None);
                }
                Err(reason) => self.menu.show(menu::message("The world does not open", reason)),
            }
            return;
        }
        let distance = self.settings.view_distance;
        let ready = self.local.take().filter(|l| l.suits(distance, &self.tools));
        let local = ready.map_or_else(|| Local::start(&self.tools, &self.folder, distance), Ok);
        let opened = local.and_then(|mut local| {
            local.open(&self.folder, world, birth, &self.settings)?;
            Ok(local)
        });
        match opened {
            Ok(local) => {
                let doing = "Starting Minecraft's server".into();
                self.menu.show(Page::World { name: world.name.clone(), doing, cancel: true });
                self.local = Some(local);
                self.frozen = false;
                self.want(Set::find(&self.folder, &self.tools));
                // At the same time as the server starts. What goes wrong is said when it runs.
                if self.reading.is_none() {
                    let _ = self.read_mods();
                }
                // The server waits for it. At the first time the computer has enough to do with reading.
                if self.guided() && self.reading.is_none() {
                    // What is wrong is said when it is needed.
                    let _ = self.call_guests();
                }
            }
            Err(reason) => self.menu.show(menu::message("The world does not open", reason)),
        }
    }

    /// Ends the way to a server and the stay on it.
    pub fn leave(&mut self) {
        (self.game, self.joining, self.next) = (None, None, None);
        self.audio.send(audio::Order::Stop { name: None, source: None });
        match self.local.as_mut().and_then(|l| l.world.clone().zip(Some(l))) {
            Some((name, local)) => {
                local.order("stop");
                local.leaving = true;
                self.menu.show(Page::World { name, doing: "Saving the world".into(), cancel: false });
            }
            None => self.menu.show(Page::Home),
        }
    }

    /// Leaves because of something that the player has to know.
    fn leave_with(&mut self, page: Page) {
        self.leave();
        // A world on this computer is saved first.
        if self.local.is_some() { self.after = Some(page) } else { self.menu.show(page) }
    }

    /// What the server of the own world says.
    fn hear_local(&mut self) {
        while let Some(news) = self.local.as_mut().and_then(Local::hear) {
            match (news, &self.local) {
                // The player did not wait for the start.
                (News::Early, _) | (News::Says(_) | News::Ready, Some(Local { leaving: true, .. })) => {}
                (News::Says(text), _) => self.menu.doing(text),
                (News::Ready, Some(local)) => self.next = Some(format!("127.0.0.1:{}", local.port)),
                // It was only getting ready. Choosing a world tries again and says what is wrong.
                (News::Over(_), Some(Local { world: None, .. })) => self.local = None,
                (News::Over(wrong), _) => {
                    self.local = None;
                    if wrong.is_some() {
                        self.restart = None;
                    }
                    (self.game, self.joining, self.next) = (None, None, None);
                    self.audio.send(audio::Order::Stop { name: None, source: None });
                    let wrong = wrong.map(|reason| menu::message("The world has ended", reason));
                    // The reason of the server says more than the end of the connection.
                    match wrong.or(self.after.take()) {
                        Some(page) => self.menu.show(page),
                        None => {
                            self.menu.show(Page::Home);
                            self.menu.show_worlds();
                        }
                    }
                }
                _ => {}
            }
        }
        let looks = self.menu.looks_for_a_world();
        if looks && !self.warmed && self.restart.is_none() {
            self.get_ready();
        }
        self.warmed = looks;
        let playing_with_mods = !self.guests.is_empty() && self.game.is_some();
        self.menu.shop.in_use =
            playing_with_mods || self.local.as_ref().is_some_and(|l| l.world.is_some() && l.process().is_some());
        // It has loaded the mods that were on.
        if self.menu.is_modding() {
            self.local = self.local.take().filter(|l| l.world.is_some());
        }
        let still = self.menu.is_open() && self.game.as_ref().is_some_and(|g| g.ready);
        if let Some(local) = self.local.as_mut().filter(|_| still != self.frozen) {
            local.order(if still { "tick freeze" } else { "tick unfreeze" });
            self.frozen = still;
        }
    }

    /// Takes in what the network brought, and what the settings changed.
    pub fn receive(&mut self, renderer: &mut Renderer) {
        if let Some((address, answer)) = &self.joining
            && let Ok(answer) = answer.try_recv()
        {
            let address = address.clone();
            self.joining = None;
            match answer {
                Ok(connection) => {
                    let (words, facts, colors) = (Rc::clone(&self.words), Rc::clone(&self.facts), Rc::clone(&self.colors));
                    self.game = Some(Game::new(connection, &self.look, facts, words, colors, self.settings.clone()));
                    if let Some(game) = &mut self.game {
                        (game.hotbars, game.folder) = (Hotbars::load(&self.folder), self.folder.clone());
                        game.locked = self.local.as_ref().is_some_and(|l| l.locked);
                    }
                    self.gauge = Some(Gauge::default());
                    self.menu.joined(&address, self.local.as_ref().and_then(|l| l.world.clone()));
                    (self.meter.joined, self.meter.address) = (Instant::now(), address);
                }
                Err(reason) => {
                    self.leave_with(menu::message("Could not connect", reason));
                }
            }
        }
        if let Some(game) = &mut self.game {
            game.guest_shows =
                self.guests.iter().any(|g| self.worn.is_some() || matches!(g.loader, Loader::Fabric | Loader::Quilt));
            game.receive(&mut renderer.terrain);
            // A server may ask something on the way.
            if game.ready || matches!(game.screen, Screen::Form(_)) {
                self.menu.entered();
            } else if !self.menu.is_open() && !game.has_screen() && game.player.entity_id == 0 {
                self.menu.show(Page::Joining(self.meter.address.clone()));
            }
            if std::mem::take(&mut game.counts.changed) {
                self.menu.counts = game.count_up();
            }
            if let Some((host, port)) = game.transfer.take() {
                let address = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
                self.leave();
                self.join(address);
                self.transferred = true;
            } else if let Some(text) = game.closed.take() {
                self.leave_with(Page::Message { title: "Disconnected".into(), text });
            }
        }
        self.hear_local();
        self.come_back();
        self.read_minecraft(renderer);
        self.get_dressed(renderer);
        self.change_clothes(renderer);
        if self.game.is_none() {
            // The next world begins with an empty picture on both sides.
            renderer.overlays.iter_mut().for_each(Overlay::clear);
        }
        let size = self.input.screen_size;
        let scale = ui::scale(size, self.settings.interface_scale) as u8;
        let guided = self.guided();
        let mut lost = None;
        self.guests.retain_mut(|guest| {
            let overlay = &mut renderer.overlays[guest.loader as usize];
            let Some(reason) = guest.receive(overlay, self.game.as_mut(), size, scale) else { return true };
            // The world goes on without them.
            overlay.clear();
            if let Some(game) = &mut self.game {
                if guided && !game.ready {
                    lost = Some(reason);
                    return false;
                }
                game.shapes.retain(|_, shape| shape.loader != guest.loader);
                let line = format!("The mods for {} have stopped and start again when you join. {reason}", guest.loader.label());
                game.chat.add(game.ticks, crate::text::colored(line, [255, 170, 0]));
            }
            false
        });
        if let Some(reason) = lost {
            self.leave_with(menu::message("The mods of this world do not start", reason));
        }
        match self.guests.iter_mut().find_map(|g| g.chosen.take()) {
            Some(Chosen::Leave) if self.game.is_some() => self.leave(),
            Some(Chosen::Options) if self.game.is_some() => self.menu.show(Page::Settings),
            _ => {}
        }
        self.look_for_loader();
        for shot in self.shots.1.try_iter() {
            if let Some(game) = &mut self.game {
                let line = shot.map_or_else(|e| format!("No screenshot: {e}"), |name| format!("Saved in screenshots: {name}"));
                game.chat.add(game.ticks, crate::text::plain(line));
            }
        }
        if std::mem::take(&mut self.changed) {
            renderer.set_vsync(self.settings.vsync);
            self.audio.send(audio::Order::Volumes(self.settings.volumes));
            if let Some(game) = &mut self.game {
                game.apply(self.settings.clone(), &mut renderer.terrain);
            }
        }
    }

    /// How fast time goes, for servers that go slower.
    pub fn speed(&self) -> f32 {
        self.game.as_ref().map_or(1.0, |g| g.tick_rate / 20.0)
    }

    /// One tick. `keys` replaces keyboard and mouse.
    pub fn tick(&mut self, renderer: &mut Renderer, keys: Option<Controls>) {
        let start = Instant::now();
        self.step(renderer, keys);
        self.meter.ticked(start.elapsed());
    }

    fn step(&mut self, renderer: &mut Renderer, keys: Option<Controls>) {
        self.ticks += 1;
        self.art.ticks += 1;
        let own = self.input.controls(&self.settings);
        let keys = keys.unwrap_or(own);
        renderer.animate();
        match &mut self.game {
            // The player stands still with the world.
            Some(_) if self.frozen => {}
            Some(game) => {
                let mut keys = if self.menu.is_open() || game.has_screen() { Controls::default() } else { keys };
                let modules = &game.settings.modules;
                game.toggles[0] &= modules.on("toggle_sprint");
                game.toggles[1] &= modules.on("toggle_sneak");
                game.toggles[2] &= modules.has("freelook", "toggle");
                keys.freelook = if modules.has("freelook", "toggle") { game.toggles[2] } else { keys.freelook };
                keys.sprint |= game.toggles[0];
                keys.sneak |= game.toggles[1];
                game.tick(&keys, &mut renderer.terrain);
                for guest in &mut self.guests {
                    guest.follow(&game.player, keys.sneak, keys.sprint);
                    guest.explain(game.hints.get_mut());
                }
                self.keys = keys;
                game.orders.drain(..).for_each(|order| self.audio.send(order));
            }
            None => {
                let music = Some(("music.menu".to_owned(), [20, 600]));
                self.audio.send(audio::Order::Hear(Box::new(Ears { music, ..Ears::default() })));
            }
        }
    }

    /// A key or button goes down or up. `repeat` for keys that are held.
    pub fn hold(&mut self, bind: Bind, down: bool, repeat: bool) {
        self.input.down.retain(|b| *b != bind);
        if down && self.settings.keys.on(bind).any(|a| a == Act::Screenshot) && !self.menu.is_open() {
            self.shoot |= !repeat;
            return;
        }
        if let Some(guest) = self.mod_page() {
            return guest.hold(bind, down, repeat, self.input.held);
        }
        let pages = self.has_pages();
        // These do something in Minecraft itself, which Frost does too.
        let own =
            matches!(bind, Bind::Key(KeyCode::Escape | KeyCode::F1 | KeyCode::F2 | KeyCode::F3 | KeyCode::F5 | KeyCode::F11));
        if !own && (!down || !pages) {
            self.guests.iter().for_each(|g| g.hold(bind, down, repeat, self.input.held));
        }
        if down && !pages {
            self.input.down.push(bind);
        }
        if down && self.settings.keys.on(bind).any(|a| a == Act::Fullscreen) && !repeat && !self.menu.is_open() {
            self.settings.fullscreen ^= true;
            self.menu.keep(&self.settings);
            return;
        }
        match bind {
            Bind::Mouse(button) => self.press(&if down { Press::Down(button) } else { Press::Up(button) }),
            Bind::Key(key) if down && (pages || !repeat) => self.press(&Press::Key(key)),
            Bind::Key(_) => {}
        }
    }

    pub fn press(&mut self, press: &Press) {
        if let Some(guest) = self.mod_page() {
            return match press {
                Press::Moved => guest.point(self.input.mouse),
                Press::Wheel(up) => guest.wheel(*up),
                Press::Text(text) => guest.write(text),
                // Those that are held came another way.
                _ => {}
            };
        }
        if self.menu.is_open() {
            let scale = menu::scale(self.input.screen_size);
            let mouse = self.input.mouse.map(|m| m / scale);
            let order = self.menu.press(press, self.input.held, mouse, &mut self.settings);
            if order.is_some() && !matches!(press, Press::Moved | Press::Text(_)) {
                let click = Noise { name: "ui.button.click".into(), at: Place::Here, source: 10, volume: 0.25, pitch: 1.0 };
                self.audio.send(audio::Order::Play(click));
            }
            match order {
                Some(Order::Join(address)) => self.join(address),
                Some(Order::World(world, birth)) => self.open_world(&world, birth.as_ref()),
                Some(Order::Leave) => self.leave(),
                Some(Order::Dialog) => {
                    let game = self.game.as_mut();
                    if let Some((game, shown)) = game.and_then(|g| g.extra_dialog(true).map(|d| (g, d))) {
                        game.show_dialog(&shown, true);
                    }
                }
                Some(Order::Statistics) => {
                    if let Some(game) = &self.game {
                        game.send(&frost_net::send::ask_statistics());
                    }
                }
                Some(Order::Usual) => self.leave_safe_mode(),
                Some(Order::LetGo) => {
                    if self.game.is_none() {
                        self.guests.clear();
                        self.local = self.local.take().filter(|l| l.world.is_some());
                    }
                }
                Some(Order::GetLoader(loader)) => {
                    if self.getting.is_none() {
                        self.getting = Some(loaders::install(loader, &self.tools, &self.folder));
                    }
                }
                Some(Order::Dress) => {
                    self.dress_now(false);
                    self.changed = true;
                }
                Some(Order::Light(true)) => self.begin_light(),
                Some(Order::Light(false)) => self.stop_light(),
                Some(Order::Restart) => {
                    let change = self.menu.shop.waiting.take();
                    let world = self.local.as_ref().and_then(|l| l.world.clone());
                    self.leave();
                    self.restart = Some(Restart { change, to: world.ok_or(self.meter.address.clone()) });
                }
                Some(Order::Quit) => self.quit = true,
                Some(Order::Changed) => self.changed = true,
                Some(Order::Click) | None => {}
            }
        } else if let Some(game) = &mut self.game {
            if let Press::Down(button @ (0 | 1)) = press
                && !game.has_screen()
            {
                self.meter.click(*button == 1);
            }
            match self.input.press(game, press) {
                Wish::Nothing => {}
                Wish::Menu => self.show_pause(),
                Wish::Modules => self.menu.show(Page::Modules),
                Wish::Shaders(act) => self.shader_key(act),
                Wish::Leave => self.leave(),
            }
        }
    }

    /// The player looks at something else.
    pub fn pause(&mut self) {
        if !self.has_pages() {
            self.show_pause();
        }
    }

    /// Frost's own page, or Minecraft's with the buttons of mods.
    fn show_pause(&mut self) {
        if let Some(guest) = self.guests.iter().find(|g| g.here && self.settings.minecraft_menus) {
            return guest.pause();
        }
        let name = self.game.as_ref().and_then(|g| g.dialog_name(&g.extra_dialog(true)?));
        self.menu.extra = name.map_or_else(String::new, |n| crate::text::joined(&n));
        self.menu.show(Page::Pause { own: self.local.is_some() });
    }

    pub fn turn(&mut self, [x, y]: [f32; 2]) {
        let Some(game) = &mut self.game else { return };
        let speed = 0.15 * self.settings.sensitivity / game.zoom[1];
        let y = if self.settings.invert_mouse { -y } else { y };
        let turned = |[yaw, pitch]: [f32; 2], y: f32| [yaw + x * speed, (pitch + y * speed).clamp(-90.0, 90.0)];
        if let Some((camera, _)) = &mut game.freelook {
            *camera = turned(*camera, if game.settings.modules.has("freelook", "invert") { -y } else { y });
            return;
        }
        let player = &mut game.player;
        [player.yaw, player.pitch] = turned([player.yaw, player.pitch], y);
    }

    pub fn draw(&mut self, renderer: &mut Renderer, partial: f32) {
        let start = Instant::now();
        self.scene.clear();
        if self.meter.frame(start) {
            renderer.timer.wanted = self.settings.modules.has("pulse", "graphics");
            self.meter.graphics = renderer.timer.wanted.then(|| (renderer.timer.time, renderer.memory()));
            self.meter.chunks(self.game.as_ref().map_or(0, |g| g.chunks_received));
        }
        let game = self.game.as_mut().filter(|g| g.ready);
        let playing = game.is_some();
        let partial = if self.frozen { 1.0 } else { partial };
        let (view, sky) = match game {
            Some(game) => {
                let arranging = self.menu.is_arranging();
                self.meter.java.clear();
                self.meter
                    .java
                    .extend(self.local.iter().filter_map(Local::process).chain(self.guests.iter().map(Guest::process)));
                let terrain = renderer.terrain.stats;
                let sources = Sources { meter: &mut self.meter, input: &self.input, keys: &self.keys, arranging, terrain };
                let (view, sky, areas) = world(game, &mut self.art, renderer, &mut self.scene, sources, partial);
                self.menu.panels = areas;
                (view, sky)
            }
            None => {
                renderer.terrain.hide();
                let view = View { position: glam::DVec3::ZERO, yaw: 0.0, pitch: 0.0, fov: 70.0, tilt: Mat4::IDENTITY };
                (view, Sky::default())
            }
        };
        // Both ways end where they began after so many seconds, so that the pattern never jumps.
        self.scene.glint = self.art.texture(&mut renderer.atlas, "misc/enchanted_glint_item").map(|g| {
            let round = |seconds: f32| (self.start.elapsed().as_secs_f32() / seconds).fract() * g.width * g.zoom;
            (g, [-round(40.0), round(25.0)])
        });
        self.scene.time = self.start.elapsed().as_secs_f32();
        let scale = menu::scale(self.input.screen_size);
        let mut ui = Ui {
            art: &mut self.art,
            atlas: &mut renderer.atlas,
            batch: &mut self.scene.interface,
            words: &self.words,
            facts: &self.facts,
            scale,
            size: self.input.screen_size.map(|s| s as f32 / scale),
            mouse: self.input.mouse.map(|m| m / scale),
            // In front of the game's own windows.
            depth: 0.9,
            tick: self.ticks,
            minecraft: self.settings.minecraft_menus,
        };
        if self.menu.is_open() {
            self.menu.draw(&mut ui, &self.settings, playing, self.start.elapsed().as_secs_f32());
        } else if !playing {
            // The world is on its way, for example to another dimension.
            ui.fill([0.0, 0.0, ui.size[0], ui.size[1]], [15, 18, 20, 255]);
            if let Some(game) = &self.game {
                ui.scale = ui::scale(self.input.screen_size, game.settings.interface_scale);
                ui.size = self.input.screen_size.map(|s| s as f32 / ui.scale);
                ui.mouse = self.input.mouse.map(|m| m / ui.scale);
                game.screen.draw(&mut ui, game);
            }
            let middle = [ui.size[0] / 2.0, ui.size[1] / 2.0];
            ui.label((Face::Display, 26.0), "Entering the world", middle, 0.5, [231, 238, 241, 255]);
        }
        if !self.menu.is_open() {
            self.menu.draw_busy(&mut ui);
        }
        let page = self.mod_page().is_some();
        let hidden = self.game.as_ref().is_none_or(|g| g.hide_interface) && !page;
        for (i, overlay) in renderer.overlays.iter_mut().enumerate() {
            let guest = self.guests.iter().find(|g| g.loader as usize == i);
            overlay.in_front = page && guest.is_some_and(|g| g.page);
            // A page of a mod is alone, as it would be in Minecraft.
            overlay.shown = guest.is_some() && playing && !hidden && (!page || overlay.in_front);
        }
        renderer.shoot = std::mem::take(&mut self.shoot);
        renderer.draw(&view, &sky, &self.scene);
        self.meter.drew(start.elapsed(), renderer.waited);
        self.weigh(renderer);
        if let Some(image) = renderer.shot.take() {
            // To pack it takes longer than a frame.
            let (answer, folder) = (self.shots.0.clone(), self.folder.join("screenshots"));
            std::thread::spawn(move || answer.send(crate::shot::keep(&folder, &image)));
        }
    }
}

/// The world as the player sees it, with everything in it and the game's interface.
fn world(
    game: &mut Game,
    art: &mut Art,
    renderer: &mut Renderer,
    scene: &mut Scene,
    mut sources: Sources,
    partial: f32,
) -> (View, Sky, Vec<Area>) {
    let input = sources.input;
    let eyes = game.eyes(partial);
    let [yaw, pitch] = game.freelook.map_or_else(|| game.turned(partial), |f| f.0);
    let mut view = View { position: eyes, yaw, pitch, fov: 0.0, tilt: Mat4::IDENTITY };
    (view.fov, view.tilt) = (game.fov(game.settings.fov, partial), game.tilt(partial));
    if game.camera > 0 {
        if game.camera == 2 && game.freelook.is_none() {
            (view.yaw, view.pitch) = (view.yaw + 180.0, -view.pitch);
        }
        let back = match game.freelook {
            Some((turned, _)) => -crate::game::toward(turned),
            None if game.camera == 1 => -game.look(),
            None => game.look(),
        };
        let wall = interact::aim(&game.map, &game.look.table, eyes, back, 4.0);
        let distance = wall.map_or(4.0, |w| w.point.distance(eyes) - 0.2).max(0.1);
        view.position += back.as_dvec3() * distance;
    }
    let matrix = view.matrix(renderer.aspect());
    renderer.shader_resolution = game.settings.shader_resolution;
    renderer.terrain.prepare(&game.map, view.position, &matrix);
    game.show_target(view.position, scene);
    let turn = [view.yaw, view.pitch];
    let sky = game.sky(view.position, view.direction(), partial);
    art.named = Rc::clone(&game.named);
    art.needles = game.needles(partial);
    let sees = &renderer.terrain;
    let mut stage = Stage { art, atlas: &mut renderer.atlas, scene, game, eyes: view.position, turn, partial };
    stage.scene.moment = game.moment(view.position, partial);
    stage.heaven(&sky, (game.view_distance * 16) as f32);
    // The larger, the further away it can be seen, and the further the player wants to see.
    let far = 64.0 * (f64::from(game.view_distance) / 8.0).clamp(1.0, 2.5);
    for entity in game.crowd.all.values().filter(|e| {
        let [x1, y1, z1, x2, y2, z2] = e.bounds();
        let far = (far * (x2 - x1 + y2 - y1 + z2 - z1) / 3.0).max(64.0);
        (game.camera > 0 || game.watched != Some(e.id)) && e.position.distance_squared(view.position) < far * far
    }) {
        let [low, high] = entity.reach();
        let [inside, open] = if entity.reaches_far() { [true; 2] } else { sees.sees(low, high) };
        if inside && open {
            stage.entity(entity);
        }
        // Names are seen through walls.
        if inside {
            stage.name_tag(entity);
        }
    }
    for (item, by, age) in &game.picked {
        if let Some(to) = game.place_of(*by, partial) {
            let way = ((*age as f32 + partial) / 3.0).clamp(0.0, 1.0);
            let mut item = item.clone();
            item.position = item.place(partial).lerp(to + glam::DVec3::Y * 0.8, f64::from(way * way));
            item.before = item.position;
            stage.figure(&item);
        }
    }
    stage.things();
    stage.pistons();
    stage.cracks();
    stage.particles();
    stage.rain();
    stage.border((game.view_distance * 16).into());
    if game.camera > 0 {
        stage.entity(&game.me);
    } else if !game.player.spectator() && !game.hide_interface {
        stage.hands();
    }
    let scale = ui::scale(input.screen_size, game.settings.interface_scale);
    let mut ui = Ui {
        art,
        atlas: &mut renderer.atlas,
        batch: &mut scene.hud,
        words: &game.words,
        facts: &game.facts,
        scale,
        size: input.screen_size.map(|s| s as f32 / scale),
        mouse: input.mouse.map(|m| m / scale),
        depth: 0.0,
        tick: game.ticks,
        minecraft: false,
    };
    game.draw_overlays(&mut ui, partial);
    let mut areas = Vec::new();
    if !game.hide_interface {
        if game.seer().is_some_and(|e| e.kind == "enderman") {
            // They see everything in its opposite colour.
            scene.inverted.fill([0.0, 0.0, ui.size[0] * ui.scale, ui.size[1] * ui.scale], 0.0, [255; 4]);
        }
        game.draw_hud(&mut ui, &mut scene.inverted);
        ui.above();
        areas = game.draw_panels(&mut ui, &mut sources);
    }
    ui.batch = &mut scene.interface;
    game.screen.draw(&mut ui, game);
    (view, sky, areas)
}
