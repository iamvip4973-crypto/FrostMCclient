//! What the client knows about the game, kept up to date from the server's events.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use frost_assets::{Biome, ColorMaps};
use frost_net::{Change, Closed, Commands, Connection, Event, Item, Listed, Nbt, SoundPlace, Spawn, Writer, send};
use frost_physics::{Abilities, Body, Input, Surfaces, World};
use frost_render::{Look, Terrain};
use frost_world::ChunkMap;
use glam::{DVec3, Vec3, Vec4};

use crate::art::Named;
use crate::audio::Order;
use crate::blocks::Things;
use crate::board::Board;
use crate::border::Border;
use crate::chat::Chat;
use crate::dialogs::Book;
use crate::entities::{Crowd, Entity};
use crate::facts::{Facts, local};
use crate::hand::Raised;
use crate::hud::Titles;
use crate::interact::{self, Digging, Guesses, Target};
use crate::inventory::Inventory;
use crate::maps::Maps;
use crate::overlay::Head;
use crate::particles::Particles;
use crate::pistons::Moving;
use crate::ride::Ride;
use crate::screen::{Drag, Screen};
use crate::settings::Settings;
use crate::sky::{self, Environment};
use crate::sounds;
use crate::spectate::Spectate;
use crate::text::{Span, Words, plain};
use crate::weather::Weather;

/// The keys as they are in one tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controls {
    /// 1, 0 or -1.
    pub forward: f64,
    pub left: f64,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
    pub zoom: bool,
    /// The camera turns, the player does not.
    pub freelook: bool,
    /// Shows the list of players.
    pub list: bool,
    pub attack: bool,
    pub attack_pressed: bool,
    pub use_item: bool,
    pub use_pressed: bool,
}

#[derive(Debug, Default)]
pub struct Player {
    pub entity_id: i32,
    pub body: Body,
    /// Position and eye height one tick ago.
    pub(crate) before: (DVec3, f64),
    pub(crate) eye_height: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub game_mode: u8,
    pub health: f32,
    pub food: i32,
    pub saturation: f32,
    pub experience: (f32, i32),
    /// Selected place of the hotbar.
    pub slot: usize,
    pub flying: bool,
    may_fly: bool,
    pub fly_speed: f32,
    /// Ticks since the arm started to swing.
    pub swing: Option<u32>,
}

impl Player {
    pub fn creative(&self) -> bool {
        self.game_mode == 1
    }

    pub fn spectator(&self) -> bool {
        self.game_mode == 3
    }

    pub(crate) fn place(&mut self, position: DVec3) {
        self.body.position = position;
        self.eye_height = self.body.eyes();
        self.before = (position, self.eye_height);
    }
}

/// What the server was told last, so that only changes are sent.
#[derive(Debug, Default)]
struct Told {
    position: DVec3,
    look: [f32; 2],
    flags: u8,
    /// Ticks since the position was sent.
    quiet: u32,
    keys: u8,
    sprinting: bool,
    slot: usize,
}

pub struct Game {
    pub look: Arc<Look>,
    pub facts: Rc<Facts>,
    pub(crate) surfaces: Surfaces,
    pub inventory: Inventory,
    pub(crate) guesses: Guesses,
    pub digging: Digging,
    pub target: Option<Target>,
    /// Eating, drawing a bow and so on.
    pub using: bool,
    /// Ticks since the use began.
    pub used: u32,
    pub particles: Particles,
    /// For the thread that plays sounds.
    pub orders: Vec<Order>,
    pub(crate) heard: sounds::Body,
    /// Blocks that others dig, by the id of who does it: place, stage and since when.
    pub cracks: HashMap<i32, ([i32; 3], u8, u64)>,
    /// Items that fly to who picked them up, and for how many ticks.
    pub picked: Vec<(Entity, i32, u32)>,
    pub board: Board,
    pub maps: Maps,
    pub border: Border,
    pub(crate) head: Head,
    pub settings: Settings,
    /// Where the last blow came from.
    pub(crate) hurt_from: f32,
    /// Ticks in bed.
    pub(crate) sleep: u32,
    pub(crate) offers: Option<frost_net::board::Offers>,
    pub(crate) stonecutter: Vec<(frost_net::recipe::Items, frost_net::recipe::Shown)>,
    pub(crate) recipes: crate::recipes::Recipes,
    /// The world is the player's own, but its commands are off.
    pub locked: bool,
    pub(crate) trees: crate::advancements::Trees,
    /// The open window ends after this press.
    pub(crate) close_later: bool,
    /// What a click opens in place of the page that it was on.
    pub(crate) next_screen: Option<Screen>,
    /// Minecraft's own client listens and shows the windows of mods.
    pub guest_shows: bool,
    /// What mods draw with their own code, as Minecraft's client next to Frost says.
    pub shapes: crate::guest::Shapes,
    /// Addresses of the server with their names.
    pub(crate) links: Vec<(Nbt, String)>,
    /// The list of players is shown.
    pub show_list: bool,
    /// When a totem saved the player.
    pub totem: Option<u64>,
    pub words: Rc<Words>,
    pub ticks: u64,
    pub screen: Screen,
    pub chat: Chat,
    pub titles: Titles,
    /// Page of the creative inventory that was open last.
    pub creative_tab: usize,
    /// How the player died.
    pub death: Option<Nbt>,
    /// Ticks of the last damage, the last attack and the last change of the held item.
    pub hurt_at: u64,
    pub attacked_at: u64,
    pub chosen_at: u64,
    pub hardcore: bool,
    /// First tick and end of the wait, by group of items.
    cooldowns: HashMap<String, (u64, u64)>,
    /// The player's own body, seen from outside.
    pub me: Entity,
    /// The menu of a spectator, while it is open.
    pub spectating: Option<Spectate>,
    name: String,
    pub players: HashMap<[u8; 16], Listed>,
    /// Both hands.
    pub raised: [Raised; 2],
    pub target_entity: Option<(i32, DVec3)>,
    /// 0 with the own eyes, 1 from behind, 2 from the front.
    pub camera: u8,
    pub hide_interface: bool,
    told: Told,
    /// Ticks in which a second jump starts to fly.
    fly_tap: u32,
    jumped: bool,
    attributes: HashMap<u16, frost_net::Attribute>,
    /// Strength and last tick, if there is one.
    potions: HashMap<u16, (i32, Option<u64>)>,
    /// Sprinting, sneaking and freelook go on without their keys.
    pub toggles: [bool; 3],
    /// Where the camera looks while the player looks elsewhere, and which camera it was before.
    pub freelook: Option<([f32; 2], u8)>,
    /// Chunks that came so far.
    pub chunks_received: u64,
    /// How much larger everything looks, one tick ago and now, and what the wheel did to it.
    pub zoom: [f32; 2],
    pub zoom_by: f32,
    /// By registry and name of the tag.
    pub(crate) tags: HashMap<String, HashMap<String, HashSet<i32>>>,
    pub things: Things,
    pub(crate) moving: Vec<Moving>,
    /// What is solid of them.
    pub(crate) solids: Vec<frost_world::Aabb>,
    /// Month and day.
    pub today: String,
    relit: HashSet<[i32; 3]>,
    /// Changed blocks whose light has to be worked out.
    unlit: Vec<[i32; 3]>,
    pub connection: Connection,
    pub map: ChunkMap,
    pub player: Player,
    pub spawn: Spawn,
    pub hints: RefCell<crate::hints::Hints>,
    /// Why the connection ended.
    pub closed: Option<Vec<Span>>,
    /// Chunks around the player are there, so it may move.
    pub ready: bool,
    pub view_distance: i32,
    /// How many chunks the server sends to each side.
    server_distance: i32,
    pub ways: crate::ways::Ways,
    pub counts: crate::statistics::Counts,
    /// Ticks of the server in a second, where it was told to go slower.
    pub tick_rate: f32,
    /// The server lets nothing move but players, apart from so many ticks.
    frozen: bool,
    steps: i32,
    /// The server to go to next.
    pub transfer: Option<(String, u16)>,
    colors: Rc<ColorMaps>,
    pub crowd: Crowd,
    /// News about resource packs of the server.
    pub packs: Vec<Event>,
    pub hotbars: crate::hotbars::Hotbars,
    /// Where Frost keeps its files.
    pub folder: std::path::PathBuf,
    /// What the server wants the player to agree to.
    pub rules: Option<String>,
    /// The entity through whose eyes a spectator sees.
    pub watched: Option<i32>,
    pub named: Rc<Named>,
    pub(crate) registries: HashMap<String, Vec<(String, Nbt)>>,
    /// Those of the server.
    commands: Commands,
    pub(crate) environment: Environment,
    pub weather: Weather,
    pub(crate) ride: Ride,
    /// Colours of each biome.
    pub biomes: Vec<Biome>,
    pub(crate) biome_attributes: Vec<HashMap<String, Vec4>>,
    /// Ticks of the clock that the dimension follows.
    pub clock: i64,
    /// When the server said last how old the world is, in ticks.
    ages: VecDeque<(Instant, i64)>,
    clock_id: Option<u16>,
}

impl Game {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        connection: Connection,
        look: &Arc<Look>,
        facts: Rc<Facts>,
        words: Rc<Words>,
        colors: Rc<ColorMaps>,
        settings: Settings,
    ) -> Self {
        let view_distance = settings.view_distance.into();
        let kind = facts.id("entity_type", "player").unwrap_or(0) as u16;
        let things = Things::new(&look.table, &look.models, &facts);
        Self {
            me: Entity::new(&facts, 0, [0; 16], kind, [0.0; 3], [0.0; 3], [0.0; 2], 0.0, 0),
            name: settings.player.clone(),
            words,
            ticks: 0,
            used: 0,
            screen: Screen::None,
            chat: Chat::default(),
            titles: Titles::default(),
            creative_tab: 0,
            death: None,
            hurt_at: 0,
            attacked_at: 0,
            chosen_at: 0,
            spectating: None,
            hardcore: false,
            cooldowns: HashMap::new(),
            players: HashMap::new(),
            raised: Default::default(),
            target_entity: None,
            camera: 0,
            hide_interface: false,
            look: Arc::clone(look),
            facts,
            surfaces: Surfaces::new(&look.table),
            inventory: Inventory::default(),
            guesses: Guesses::default(),
            digging: Digging::default(),
            target: None,
            using: false,
            particles: Particles::default(),
            orders: Vec::new(),
            heard: sounds::Body::default(),
            cracks: HashMap::new(),
            picked: Vec::new(),
            totem: None,
            board: Board::default(),
            maps: Maps::default(),
            border: Border::default(),
            head: Head::default(),
            settings,
            hurt_from: 0.0,
            sleep: 0,
            offers: None,
            stonecutter: Vec::new(),
            recipes: Default::default(),
            locked: false,
            trees: Default::default(),
            close_later: false,
            next_screen: None,
            guest_shows: false,
            shapes: Default::default(),
            links: Vec::new(),
            show_list: false,
            told: Told::default(),
            fly_tap: 0,
            jumped: false,
            attributes: HashMap::new(),
            potions: HashMap::new(),
            toggles: [false; 3],
            freelook: None,
            chunks_received: 0,
            zoom: [1.0; 2],
            zoom_by: 1.0,
            tags: HashMap::new(),
            things,
            moving: Vec::new(),
            solids: Vec::new(),
            today: sky::month_and_day(),
            relit: HashSet::new(),
            unlit: Vec::new(),
            connection,
            map: ChunkMap::default(),
            player: Player { health: 20.0, ..Player::default() },
            spawn: Spawn::default(),
            hints: RefCell::default(),
            closed: None,
            server_distance: view_distance,
            ways: Default::default(),
            counts: Default::default(),
            tick_rate: 20.0,
            frozen: false,
            steps: 0,
            transfer: None,
            ready: false,
            view_distance,
            colors,
            crowd: Crowd::default(),
            packs: Vec::new(),
            hotbars: Default::default(),
            folder: Default::default(),
            rules: None,
            watched: None,
            named: Rc::default(),
            registries: HashMap::new(),
            commands: Commands::default(),
            environment: Environment::default(),
            weather: Weather::default(),
            ride: Ride::default(),
            biomes: Vec::new(),
            biome_attributes: Vec::new(),
            clock: 6000,
            ages: VecDeque::new(),
            clock_id: None,
        }
    }

    /// Takes over changed settings.
    pub fn apply(&mut self, settings: Settings, terrain: &mut Terrain) {
        if settings.view_distance != self.settings.view_distance || settings.language != self.settings.language {
            self.send(&send::information(settings.view_distance, &settings.language));
        }
        self.settings = settings;
        self.see_far(terrain);
    }

    /// As far as the player wants and the server allows.
    fn see_far(&mut self, terrain: &mut Terrain) {
        let distance = i32::from(self.settings.view_distance).min(self.server_distance.max(2));
        if std::mem::replace(&mut self.view_distance, distance) != distance {
            self.draw_anew(terrain);
        }
    }

    /// Other pictures, models and words of the same blocks and items.
    pub fn dress(&mut self, look: &Arc<Look>, words: &Rc<Words>, colors: &Rc<ColorMaps>, terrain: &mut Terrain) {
        (self.look, self.words, self.colors) = (Arc::clone(look), Rc::clone(words), Rc::clone(colors));
        self.biomes = self.registry("worldgen/biome").iter().map(|(_, biome)| self.biome(biome)).collect();
        self.draw_anew(terrain);
    }

    fn draw_anew(&self, terrain: &mut Terrain) {
        let distance = self.view_distance;
        terrain.nether = self.nether(&self.spawn);
        terrain.reset(distance, self.spawn.min_section, self.spawn.section_count, self.biomes.clone());
        // Farther ones would take the places of those that are drawn. The server is about to take them back.
        let here = [self.player.body.position.x, self.player.body.position.z].map(|v| (v / 16.0).floor() as i32);
        for at in self.map.positions().filter(|at| (0..2).all(|i| (at[i] - here[i]).abs() <= distance + 1)) {
            terrain.chunk_loaded(at);
        }
    }

    pub fn send(&self, packet: &Writer) {
        self.connection.send(packet);
    }

    pub fn registry(&self, name: &str) -> &[(String, Nbt)] {
        self.registries.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn own_name(&self) -> &str {
        &self.name
    }

    pub fn held(&self) -> Option<&Item> {
        self.inventory.hotbar(self.player.slot)
    }

    pub fn tagged(&self, registry: &str, tag: &str, id: i32) -> bool {
        self.tags.get(registry).and_then(|t| t.get(local(tag))).is_some_and(|members| members.contains(&id))
    }

    pub fn attribute(&self, name: &str, default: f64) -> f64 {
        let id = self.facts.id("attribute", name).map(|id| id as u16);
        // Sprinting is decided here and sent back by the server a moment later. The physics count it themselves.
        id.and_then(|id| self.attributes.get(&id)).map_or(default, |a| a.value("minecraft:sprinting"))
    }

    /// Strength of a potion effect, starting with 1.
    pub fn effect(&self, name: &str) -> i32 {
        let id = self.facts.id("mob_effect", name).map(|id| id as u16);
        id.and_then(|id| self.potions.get(&id)).map_or(0, |p| p.0 + 1)
    }

    pub fn potion_names(&self) -> impl Iterator<Item = &str> {
        self.potions.keys().map(|id| self.facts.name("mob_effect", *id))
    }

    /// Name, strength starting with 0, and ticks left of each effect, those that end first at the top.
    pub fn lasting_effects(&self) -> Vec<(&str, i32, Option<u64>)> {
        let left = |end: &Option<u64>| end.map(|e| e.saturating_sub(self.ticks));
        let effects = self.potions.iter().map(|(id, (strength, end))| (self.facts.name("mob_effect", *id), *strength, left(end)));
        let mut effects: Vec<_> = effects.collect();
        effects.sort_by_key(|(name, _, left)| (left.unwrap_or(u64::MAX), *name));
        effects
    }

    /// How much of its waiting time an item has left, 0 to 1.
    pub fn waiting(&self, item: &Item) -> f32 {
        let kind = self.facts.component(item, "use_cooldown")["cooldown_group"].as_str();
        let group = local(kind.unwrap_or(&self.facts.item(item.id).name));
        self.cooldowns
            .get(group)
            .filter(|(_, end)| *end > self.ticks)
            .map_or(0.0, |(start, end)| (end - self.ticks) as f32 / (end - start) as f32)
    }

    /// How much of its strength a hit would have, 0 to 1.
    pub fn attack_strength(&self) -> f32 {
        let ticks = 20.0 / self.attribute("attack_speed", 4.0).max(0.01);
        (((self.ticks - self.attacked_at) as f64 + 0.5) / ticks).clamp(0.0, 1.0) as f32
    }

    /// Changes a block with its light. The pictures follow at the end of the tick or frame.
    pub(crate) fn set_block(&mut self, pos: [i32; 3], state: u16) {
        if let Some(old) = self.map.set_block(pos, state).filter(|&old| old != state) {
            self.things.changed(pos, self.look.table.state(state).block);
            if frost_world::light::differs(&self.look.table, old, state) {
                self.unlit.push(pos);
            }
            for corner in 0..8 {
                self.relit.insert(std::array::from_fn(|i| (pos[i] + (corner >> i & 1) * 2 - 1) >> 4));
            }
        }
    }

    fn show_changes(&mut self, terrain: &mut Terrain) {
        frost_world::light::update(&mut self.map, &self.look.table, &self.unlit, &mut self.relit);
        self.unlit.clear();
        self.relit.drain().for_each(|section| terrain.section_changed(section));
    }

    /// Takes in everything that has arrived.
    pub fn receive(&mut self, terrain: &mut Terrain) {
        loop {
            match self.connection.events.try_recv() {
                Ok(event) => self.handle(event, terrain),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // Without a word only after an error of Frost itself.
                    self.closed
                        .get_or_insert_with(|| plain("The connection has ended. Frost could not read what the server sent."));
                    break;
                }
            }
        }
        self.show_changes(terrain);
    }

    /// Of the server, or of a mod in Minecraft's client next to Frost.
    pub fn sound_or_particles(&mut self, event: Event) {
        match event {
            Event::Particles { kind, details, position, spread, speed, count } => {
                self.particle_cloud(kind, &details, position, spread, speed, count);
            }
            Event::Sound { id, name, source, at, volume, pitch, .. } => self.server_sound(id, name, source, at, [volume, pitch]),
            _ => {}
        }
    }

    fn handle(&mut self, event: Event, terrain: &mut Terrain) {
        match event {
            Event::Registry { id, entries } => {
                self.registries.insert(id.trim_start_matches("minecraft:").to_owned(), entries);
            }
            Event::Joined { entity_id, spawn, hardcore, view_distance } => {
                self.hardcore = hardcore;
                self.server_distance = view_distance;
                self.view_distance = i32::from(self.settings.view_distance).min(view_distance.max(2));
                (self.me.id, self.players) = (entity_id, HashMap::new());
                (self.player.entity_id, self.watched) = (entity_id, None);
                self.enter(spawn, terrain);
            }
            Event::Respawned(spawn) => {
                self.death = None;
                self.me.dying = 0;
                self.enter(spawn, terrain);
            }
            Event::Links(links) => self.links = crate::forms::links(links),
            Event::Dialog { shown, playing } => self.show_dialog(&shown, playing),
            Event::DialogOver if matches!(self.screen, Screen::Form(_)) => self.screen = Screen::None,
            Event::Rules(text) => self.rules = Some(text),
            Event::CameraEntity(id) => self.watched = Some(id).filter(|id| *id != self.player.entity_id),
            Event::Boss(id, change) => self.board.boss(id, change),
            Event::Objective(name, objective) => self.board.objective(name, objective),
            Event::Score(score) => self.board.score(score),
            Event::ScoreRemoved { owner, objective } => self.board.forget_score(&owner, objective.as_deref()),
            Event::ObjectiveShown { place, name } => self.board.show(place, name),
            Event::Team(name, change) => self.board.team(name, change),
            Event::ListTexts { header, footer } => self.board.list_texts(header, footer),
            Event::Map(change) => self.maps.change(change),
            Event::Offers(offers) => self.offers = Some(offers),
            Event::Stonecutter(recipes) => self.stonecutter = recipes,
            Event::Recipes { added, tell, replace } => {
                if tell && let Some(icon) = added.first().and_then(|k| k.recipe.result.item()) {
                    self.trees.new_recipes(icon.clone(), self.ticks);
                }
                self.recipes.add(added, replace);
            }
            Event::RecipesLost(ids) => self.recipes.forget(&ids),
            Event::RecipeBook(shown) => self.recipes.shown = shown,
            Event::RecipeShown(window, recipe) => self.recipes.ghost = Some((window, recipe)),
            Event::Advancements(change) => {
                if self.trees.change(change, self.ticks) {
                    self.chime("ui.toast.challenge_complete", 1.0);
                }
            }
            Event::BookOpened { off_hand } => self.open_book(off_hand),
            Event::SignOpened { pos, front } => self.edit_sign(pos, front),
            Event::Border(change) => self.border.change(change),
            Event::TitlesCleared { reset } => {
                let times = if reset { Titles::default().times } else { self.titles.times };
                self.titles = Titles { times, bar: std::mem::take(&mut self.titles.bar), ..Titles::default() };
            }
            Event::Commands(data) => {
                self.commands = Commands::read(&data, self.facts.names("command_argument_type")).unwrap_or_else(|e| {
                    eprintln!("the server's commands: {e:?}");
                    Commands::default()
                });
            }
            Event::Suggestions { id, start, length, texts } => {
                if let Screen::Chat(writing) = &mut self.screen {
                    writing.answer(id, start, length, texts);
                }
            }
            Event::Died(reason) => self.death = Some(reason),
            Event::Chat { text, overlay: true } => self.titles.bar = (self.words.spans(&text), self.ticks),
            Event::Chat { text, .. } => self.hear(&text),
            Event::Said { text, kind, name, target } => {
                let kind = kind.and_then(|k| self.registry("chat_type").get(usize::from(k))).and_then(|(_, k)| k.get("chat"));
                let part = |name_of: &Nbt| match name_of.str() {
                    Some("sender") => name.clone(),
                    Some("target") => target.clone().unwrap_or(Nbt::End),
                    _ => text.clone(),
                };
                let with = kind.and_then(|k| k.get("parameters")).map_or(&[][..], Nbt::list).iter().map(part).collect();
                let key = kind.and_then(|k| k.get("translation_key")).cloned();
                let line = key.map(|key| Nbt::Compound(vec![("translate".into(), key), ("with".into(), Nbt::List(with))]));
                let style = kind.and_then(|k| k.get("style")).cloned();
                let line = line.map(|line| match style {
                    // An empty parent carries the style.
                    Some(Nbt::Compound(mut style)) => {
                        style.extend([("text".into(), Nbt::String(String::new())), ("extra".into(), Nbt::List(vec![line]))]);
                        Nbt::Compound(style)
                    }
                    _ => line,
                });
                self.hear(&line.unwrap_or(text));
            }
            Event::Title(text) => (self.titles.title, self.titles.since) = (self.words.spans(&text), self.ticks),
            Event::Subtitle(text) => self.titles.subtitle = self.words.spans(&text),
            Event::TitleTimes(times) => self.titles.times = times,
            Event::Cooldown { group, ticks } => {
                self.cooldowns.insert(local(&group).to_owned(), (self.ticks, self.ticks + ticks.max(0) as u64));
            }
            Event::PlayersListed(players) => {
                for new in players {
                    let known = self.players.entry(new.uuid).or_default();
                    if new.name.is_some() {
                        (known.name, known.textures) = (new.name, new.textures);
                    }
                    known.uuid = new.uuid;
                    known.game_mode = new.game_mode.or(known.game_mode);
                    known.shown = new.shown.or(known.shown);
                    known.latency = new.latency.or(known.latency);
                    known.display_name = new.display_name.or(known.display_name.take());
                    if known.name.as_ref() == Some(&self.name) {
                        self.me.uuid = known.uuid;
                    }
                }
            }
            Event::PlayersUnlisted(players) => players.iter().for_each(|p| drop(self.players.remove(p))),
            Event::Chunk { pos, chunk, block_entities } => {
                self.map.insert(pos, *chunk);
                self.chunks_received += 1;
                self.things.forget_chunk(pos);
                for (pos, _, data) in block_entities {
                    self.tell_thing(pos, data);
                }
                terrain.chunk_loaded(pos);
            }
            Event::Biomes(chunks) => {
                for (pos, biomes) in chunks {
                    if let Some(chunk) = self.map.chunk_mut(pos) {
                        for (section, biomes) in chunk.sections.iter_mut().zip(biomes) {
                            Arc::make_mut(section).biomes = biomes;
                        }
                        terrain.chunk_loaded(pos);
                    }
                }
            }
            Event::ViewDistance(distance) => {
                self.server_distance = distance;
                self.see_far(terrain);
            }
            Event::WorldSpawn(dimension, pos) => self.ways.spawn = Some((dimension, pos)),
            Event::Waypoint(id, point) => self.ways.change(id, point),
            Event::Statistics(counts) => self.counts.add(counts),
            Event::LookAt { eyes, at } => {
                let p = &mut self.player;
                let from = p.body.position + DVec3::Y * if eyes { self.me.size[2] } else { 0.0 };
                let way = DVec3::from(at) - from;
                p.yaw = (-way.x).atan2(way.z).to_degrees() as f32;
                p.pitch = -way.y.atan2(way.x.hypot(way.z)).to_degrees() as f32;
            }
            // While all is frozen players still move as fast as always.
            Event::TickRate { rate, frozen } => {
                (self.tick_rate, self.frozen) = (if frozen { 20.0 } else { rate.clamp(1.0, 20.0) }, frozen);
            }
            Event::TickStep(ticks) => self.steps = ticks,
            Event::Completions(change, words) => self.chat.offer(change, words),
            Event::AdvancementTab(Some(tab)) => {
                if let Screen::Advancements(page) = &mut self.screen {
                    page.tab = tab;
                }
            }
            Event::Transfer(host, port) => self.transfer = Some((host, port)),
            Event::Light { pos, light } => {
                if let Some(chunk) = self.map.chunk_mut(pos) {
                    // Light reaches the corners of the neighbours' blocks.
                    for section in light.apply(chunk) {
                        let y = self.map.min_section + section as i32;
                        self.relit.extend((0..27).map(|i| [pos[0] + i % 3 - 1, y + i / 9 - 1, pos[1] + i / 3 % 3 - 1]));
                    }
                }
            }
            Event::ForgetChunk(pos) => {
                self.map.remove(pos);
                self.things.forget_chunk(pos);
                terrain.chunk_unloaded(pos);
            }
            Event::Blocks(blocks) => {
                for (pos, state) in blocks {
                    self.hear_placed(pos, state);
                    if !self.guesses.hears(pos, state) {
                        self.set_block(pos, state);
                    }
                }
            }
            Event::BlockEntity { pos, data, .. } => self.tell_thing(pos, data),
            Event::BlockAction { pos, action, value, .. } => {
                self.things.action(pos, action, value);
                self.piston(pos, action, value);
            }
            Event::Teleport { id, to } => {
                let p = &mut self.player;
                let (old, speed) = (p.body.position.to_array(), p.body.velocity.to_array());
                let (position, velocity, yaw, pitch) = to.apply(old, speed, p.yaw, p.pitch);
                p.place(position.into());
                (p.body.velocity, p.yaw, p.pitch) = (velocity.into(), yaw, pitch);
                self.told.position = position.into();
                self.send(&send::accept_teleport(id, position, yaw, pitch));
            }
            Event::Rotated { yaw, yaw_relative, pitch, pitch_relative } => {
                let p = &mut self.player;
                p.yaw = if yaw_relative { p.yaw + yaw } else { yaw };
                p.pitch = if pitch_relative { p.pitch + pitch } else { pitch }.clamp(-90.0, 90.0);
            }
            Event::Time { game_time, clocks } => {
                let now = Instant::now();
                // After a pause it starts anew.
                if self.ages.back().is_some_and(|(at, _)| now - *at > Duration::from_secs(3)) {
                    self.ages.clear();
                }
                self.ages.push_back((now, game_time));
                if self.ages.len() > 6 {
                    self.ages.pop_front();
                }
                if let Some(&(_, ticks)) = clocks.iter().find(|(id, _)| Some(*id) == self.clock_id) {
                    self.clock = ticks;
                }
            }
            Event::Game { event: 1, .. } => self.weather.rain = 1.0,
            Event::Game { event: 2, .. } => (self.weather.rain, self.weather.thunder) = (0.0, 0.0),
            Event::Game { event: 7, value } => self.weather.rain = value.clamp(0.0, 1.0),
            Event::Game { event: 8, value } => self.weather.thunder = value.clamp(0.0, 1.0),
            Event::Game { event: 3, value } => self.player.game_mode = value as u8,
            Event::Health { health, food, saturation } => {
                if health < self.player.health {
                    self.hurt_at = self.ticks;
                }
                (self.player.health, self.player.food, self.player.saturation) = (health, food, saturation);
            }
            Event::Experience { progress, level } => self.player.experience = (progress, level),
            Event::Abilities { flags, fly_speed, .. } => {
                self.player.flying = flags & 2 != 0;
                self.player.may_fly = flags & 4 != 0;
                self.player.fly_speed = fly_speed;
            }
            Event::HeldSlot(slot) => {
                self.player.slot = slot.clamp(0, 8) as usize;
                self.told.slot = self.player.slot;
            }
            Event::BlocksConfirmed(sequence) => {
                for (pos, state) in self.guesses.settle(sequence) {
                    self.set_block(pos, state);
                }
            }
            Event::Numbers(numbers) => {
                let (names, count) = self.facts.strangers(&numbers);
                if count > 0 {
                    let more = if count > names.len() { format!(" and {} more", count - names.len()) } else { String::new() };
                    let text = format!("This server has things of mods that Frost does not have: {}{more}.", names.join(", "));
                    self.closed = Some(plain(text));
                }
            }
            event @ (Event::Pack(_) | Event::PackOver(_)) => self.packs.push(event),
            Event::Tags(tags) => {
                for (registry, tags) in tags {
                    let tags = tags.into_iter().map(|(name, ids)| (local(&name).to_owned(), ids.into_iter().collect()));
                    self.tags.insert(local(&registry).to_owned(), tags.collect());
                }
            }
            Event::Container { id, state, items, carried } => {
                self.inventory.fill(id, state, items, carried);
                self.follow_lectern();
            }
            Event::ContainerSlot { id, state, slot, item } => self.inventory.set(id, state, slot, item),
            Event::ContainerValue { id, key, value } => {
                self.inventory.value(id, key, value);
                self.follow_lectern();
            }
            // The mod's own window opens there.
            Event::ContainerOpened { kind, .. } if self.guest_shows && self.facts.name("menu", kind).contains(':') => {}
            Event::ContainerOpened { id, kind, title } => {
                let window = crate::inventory::Window { id, kind, title: Some(title), ..Default::default() };
                self.inventory.open = Some(window);
                self.screen = Screen::Items(Drag::default());
            }
            Event::ContainerClosed => {
                if self.inventory.open.is_none() {
                    // It was a window of a mod. What has moved in it was not said in our numbers.
                    self.connection.send(&send::ask_for_inventory());
                }
                self.inventory.open = None;
                if matches!(&self.screen, Screen::Items(_) | Screen::Book(Book { lectern: true, .. })) {
                    self.screen = Screen::None;
                }
            }
            Event::Carried(item) => self.inventory.carried = item,
            Event::InventorySlot { slot, item } => self.inventory.set_own(slot, item),
            Event::Effect { entity, effect, amplifier, duration, .. } if entity == self.player.entity_id => {
                // A negative time is one without an end.
                let end = u64::try_from(duration).ok().map(|d| self.ticks + d);
                self.potions.insert(effect, (amplifier, end));
            }
            Event::EffectEnded { entity, effect } if entity == self.player.entity_id => {
                self.potions.remove(&effect);
            }
            Event::Entity(id, change) if id == self.player.entity_id => self.change_self(change),
            Event::EntityAdded { id, uuid, kind, position, velocity, look, head, data } => {
                let entity = Entity::new(&self.facts, id, uuid, kind, position, velocity, look, head, data);
                if entity.kind == "lightning_bolt" {
                    self.weather.flash = 3;
                    let at = entity.position;
                    self.noise("entity.lightning_bolt.thunder", at, "weather", 10000.0, 0.9);
                    self.noise("entity.lightning_bolt.impact", at, "weather", 2.0, 0.6);
                }
                self.crowd.all.insert(id, entity);
            }
            Event::Entity(id, Change::Riders(riders)) => self.seat_riders(id, riders),
            Event::VehicleMoved { position, look } => self.correct_vehicle(position, look),
            Event::MountOpened { id, columns, entity } => {
                let window = crate::inventory::Window { id, kind: -1, mount: Some((entity, columns)), ..Default::default() };
                self.inventory.open = Some(window);
                self.screen = Screen::Items(Drag::default());
            }
            Event::Entity(id, change) => {
                if let Change::Status(status) = change {
                    self.entity_status(id, status);
                }
                if let Some(entity) = self.crowd.all.get_mut(&id) {
                    let grows = matches!(change, Change::Attributes(_));
                    entity.change(change);
                    if grows && let Some(id) = self.facts.id("attribute", "scale") {
                        entity.resize(entity.attributes.get(&(id as u16)).map_or(1.0, |a| a.value("")));
                    }
                }
            }
            Event::EntitiesRemoved(ids) => {
                if self.me.vehicle.is_some_and(|id| ids.contains(&id)) {
                    self.get_off();
                }
                ids.iter().for_each(|id| drop(self.crowd.all.remove(id)));
            }
            Event::Particles { .. } | Event::Sound { .. } => self.sound_or_particles(event),
            Event::LevelEvent { kind, pos, data } => self.level_event(kind, pos, data),
            Event::Explosion { center, radius, blocks, particle, sound, debris, push } => {
                self.player.body.velocity += push.map_or(DVec3::ZERO, DVec3::from);
                let pitch = (1.0 + (self.particles.random() - self.particles.random()) * 0.2) * 0.7;
                if let Some((id, name)) = sound {
                    self.server_sound(id, name, 4, SoundPlace::At(center), [4.0, pitch]);
                }
                if let Some((kind, details)) = particle {
                    let name = self.facts.name("particle_type", kind).to_owned();
                    self.particle(&name, center.into(), Vec3::X, &details);
                }
                self.scatter(center.into(), radius, blocks, &debris);
            }
            Event::SoundStopped { source, name } => self.orders.push(Order::Stop { name, source }),
            Event::Cracks { by, pos, stage } if stage < 10 => {
                self.cracks.insert(by, (pos, stage, self.ticks));
            }
            Event::Cracks { by, .. } => drop(self.cracks.remove(&by)),
            Event::PickedUp { item, by } => {
                if let Some(entity) = self.crowd.all.get(&item) {
                    let (at, orb) = (entity.position, entity.kind == "experience_orb");
                    self.picked.push((entity.clone(), by, 0));
                    let wave = self.particles.random() - self.particles.random();
                    if orb {
                        self.noise("entity.experience_orb.pickup", at, "player", 0.1, wave * 0.35 + 0.9);
                    } else {
                        self.noise("entity.item.pickup", at, "player", 0.2, wave * 1.4 + 2.0);
                    }
                }
            }
            Event::Closed(Closed::Failed(reason)) => self.closed = Some(plain(reason)),
            Event::Closed(Closed::ByServer(text)) => {
                // Before the game starts it is JSON.
                let json = text.str().and_then(|t| serde_json::from_str(t).ok());
                self.closed = Some(self.words.spans(&json.map_or(text, |j| crate::servers::nbt(&j))));
            }
            _ => {}
        }
    }

    fn change_self(&mut self, change: Change) {
        match change {
            Change::Velocity(velocity) => self.player.body.velocity = velocity.into(),
            Change::Pushed(push) => self.player.body.velocity += DVec3::from(push),
            Change::Attributes(values) => self.attributes.extend(values.into_iter().map(|a| (a.id, a))),
            change => {
                match change {
                    Change::Status(status) => self.entity_status(self.player.entity_id, status),
                    Change::Hurt { yaw } => {
                        if yaw != 0.0 {
                            self.hurt_from = yaw;
                        }
                        let pitch = 1.0 + (self.particles.random() - self.particles.random()) * 0.2;
                        self.noise("entity.player.hurt", self.player.body.position, "player", 1.0, pitch);
                    }
                    _ => {}
                }
                let glided = self.me.flag(7);
                self.me.change(change);
                // The server has the last word about open wings.
                if self.me.flag(7) != glided {
                    self.player.body.gliding = !glided;
                }
            }
        }
    }

    fn tell_thing(&mut self, pos: [i32; 3], data: Nbt) {
        let block = self.look.table.state(self.map.block(pos).unwrap_or(0)).block;
        self.things.told(pos, block, data);
    }

    fn hear(&mut self, text: &Nbt) {
        let mut spans = self.words.spans(text);
        if self.settings.modules.has("chat", "time") {
            let [_, _, _, hour, minute, _] = crate::system::now();
            spans.insert(0, crate::text::colored(format!("[{hour:02}:{minute:02}] "), [130, 142, 150]).remove(0));
        }
        let refused = self.locked && crate::text::joined(&spans).contains(&self.words.say("command.context.here"));
        self.chat.add(self.ticks, spans);
        if refused {
            self.chat.add(self.ticks, crate::text::colored(frost_server::play::OFF.to_owned(), [138, 198, 255]));
        }
    }

    fn enter(&mut self, spawn: Spawn, terrain: &mut Terrain) {
        self.map = ChunkMap::new(spawn.min_section, spawn.section_count);
        self.map.has_sky = spawn.has_skylight;
        self.get_off();
        self.crowd.all.clear();
        self.things.clear();
        self.moving.clear();
        self.weather = Weather::default();
        self.guesses.settle(i32::MAX);
        self.inventory.open = None;
        if matches!(self.screen, Screen::Items(_) | Screen::Dead(_)) {
            self.screen = Screen::None;
        }
        self.player.body = Body::at(self.player.body.position);
        self.player.game_mode = spawn.game_mode;
        if self.player.health <= 0.0 {
            // Until the server says it.
            self.player.health = 20.0;
        }
        self.ready = false;
        let biomes: Vec<Biome> = self.registry("worldgen/biome").iter().map(|(_, biome)| self.biome(biome)).collect();
        self.biome_attributes = self.registry("worldgen/biome").iter().map(|(_, b)| sky::biome_attributes(b)).collect();
        self.named = Rc::new(Named::new(|name| self.registry(name)));
        self.biomes.clone_from(&biomes);
        terrain.nether = self.nether(&spawn);
        terrain.reset(self.view_distance, spawn.min_section, spawn.section_count, biomes);
        let dimension = self.registry("dimension_type").get(spawn.dimension_type).map_or(&Nbt::End, |(_, d)| d);
        let clock = dimension.get("default_clock").and_then(Nbt::str).unwrap_or_default();
        let clock_id = self.registry("world_clock").iter().position(|(id, _)| id == clock).map(|i| i as u16);
        // shortcut: takes every timeline of the dimension's clock. The exact list is a tag, which we do not read yet.
        let timelines = self.registry("timeline").iter().map(|(_, t)| t);
        let timelines = timelines.filter(|t| !clock.is_empty() && t.get("clock").and_then(Nbt::str) == Some(clock));
        self.environment = Environment::new(dimension, timelines);
        self.clock_id = clock_id;
        self.spawn = spawn;
        self.particles = Particles::default();
        self.border = Border::default();
        self.head = Head::default();
        self.cracks.clear();
        self.orders.push(Order::Stop { name: None, source: None });
    }

    /// Whether light comes from below too.
    fn nether(&self, spawn: &Spawn) -> bool {
        let dimension = self.registry("dimension_type").get(spawn.dimension_type);
        dimension.and_then(|(_, d)| d.get("cardinal_light")).and_then(Nbt::str) == Some("nether")
    }

    fn biome(&self, biome: &Nbt) -> Biome {
        let float = |key| biome.get(key).and_then(Nbt::float).unwrap_or(0.5) as f32;
        let effects = biome.get("effects").unwrap_or(&Nbt::End);
        let fixed = ["grass_color", "foliage_color", "dry_foliage_color", "water_color"];
        let fixed = fixed.map(|key| effects.get(key).and_then(sky::color));
        let modifier = effects.get("grass_color_modifier").and_then(Nbt::str).unwrap_or_default();
        self.colors.biome(float("temperature"), float("downfall"), fixed, modifier)
    }

    /// Where the player looks from, `partial` of the way from the last tick to this one.
    pub fn eyes(&self, partial: f32) -> DVec3 {
        if let Some(e) = self.seer() {
            return e.place(partial) + DVec3::Y * e.size[2];
        }
        let p = &self.player;
        let partial = f64::from(partial);
        let height = p.before.1 + (p.eye_height - p.before.1) * partial;
        p.before.0.lerp(p.body.position, partial) + DVec3::Y * height
    }

    /// One twentieth of a second of the game.
    pub fn tick(&mut self, controls: &Controls, terrain: &mut Terrain) {
        self.clock += 1;
        self.ticks += 1;
        let feet = self.player.body.position;
        self.player.before = (feet, self.player.eye_height);
        if !self.ready {
            // Servers send no chunks to somebody who joins dead, who has to respawn first.
            if self.player.health > 0.0 && self.map.chunk([feet.x, feet.z].map(|v| v.floor() as i32 >> 4)).is_none() {
                return;
            }
            self.ready = true;
            self.send(&send::loaded());
        }
        let world = World { map: &self.map, table: &self.look.table, surfaces: &self.surfaces, on_lava: false, moving: &[] };
        let still = self.frozen && self.steps <= 0;
        self.steps = (self.steps - 1).max(0);
        self.crowd.tick(&world, still);
        self.tick_things();
        self.tick_pistons();
        self.tick_weather();
        self.board.tick();
        self.border.tick();
        self.show_list = controls.list;
        let modules = &self.settings.modules;
        match (modules.on("freelook") && controls.freelook, self.freelook) {
            (true, None) => (self.freelook, self.camera) = (Some(([self.player.yaw, self.player.pitch], self.camera)), 1),
            (false, Some((_, before))) => (self.freelook, self.camera) = (None, before),
            _ => {}
        }
        self.zoom[0] = self.zoom[1];
        match modules.active("zoom", "strength").filter(|_| controls.zoom) {
            Some(strength) => self.zoom[1] = (strength * self.zoom_by).clamp(1.0, 40.0),
            None => (self.zoom[1], self.zoom_by) = (1.0, 1.0),
        }
        if modules.has("zoom", "smooth") {
            self.zoom[1] = self.zoom[0] + (self.zoom[1] - self.zoom[0]) * 0.6;
        } else {
            self.zoom[0] = self.zoom[1];
        }
        let world = World { map: &self.map, table: &self.look.table, surfaces: &self.surfaces, on_lava: false, moving: &[] };
        let p = &self.player;
        self.me.follow(p.body.position, [p.yaw, p.pitch], p.body.on_ground, &world);
        let own = &self.inventory.own.slots;
        let held = self.held().cloned();
        let off = own[crate::inventory::OFF_HAND].clone();
        // The window starts with the head, the equipment with the feet.
        self.me.equipment = [held, off, own[8].clone(), own[7].clone(), own[6].clone(), own[5].clone(), None, None];
        let strength = self.attack_strength().powi(3);
        let [main, other] = &mut self.raised;
        main.tick(self.me.equipment[0].as_ref(), strength);
        other.tick(self.me.equipment[1].as_ref(), 1.0);
        if self.player.health > 0.0 {
            self.choose_flying(controls);
            match self.me.vehicle {
                _ if self.seer().is_some() => self.tell(controls),
                Some(vehicle) => self.ride(vehicle, controls),
                None => self.walk(controls),
            }
            self.tick_spectating();
            let reach = self.attribute("block_interaction_range", 4.5);
            let (eyes, look) = (self.eyes(1.0), self.look());
            self.target = interact::aim(&self.map, &self.look.table, eyes, look, reach).filter(|_| !self.player.spectator());
            self.target_entity = self.aim_at_entity(eyes, look);
            if self.target_entity.is_some() {
                self.target = None;
            }
            if self.told.slot != self.player.slot {
                self.told.slot = self.player.slot;
                (self.chosen_at, self.attacked_at) = (self.ticks, self.ticks);
                self.send(&send::hold_slot(self.player.slot as i16));
            }
            if self.ride.rowing {
                self.stop_digging();
            } else if controls.attack_pressed && !self.using && self.target_entity.is_some() {
                self.attack();
            } else {
                self.dig(controls.attack && !self.using && self.target_entity.is_none(), controls.attack_pressed);
            }
            self.use_key(controls.use_item && !self.ride.rowing, controls.use_pressed && !self.ride.rowing);
            self.used = if self.using { self.used + 1 } else { 0 };
        } else {
            match &mut self.screen {
                Screen::Dead(ticks) => *ticks += 1,
                _ => self.screen = Screen::Dead(0),
            }
        }
        let asleep = self.asleep();
        self.sleep = if asleep { self.sleep + 1 } else { 0 };
        match &mut self.screen {
            Screen::None if asleep => self.screen = Screen::Bed,
            Screen::Bed if !asleep => self.screen = Screen::None,
            Screen::Items(drag) => {
                let mut extra = std::mem::take(&mut drag.extra);
                let mut book = std::mem::take(&mut drag.book);
                self.tick_extra(&mut extra);
                self.tick_recipes(&mut book);
                if let Screen::Items(drag) = &mut self.screen {
                    (drag.extra, drag.book) = (extra, book);
                }
            }
            _ => {}
        }
        self.tick_head();
        self.tick_particles();
        if !self.player.spectator() || self.ticks.is_multiple_of(2) {
            self.tick_surroundings();
        }
        self.tick_auras();
        self.tick_sounds();
        self.picked.retain_mut(|p| {
            p.2 += 1;
            p.2 < 3
        });
        // Somebody who stopped without a word is forgotten after a while.
        self.cracks.retain(|_, c| self.ticks - c.2 < 400);
        self.player.swing = self.player.swing.map(|t| t + 1).filter(|t| *t < 6);
        self.send(&send::tick_end());
        self.show_changes(terrain);
    }

    /// Two quick jumps start and end flying.
    fn choose_flying(&mut self, controls: &Controls) {
        let was = self.player.flying;
        self.fly_tap = self.fly_tap.saturating_sub(1);
        let pressed = controls.jump && !self.jumped;
        if pressed {
            self.open_wings();
        }
        if pressed && self.player.may_fly && self.me.vehicle.is_none() {
            if self.fly_tap > 0 {
                self.player.flying = !was;
                self.fly_tap = 0;
            } else {
                self.fly_tap = 7;
            }
        }
        self.jumped = controls.jump;
        self.player.flying |= self.player.spectator();
        self.player.flying &=
            self.player.may_fly && (!self.player.body.on_ground || self.player.spectator() || self.player.flying != was);
        if self.player.flying != was {
            self.send(&send::flying(self.player.flying));
        }
    }

    fn walk(&mut self, controls: &Controls) {
        let slowed = if self.using { 0.2 } else { 1.0 };
        let hungry = self.player.food <= 6 && !self.player.may_fly;
        let input = Input {
            forward: controls.forward * slowed,
            left: controls.left * slowed,
            jump: controls.jump,
            sneak: controls.sneak,
            sprint: controls.sprint && !hungry && !self.using,
            yaw: self.player.yaw,
            pitch: self.player.pitch,
        };
        let falls_slowly = self.effect("slow_falling") > 0 && self.player.body.velocity.y <= 0.0;
        let gravity = self.attribute("gravity", 0.08);
        let abilities = Abilities {
            walk_speed: self.attribute("movement_speed", 0.1),
            fly_speed: self.player.fly_speed.into(),
            flying: self.player.flying,
            spectator: self.player.spectator(),
            jump: self.attribute("jump_strength", 0.42) + 0.1 * f64::from(self.effect("jump_boost")),
            gravity: if falls_slowly { gravity.min(0.01) } else { gravity },
            step_height: self.attribute("step_height", 0.6),
            air_speed: 0.02,
            sneak_speed: self.attribute("sneaking_speed", 0.3).clamp(0.0, 1.0),
            wade: self.attribute("water_movement_efficiency", 0.0).clamp(0.0, 1.0),
            stride: self.attribute("movement_efficiency", 0.0).clamp(0.0, 1.0),
            dolphin: self.effect("dolphins_grace") > 0,
            levitation: Some(self.effect("levitation")).filter(|l| *l > 0).map(|l| 0.05 * f64::from(l)),
        };
        let world = World { map: &self.map, table: &self.look.table, surfaces: &self.surfaces, on_lava: false, moving: &[] };
        let world = World { moving: &self.solids, ..world };
        let rocket = self.has_rocket();
        let scale = self.attribute("scale", 1.0);
        self.me.resize(scale);
        let p = &mut self.player;
        p.body.grown = scale - 1.0;
        p.body.rocket = rocket;
        // Beyond the loaded chunks there is nothing to stand on.
        let ahead = p.body.position + p.body.velocity;
        if world.map.chunk([ahead.x, ahead.z].map(|v| v.floor() as i32 >> 4)).is_some() {
            p.body.tick(&world, &input, &abilities);
            let [x, z] = self.border.hold(p.before.0, &mut p.body.position, 0.3);
            if x {
                p.body.velocity.x = 0.0;
            }
            if z {
                p.body.velocity.z = 0.0;
            }
        }
        p.eye_height += (p.body.eyes() - p.eye_height) * 0.5;
        self.tell(controls);
    }

    /// Sends what has changed about the player's keys and place.
    pub(crate) fn tell(&mut self, controls: &Controls) {
        let p = &self.player;
        let keys = [
            controls.forward > 0.0,
            controls.forward < 0.0,
            controls.left > 0.0,
            controls.left < 0.0,
            controls.jump,
            controls.sneak,
            controls.sprint,
        ];
        let keys = keys.iter().rev().fold(0, |bits, &key| bits << 1 | u8::from(key));
        let (position, look) = (p.body.position, [p.yaw, p.pitch]);
        let flags = (u8::from(p.body.on_ground) * send::ON_GROUND) | (u8::from(p.body.against_wall) * send::AGAINST_WALL);
        let (sprinting, entity) = (p.body.sprinting, p.entity_id);
        if keys != self.told.keys {
            self.told.keys = keys;
            self.send(&send::input(keys));
        }
        if sprinting != self.told.sprinting {
            self.told.sprinting = sprinting;
            self.send(&send::sprinting(entity, sprinting));
        }
        // The server moves the player along with the one who is watched.
        if self.seer().is_some() {
            return;
        }
        self.told.quiet += 1;
        // On a vehicle only the place of that counts.
        let far = position.distance_squared(self.told.position) > 4e-8 || self.told.quiet >= 20;
        let moved = far && self.me.vehicle.is_none();
        let turned = look != self.told.look;
        if moved || turned || flags != self.told.flags {
            self.send(&send::moved(moved.then(|| position.to_array()), turned.then_some(look), flags));
        }
        if moved {
            (self.told.position, self.told.quiet) = (position, 0);
        }
        (self.told.look, self.told.flags) = (look, flags);
    }

    pub fn seer(&self) -> Option<&Entity> {
        self.crowd.all.get(&self.watched?)
    }

    /// Yaw and pitch of whoever sees.
    /// Ticks that the server does in a second, by what it has said in the last ones.
    pub fn pace(&self) -> Option<f32> {
        let (first, last) = (self.ages.front()?, self.ages.back()?);
        let seconds = (last.0 - first.0).as_secs_f32();
        (seconds > 0.5).then(|| (last.1 - first.1) as f32 / seconds)
    }

    pub fn turned(&self, partial: f32) -> [f32; 2] {
        match self.seer() {
            Some(e) => [e.head, e.pitch].map(|angle| crate::entities::between(angle, partial)),
            None => [self.player.yaw, self.player.pitch],
        }
    }

    /// The direction the player looks in.
    pub fn look(&self) -> Vec3 {
        toward(self.turned(1.0))
    }
}

/// The direction of a yaw and a pitch in degrees.
pub fn toward(turned: [f32; 2]) -> Vec3 {
    let [yaw, pitch] = turned.map(f32::to_radians);
    Vec3::new(-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos())
}

impl Game {
    /// Where an entity or the player is.
    pub fn place_of(&self, id: i32, partial: f32) -> Option<DVec3> {
        if id == self.player.entity_id {
            return Some(self.player.before.0.lerp(self.player.body.position, partial.into()));
        }
        self.crowd.all.get(&id).map(|e| e.place(partial))
    }

    /// Chat, or a command with a slash.
    pub fn say(&self, text: &str) {
        let now = crate::system::now_ms();
        match text.strip_prefix('/') {
            Some(command) => self.connection.command(command, &self.commands, now),
            None => self.connection.say(text, now),
        }
    }

    /// The outline of the block that the player looks at, and its cracks.
    pub fn show_target(&self, eyes: DVec3, scene: &mut frost_render::Scene) {
        let Some(target) = self.target else { return };
        let state = self.map.block(target.block).unwrap_or(0);
        let modules = &self.settings.modules;
        let (color, width) = match modules.active("outline", "strength") {
            Some(strength) => {
                let [r, g, b] = modules.color("outline");
                ([r, g, b, (strength * 255.0) as u8], 0.004 * modules.value("outline", "width"))
            }
            None => ([0, 0, 0, 102], 0.004),
        };
        let origin = (glam::IVec3::from(target.block).as_dvec3() - eyes).as_vec3();
        for [from, to] in interact::edges(self.look.table.outline(state)) {
            scene.translucent.line((origin + from) * 0.998, (origin + to) * 0.998, width, color);
        }
    }

    pub fn describe(&self) -> String {
        let p = &self.player;
        let block = |t: Target| {
            let state = self.map.block(t.block).unwrap_or(0);
            format!("{:?} {} light {:?}", t.block, self.look.table.block(state).name, self.map.light(t.block))
        };
        format!(
            "at {:.3} ground {} pose {:?} water {} | holds {:?} | looks at {:?} | health {} food {} | heard {:?}",
            p.body.position,
            p.body.on_ground,
            p.body.pose,
            p.body.in_water,
            self.held().map(|i| (self.facts.item(i.id).name.as_str(), i.count)),
            self.target.map(block),
            p.health,
            p.food,
            self.chat.lines.last().map(|l| crate::text::joined(&l.1)),
        )
    }
}
