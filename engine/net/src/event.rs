//! What the server tells the client.

use crate::{advancement, board, recipe};
use frost_world::{Blocks, Chunk};

use crate::buf::{Reader, Result};
use crate::chunk::LightUpdate;
use crate::item::{self, Data, Item};
use crate::nbt::Nbt;
use crate::version::{V26_3, V26_4, before};

/// The world a player enters, on joining and when changing dimension.
/// The world's border: where it is and how it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Border {
    Center([f64; 2]),
    /// From one width to another in some ticks.
    Moves {
        from: f64,
        to: f64,
        ticks: i64,
    },
    Size(f64),
    WarningTime(i32),
    WarningBlocks(i32),
    All {
        center: [f64; 2],
        from: f64,
        to: f64,
        ticks: i64,
        blocks: i32,
        time: i32,
    },
}

pub type Debris = ((u16, Nbt), [f32; 2], i32);

#[derive(Clone, Debug, Default)]
pub struct Spawn {
    /// Network id in the `dimension_type` registry.
    pub dimension_type: usize,
    pub dimension: String,
    pub game_mode: u8,
    pub sea_level: i32,
    pub min_section: i32,
    pub section_count: usize,
    pub has_skylight: bool,
    /// Where the player died last, with its dimension.
    pub death: Option<(String, [i32; 3])>,
}

/// Something that the bar with directions shows.
#[derive(Clone, Debug)]
pub struct Waypoint {
    pub style: String,
    pub color: Option<[u8; 3]>,
    pub place: WayPlace,
}

/// The farther, the less the server says.
#[derive(Clone, Copy, Debug)]
pub enum WayPlace {
    Unknown,
    At([i32; 3]),
    Chunk([i32; 2]),
    /// Radians.
    Angle(f32),
}

/// Which parts of a [`Move`] are added to the present value.
#[derive(Clone, Copy, Debug)]
pub struct Relative(pub i32);

#[derive(Clone, Copy, Debug)]
pub struct Move {
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub relative: Relative,
}

impl Relative {
    fn add(self, bit: u32, base: f64, change: f64) -> f64 {
        if self.0 >> bit & 1 != 0 { base + change } else { change }
    }
}

impl Move {
    fn read(r: &mut Reader) -> Result<Self> {
        Ok(Self { position: r.vec3()?, velocity: r.vec3()?, yaw: r.f32()?, pitch: r.f32()?, relative: Relative(r.i32()?) })
    }

    /// Position, velocity, yaw and pitch after the move.
    pub fn apply(&self, position: [f64; 3], velocity: [f64; 3], yaw: f32, pitch: f32) -> ([f64; 3], [f64; 3], f32, f32) {
        let r = self.relative;
        let new_yaw = r.add(3, yaw.into(), self.yaw.into()) as f32;
        let new_pitch = (r.add(4, pitch.into(), self.pitch.into()) as f32).clamp(-90.0, 90.0);
        let mut old = velocity;
        if r.0 >> 8 & 1 != 0 {
            // The present velocity turns with the view.
            let (s, c) = f64::from(pitch - new_pitch).to_radians().sin_cos();
            old = [old[0], old[1] * c + old[2] * s, old[2] * c - old[1] * s];
            let (s, c) = f64::from(yaw - new_yaw).to_radians().sin_cos();
            old = [old[0] * c + old[2] * s, old[1], old[2] * c - old[0] * s];
        }
        (
            std::array::from_fn(|i| r.add(i as u32, position[i], self.position[i])),
            std::array::from_fn(|i| r.add(i as u32 + 5, old[i], self.velocity[i])),
            new_yaw,
            new_pitch,
        )
    }
}

/// Something about an entity that is already known.
#[derive(Clone, Debug)]
pub enum Change {
    /// Added to the present position.
    Moved {
        by: [f64; 3],
        look: Option<[f32; 2]>,
        on_ground: bool,
    },
    Placed {
        position: [f64; 3],
        look: [f32; 2],
        head: f32,
        on_ground: bool,
    },
    Teleported {
        to: Move,
        on_ground: bool,
    },
    Looks {
        look: [f32; 2],
        on_ground: bool,
    },
    Head(f32),
    Velocity([f64; 3]),
    /// Added to the present velocity.
    Pushed([f64; 3]),
    Data(Vec<(u8, Data)>),
    /// Slot (main hand, off hand, feet, legs, chest, head, body, saddle) and item.
    Equipment(Vec<(u8, Option<Item>)>),
    /// Swings the main or the other hand.
    Swing {
        off_hand: bool,
    },
    Hurt {
        yaw: f32,
    },
    /// By the protocol's numbers: 3 dies, for example.
    Status(u8),
    Riders(Vec<i32>),
    /// Who leads it, if anyone.
    Led(Option<i32>),
    Attributes(Vec<Attribute>),
}

#[derive(Clone, Debug)]
pub struct Attribute {
    /// In the `attribute` registry.
    pub id: u16,
    pub base: f64,
    /// Name, amount and operation: 0 adds, 1 adds a part of the base, 2 multiplies.
    pub modifiers: Vec<(String, f64, u8)>,
}

impl Attribute {
    /// The value without the modifiers that `skip` names.
    pub fn value(&self, skip: &str) -> f64 {
        let of = |kind: u8| self.modifiers.iter().filter(move |m| m.2 == kind && m.0 != skip).map(|m| m.1);
        let base = self.base + of(0).sum::<f64>();
        of(2).fold(base * (1.0 + of(1).sum::<f64>()), |value, m| value * (1.0 + m))
    }
}

/// One line of the player list. Only what has changed is there.
#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub uuid: [u8; 16],
    pub name: Option<String>,
    /// Holds the skin's address.
    pub textures: Option<String>,
    pub game_mode: Option<i32>,
    pub shown: Option<bool>,
    pub latency: Option<i32>,
    pub display_name: Option<Nbt>,
}

/// Registry of the tags, and name and members of each.
pub type Tags = Vec<(String, Vec<(String, Vec<i32>)>)>;

#[derive(Debug)]
pub enum Event {
    Tags(Tags),
    /// The numbers that blocks, items and others have on a server with mods.
    Numbers(crate::Numbers),
    Pack(crate::PackOffer),
    /// The client shall stop using this pack, or all of the server's.
    PackOver(Option<[u8; 16]>),
    EntityAdded {
        id: i32,
        uuid: [u8; 16],
        kind: u16,
        position: [f64; 3],
        velocity: [f64; 3],
        look: [f32; 2],
        head: f32,
        data: i32,
    },
    Entity(i32, Change),
    EntitiesRemoved(Vec<i32>),
    /// An item or arrow flies to the entity that picked it up.
    PickedUp {
        item: i32,
        by: i32,
    },
    PlayersListed(Vec<Listed>),
    PlayersUnlisted(Vec<[u8; 16]>),
    /// Window 0 is the player's own inventory.
    Container {
        id: i32,
        state: i32,
        items: Vec<Option<Item>>,
        carried: Option<Item>,
    },
    ContainerSlot {
        id: i32,
        state: i32,
        slot: i16,
        item: Option<Item>,
    },
    ContainerValue {
        id: i32,
        key: i16,
        value: i16,
    },
    ContainerOpened {
        id: i32,
        kind: i32,
        title: Nbt,
    },
    ContainerClosed,
    Carried(Option<Item>),
    /// Slot of the player's inventory by its own numbers: 0 to 8 are the hotbar.
    InventorySlot {
        slot: i32,
        item: Option<Item>,
    },
    /// Cracks from another player's digging. 0 to 9, anything else ends it.
    Cracks {
        by: i32,
        pos: [i32; 3],
        stage: u8,
    },
    /// Pistons, chests, note blocks.
    BlockAction {
        pos: [i32; 3],
        action: u8,
        value: u8,
        block: u16,
    },
    Sound {
        id: Option<u16>,
        name: Option<String>,
        source: u8,
        at: SoundPlace,
        volume: f32,
        pitch: f32,
        seed: i64,
    },
    SoundStopped {
        source: Option<u8>,
        name: Option<String>,
    },
    /// Particles and sounds of a kind of event, by the protocol's numbers.
    LevelEvent {
        kind: i32,
        pos: [i32; 3],
        data: i32,
    },
    Particles {
        kind: u16,
        details: Nbt,
        position: [f64; 3],
        spread: [f32; 3],
        speed: [f32; 3],
        count: i32,
    },
    Explosion {
        center: [f64; 3],
        radius: f32,
        /// How many blocks it broke.
        blocks: i32,
        particle: Option<(u16, Nbt)>,
        sound: Option<(Option<u16>, Option<String>)>,
        /// Particles where blocks were, with their size and speed and how often each comes.
        debris: Vec<Debris>,
        /// Speed that the player gets from it. Newer servers say it apart from this.
        push: Option<[f64; 3]>,
    },
    /// A boss bar by its id.
    Boss([u8; 16], board::Boss),
    Objective(String, Option<board::Objective>),
    Score(board::Score),
    /// Without the name of an objective all scores of the owner end.
    ScoreRemoved {
        owner: String,
        objective: Option<String>,
    },
    /// Shows an objective at a place: 0 the player list, 1 the side, 2 below names, from 3 the side for one team colour.
    ObjectiveShown {
        place: i32,
        name: String,
    },
    Team(String, board::Team),
    /// Above and below the player list.
    ListTexts {
        header: Nbt,
        footer: Nbt,
    },
    Map(board::MapChange),
    Offers(board::Offers),
    /// What a stonecutter makes: from which items, and what.
    Stonecutter(Vec<(recipe::Items, recipe::Shown)>),
    Advancements(advancement::Advancements),
    /// Recipes that the player has found. `replace` forgets those before.
    Recipes {
        added: Vec<recipe::Known>,
        tell: bool,
        replace: bool,
    },
    RecipesLost(Vec<i32>),
    /// For crafting, furnaces, blast furnaces and smokers: whether the book is open and shows only what can be made.
    RecipeBook([[bool; 2]; 4]),
    /// The server cannot fill the container with this recipe, so it is only shown there.
    RecipeShown(i32, recipe::Recipe),
    /// `reset` also forgets how long titles stay.
    TitlesCleared {
        reset: bool,
    },
    BookOpened {
        off_hand: bool,
    },
    SignOpened {
        pos: [i32; 3],
        front: bool,
    },
    /// For [`crate::Commands::read`].
    Commands(Vec<u8>),
    /// Answer to [`crate::send::suggest`]: what fits from `start` for `length` letters.
    Suggestions {
        id: i32,
        start: i32,
        length: i32,
        texts: Vec<String>,
    },
    /// A page to show: its number in the registry or all about it. `playing` once the game has begun.
    Dialog {
        shown: Nbt,
        playing: bool,
    },
    DialogOver,
    /// Addresses that belong to the server. The names of usual ones are only numbers.
    Links(Vec<(Nbt, String)>),
    /// What the server wants from its players. It waits for [`crate::send::accept_rules`].
    Rules(String),
    /// The world is seen through the eyes of this entity.
    CameraEntity(i32),
    MountOpened {
        id: i32,
        columns: i32,
        entity: i32,
    },
    /// The server puts the vehicle that the player steers somewhere else.
    VehicleMoved {
        position: [f64; 3],
        look: [f32; 2],
    },
    Border(Border),
    Died(Nbt),
    Title(Nbt),
    Subtitle(Nbt),
    /// Ticks to appear, to stay and to go.
    TitleTimes([i32; 3]),
    Effect {
        entity: i32,
        effect: u16,
        amplifier: i32,
        duration: i32,
        flags: u8,
    },
    EffectEnded {
        entity: i32,
        effect: u16,
    },
    Cooldown {
        group: String,
        ticks: i32,
    },
    /// Data the server defines itself, such as biomes. In the order of the network ids.
    Registry {
        id: String,
        entries: Vec<(String, Nbt)>,
    },
    /// Joined the game. Everything known about a previous world is gone.
    Joined {
        entity_id: i32,
        hardcore: bool,
        view_distance: i32,
        spawn: Spawn,
    },
    Respawned(Spawn),
    Chunk {
        pos: [i32; 2],
        chunk: Box<Chunk>,
        block_entities: Vec<([i32; 3], u16, Nbt)>,
    },
    Light {
        pos: [i32; 2],
        light: LightUpdate,
    },
    ForgetChunk([i32; 2]),
    /// By chunk and section.
    Biomes(Vec<([i32; 2], Vec<Blocks>)>),
    /// How many chunks the server sends to each side.
    ViewDistance(i32),
    /// Where compasses point, with its dimension.
    WorldSpawn(String, [i32; 3]),
    /// `None` ends it. The id is that of an entity or a name.
    Waypoint(Vec<u8>, Option<Waypoint>),
    /// Kind, thing and count.
    Statistics(Vec<[i32; 3]>),
    LookAt {
        /// From the eyes, not from the feet.
        eyes: bool,
        at: [f64; 3],
    },
    TickRate {
        rate: f32,
        frozen: bool,
    },
    /// So many ticks pass although all is frozen.
    TickStep(i32),
    /// Words that players may complete in the chat: 0 adds them, 1 takes them away, 2 replaces all.
    Completions(i32, Vec<String>),
    AdvancementTab(Option<String>),
    /// The server sends the player to another one.
    Transfer(String, u16),
    Blocks(Vec<([i32; 3], u16)>),
    BlockEntity {
        pos: [i32; 3],
        kind: u16,
        data: Nbt,
    },
    /// The server has handled our block changes up to this number.
    BlocksConfirmed(i32),
    ViewCenter([i32; 2]),
    /// Has to be answered with [`crate::send::accept_teleport`].
    Teleport {
        id: i32,
        to: Move,
    },
    Rotated {
        yaw: f32,
        yaw_relative: bool,
        pitch: f32,
        pitch_relative: bool,
    },
    Time {
        game_time: i64,
        clocks: Vec<(u16, i64)>,
    },
    /// Rain, game mode and other changes, by the protocol's numbers.
    Game {
        event: u8,
        value: f32,
    },
    Health {
        health: f32,
        food: i32,
        saturation: f32,
    },
    Experience {
        progress: f32,
        level: i32,
    },
    Abilities {
        flags: u8,
        fly_speed: f32,
        walk_speed: f32,
    },
    HeldSlot(i32),
    Chat {
        text: Nbt,
        overlay: bool,
    },
    /// Something that a player said. The kind is in the `chat_type` registry and says how the parts are put together.
    Said {
        text: Nbt,
        kind: Option<u16>,
        name: Nbt,
        target: Option<Nbt>,
    },
    /// The connection is over. Nothing follows.
    Closed(Closed),
}

#[derive(Debug)]
pub enum Closed {
    ByServer(Nbt),
    Failed(String),
}

#[derive(Clone, Copy, Debug)]
pub enum SoundPlace {
    At([f64; 3]),
    Entity(i32),
}

/// `None` for packets that Frost does not use yet.
pub(crate) fn read(id: i32, r: &mut Reader, spawn: &Spawn, dimensions: &[(String, Nbt)], biomes: usize) -> Result<Option<Event>> {
    let xz = |r: &mut Reader| -> Result<[i32; 2]> { Ok([r.i32()?, r.i32()?]) };
    let id16 = |r: &mut Reader| -> Result<u16> { Ok(u16::try_from(r.var()?).map_err(|_| "id out of range")?) };
    let look = |r: &mut Reader| -> Result<[f32; 2]> {
        let (yaw, pitch) = (r.angle()?, r.angle()?);
        Ok([yaw, pitch])
    };
    let small = |r: &mut Reader| -> Result<[f64; 3]> { Ok([r.i16()?, r.i16()?, r.i16()?].map(|v| f64::from(v) / 4096.0)) };
    let uuid = |r: &mut Reader| -> Result<[u8; 16]> { Ok(r.take(16)?.try_into().unwrap_or_default()) };
    Ok(Some(match id {
        1 => {
            let (id, uuid, kind) = (r.var()?, uuid(r)?, id16(r)?);
            let (position, velocity) = (r.vec3()?, r.packed_vec3()?);
            let (pitch, yaw) = (r.angle()?, r.angle()?);
            Event::EntityAdded { id, uuid, kind, position, velocity, look: [yaw, pitch], head: r.angle()?, data: r.var()? }
        }
        2 => Event::Entity(r.var()?, Change::Pushed(r.packed_vec3()?)),
        3 => {
            let id = r.var()?;
            match r.u8()? {
                action @ (0 | 3) => Event::Entity(id, Change::Swing { off_hand: action == 3 }),
                _ => return Ok(None),
            }
        }
        6 => Event::Cracks { by: r.var()?, pos: r.block_pos()?, stage: r.u8()? },
        8 => Event::BlockAction { pos: r.block_pos()?, action: r.u8()?, value: r.u8()?, block: id16(r)? },
        10 => Event::Boss(uuid(r)?, board::boss(r)?),
        15 => Event::TitlesCleared { reset: r.bool()? },
        16 => {
            let (id, start, length) = (r.var()?, r.var()?, r.var()?);
            let texts = r.list(|r| {
                let text = r.string()?;
                r.option(Reader::nbt)?;
                Ok(text)
            })?;
            Event::Suggestions { id, start, length, texts }
        }
        17 => Event::Commands(std::mem::take(&mut r.data).to_vec()),
        43 => Event::MountOpened { id: r.var()?, columns: r.var()?, entity: r.i32()? },
        59 => Event::VehicleMoved { position: r.vec3()?, look: [r.f32()?, r.f32()?] },
        45 => {
            let (center, from, to, ticks) = ([r.f64()?, r.f64()?], r.f64()?, r.f64()?, r.var_long()?);
            r.var()?; // How far it could ever reach.
            Event::Border(Border::All { center, from, to, ticks, blocks: r.var()?, time: r.var()? })
        }
        53 => Event::Map(board::map(r)?),
        54 => Event::Offers(board::offers(r)?),
        60 => Event::BookOpened { off_hand: r.var()? == 1 },
        62 => Event::SignOpened { pos: r.block_pos()?, front: r.bool()? },
        81 => Event::ScoreRemoved { owner: r.string()?, objective: r.option(Reader::string)? },
        91 => Event::Border(Border::Center([r.f64()?, r.f64()?])),
        92 => Event::Border(Border::Moves { from: r.f64()?, to: r.f64()?, ticks: r.var_long()? }),
        93 => Event::Border(Border::Size(r.f64()?)),
        94 => Event::Border(Border::WarningTime(r.var()?)),
        95 => Event::Border(Border::WarningBlocks(r.var()?)),
        96 => Event::CameraEntity(r.var()?),
        141 => links(r)?,
        143 => Event::DialogOver,
        144 => Event::Dialog { shown: if let id @ 1.. = r.var()? { Nbt::Int((id - 1).into()) } else { r.nbt()? }, playing: true },
        101 => Event::ObjectiveShown { place: r.var()?, name: r.string()? },
        109 => {
            let (name, objective) = board::objective(r)?;
            Event::Objective(name, objective)
        }
        112 => Event::Team(r.string()?, board::team(r)?),
        113 => Event::Score(board::score(r)?),
        137 => Event::Stonecutter(recipe::stonecutter(r)?),
        65 => Event::RecipeShown(r.var()?, recipe::Recipe::read(r)?),
        76 => {
            let (added, tell) = recipe::known(r)?;
            Event::Recipes { added, tell, replace: r.bool()? }
        }
        77 => Event::RecipesLost(r.list(Reader::var)?),
        78 => {
            let mut book = [[false; 2]; 4];
            for shown in book.iter_mut().flatten() {
                *shown = r.bool()?;
            }
            Event::RecipeBook(book)
        }
        134 => Event::Advancements(advancement::read(r)?),
        126 => Event::ListTexts { header: r.nbt()?, footer: r.nbt()? },
        18 => Event::ContainerClosed,
        19 => Event::Container { id: r.var()?, state: r.var()?, items: r.list(Item::read)?, carried: Item::read(r)? },
        20 => Event::ContainerValue { id: r.var()?, key: r.i16()?, value: r.i16()? },
        21 => Event::ContainerSlot { id: r.var()?, state: r.var()?, slot: r.i16()?, item: Item::read(r)? },
        23 => Event::Cooldown { group: r.string()?, ticks: r.var()? },
        35 => Event::Entity(r.i32()?, Change::Status(r.u8()?)),
        36 => {
            let id = r.var()?;
            if before(V26_3) {
                let (position, _speed) = (r.vec3()?, r.vec3()?);
                let (yaw, pitch) = (r.f32()?, r.f32()?);
                // The head comes with its own packet.
                let to = Move { position, velocity: [0.0; 3], yaw, pitch, relative: Relative(0) };
                return Ok(Some(Event::Entity(id, Change::Teleported { to, on_ground: r.bool()? })));
            }
            let position = if r.var()? == 0 {
                r.vec3()?
            } else {
                // shortcut: a path of several steps goes straight to its end.
                let steps = r.list(|r| Ok((r.vec3()?, r.var()?)))?;
                if !before(V26_4) {
                    r.bool()?;
                }
                steps.last().ok_or("a path without steps")?.0
            };
            let (yaw, pitch) = (r.f32()?, r.f32()?);
            Event::Entity(
                id,
                Change::Placed {
                    position,
                    look: [yaw, pitch],
                    head: if before(V26_4) { yaw } else { r.f32()? },
                    on_ground: r.bool()?,
                },
            )
        }
        37 => {
            let center = r.vec3()?;
            let radius = r.f32()?;
            let blocks = r.i32()?;
            let mut push = None;
            let (particle, sound) = if before(V26_4) {
                push = r.option(Reader::vec3)?;
                (Some(item::particle(r)?), Some(item::sound(r)?))
            } else {
                (r.option(item::particle)?, r.option(item::sound)?)
            };
            let debris = r.list(|r| Ok((item::particle(r)?, [r.f32()?, r.f32()?], r.var()?)))?;
            // Only 26.3 says apart whether it is heard.
            let silent = before(V26_4) && !before(V26_3) && !r.bool()?;
            let sound = sound.filter(|_| !silent);
            Event::Explosion { center, radius, blocks, particle, sound, debris, push }
        }
        26 => Event::Entity(r.var()?, Change::Hurt { yaw: 0.0 }),
        44 => Event::Entity(r.var()?, Change::Hurt { yaw: r.f32()? }),
        48 => Event::LevelEvent { kind: r.i32()?, pos: r.block_pos()?, data: r.i32()? },
        49 => particles(r)?,
        55 | 56 if before(V26_3) => {
            let (entity, by) = (r.var()?, small(r)?);
            let look = if id == 56 { Some(look(r)?) } else { None };
            Event::Entity(entity, Change::Moved { by, look, on_ground: r.bool()? })
        }
        55 | 56 => {
            let (entity, flags) = (r.var()?, r.var()?);
            let steps = flags >> 1;
            let by = if steps <= 0 {
                small(r)?
            } else {
                if !before(V26_4) {
                    r.bool()?;
                }
                let mut by = [0.0; 3];
                for _ in 0..steps {
                    r.var()?;
                    let step = small(r)?;
                    by = std::array::from_fn(|i| by[i] + step[i]);
                }
                by
            };
            let look = if id == 56 { Some(look(r)?) } else { None };
            Event::Entity(entity, Change::Moved { by, look, on_ground: flags & 1 != 0 })
        }
        58 => {
            let id = r.var()?;
            let (look, on_ground) = if before(V26_3) {
                (look(r)?, r.bool()?)
            } else {
                let on_ground = r.bool()?;
                (look(r)?, on_ground)
            };
            Event::Entity(id, Change::Looks { look, on_ground })
        }
        61 => Event::ContainerOpened { id: r.var()?, kind: r.var()?, title: r.nbt()? },
        70 => {
            r.var()?;
            Event::Died(r.nbt()?)
        }
        71 => Event::PlayersUnlisted(r.list(uuid)?),
        72 => {
            let actions = r.u8()?;
            let has = |bit: u8| actions >> bit & 1 != 0;
            Event::PlayersListed(r.list(|r| {
                let mut player = Listed { uuid: uuid(r)?, ..Listed::default() };
                if has(0) {
                    player.name = Some(r.string()?);
                    let properties = r.list(|r| Ok((r.string()?, r.string()?, r.option(Reader::string)?)))?;
                    player.textures = properties.into_iter().find(|p| p.0 == "textures").map(|p| p.1);
                }
                if has(1) {
                    r.option(|r| {
                        r.take(16 + 8)?;
                        r.bytes()?;
                        r.bytes()
                    })?;
                }
                player.game_mode = if has(2) { Some(r.var()?) } else { None };
                player.shown = if has(3) { Some(r.bool()?) } else { None };
                player.latency = if has(4) { Some(r.var()?) } else { None };
                player.display_name = if has(5) { Some(r.option(Reader::nbt)?.unwrap_or(Nbt::End)) } else { None };
                if has(6) {
                    r.var()?;
                }
                if has(7) {
                    r.bool()?;
                }
                Ok(player)
            })?)
        }
        79 => Event::EntitiesRemoved(r.list(Reader::var)?),
        80 => Event::EffectEnded { entity: r.var()?, effect: id16(r)? },
        86 => Event::Entity(r.var()?, Change::Head(r.angle()?)),
        99 => Event::Carried(Item::read(r)?),
        102 => Event::Entity(r.var()?, Change::Data(item::entity_data(r)?)),
        104 => Event::Entity(r.var()?, Change::Velocity(r.packed_vec3()?)),
        105 => {
            let id = r.var()?;
            let mut items = Vec::new();
            loop {
                let slot = r.u8()?;
                items.push((slot & 127, Item::read(r)?));
                if slot < 128 {
                    break Event::Entity(id, Change::Equipment(items));
                }
            }
        }
        110 => Event::Entity(r.var()?, Change::Riders(r.list(Reader::var)?)),
        111 => Event::InventorySlot { slot: r.var()?, item: Item::read(r)? },
        115 => Event::Subtitle(r.nbt()?),
        117 => Event::Title(r.nbt()?),
        118 => Event::TitleTimes([r.i32()?, r.i32()?, r.i32()?]),
        119 | 120 => sound(r, id == 119)?,
        122 => {
            let flags = r.u8()?;
            let source = if flags & 1 != 0 { Some(r.var()? as u8) } else { None };
            Event::SoundStopped { source, name: if flags & 2 != 0 { Some(r.string()?) } else { None } }
        }
        124 => Event::Entity(r.var()?, Change::Swing { off_hand: r.var()? == 1 }),
        128 => Event::PickedUp { item: r.var()?, by: r.var()? },
        129 => Event::Entity(r.var()?, Change::Teleported { to: Move::read(r)?, on_ground: r.bool()? }),
        135 => {
            let id = r.var()?;
            let values = r.list(|r| {
                let (attribute, base) = (id16(r)?, r.f64()?);
                let modifiers = r.list(|r| Ok((r.string()?, r.f64()?, r.var()? as u8)))?;
                Ok(Attribute { id: attribute, base, modifiers })
            })?;
            Event::Entity(id, Change::Attributes(values))
        }
        136 => Event::Effect { entity: r.var()?, effect: id16(r)?, amplifier: r.var()?, duration: r.var()?, flags: r.u8()? },
        138 => Event::Tags(tags(r)?),
        7 => Event::BlockEntity { pos: r.block_pos()?, kind: id16(r)?, data: r.nbt()? },
        4 => Event::Statistics(r.list(|r| Ok([r.var()?, r.var()?, r.var()?]))?),
        14 => Event::Biomes(r.list(|r| {
            let packed = r.i64()?;
            let sections = crate::chunk::biomes(r.bytes()?, spawn.section_count, biomes)?;
            Ok(([packed as i32, (packed >> 32) as i32], sections))
        })?),
        73 => {
            let eyes = r.var()? == 1;
            Event::LookAt { eyes, at: r.vec3()? }
        }
        88 => Event::AdvancementTab(r.option(Reader::string)?),
        98 => Event::ViewDistance(r.var()?),
        100 => Event::WorldSpawn(r.string()?, r.block_pos()?),
        103 => {
            let id = r.i32()?;
            // Nobody has the number 0.
            Event::Entity(id, Change::Led(Some(r.i32()?).filter(|by| *by != 0)))
        }
        131 => Event::TickRate { rate: r.f32()?, frozen: r.bool()? },
        132 => Event::TickStep(r.var()?),
        24 => Event::Completions(r.var()?, r.list(Reader::string)?),
        133 => transfer(r)?,
        142 => {
            let ends = r.var()? == 1;
            let id = if r.bool()? { r.take(16)?.to_vec() } else { r.string()?.into_bytes() };
            let style = r.string()?;
            let color = r.option(|r| Ok([r.u8()?, r.u8()?, r.u8()?]))?;
            let place = match r.var()? {
                1 => WayPlace::At([r.var()?, r.var()?, r.var()?]),
                2 => WayPlace::Chunk([r.var()?, r.var()?]),
                3 => WayPlace::Angle(r.f32()?),
                _ => WayPlace::Unknown,
            };
            Event::Waypoint(id, (!ends).then_some(Waypoint { style, color, place }))
        }
        5 => Event::BlocksConfirmed(r.var()?),
        9 => Event::Blocks(vec![(r.block_pos()?, id16(r)?)]),
        33 => Event::Closed(Closed::ByServer(r.nbt()?)),
        39 => {
            // One number with z in the upper half.
            let packed = r.i64()?;
            Event::ForgetChunk([packed as i32, (packed >> 32) as i32])
        }
        40 => Event::Game { event: r.u8()?, value: r.f32()? },
        47 => {
            let pos = xz(r)?;
            // Height maps: the client does not need them.
            r.list(|r| {
                r.var()?;
                let longs = r.count()?;
                r.take(longs * 8)
            })?;
            let mut chunk = Chunk::default();
            chunk.sections =
                crate::chunk::sections(r.bytes()?, spawn.section_count, biomes)?.into_iter().map(Into::into).collect();
            let block_entities = r.list(|r| {
                let (xz, y) = (r.u8()?, r.i16()?);
                let pos = [pos[0] * 16 + i32::from(xz >> 4), y.into(), pos[1] * 16 + i32::from(xz & 15)];
                Ok((pos, id16(r)?, r.nbt()?))
            })?;
            let mut light = crate::chunk::light(r, spawn.section_count)?;
            if spawn.has_skylight {
                // The server leaves out the sections above the highest one with anything in it.
                light.sky.iter_mut().rev().take_while(|l| l.is_none()).for_each(|l| *l = Some(frost_world::Light::Full));
            }
            light.apply(&mut chunk);
            Event::Chunk { pos, chunk: Box::new(chunk), block_entities }
        }
        50 => {
            let pos = [r.var()?, r.var()?];
            Event::Light { pos, light: crate::chunk::light(r, spawn.section_count)? }
        }
        51 => {
            let entity_id = r.i32()?;
            let hardcore = r.bool()?;
            r.list(Reader::string)?;
            let [_, view_distance, _] = [r.var()?, r.var()?, r.var()?];
            r.take(3)?;
            Event::Joined { entity_id, hardcore, view_distance, spawn: read_spawn(r, dimensions)? }
        }
        66 => Event::Abilities { flags: r.u8()?, fly_speed: r.f32()?, walk_speed: r.f32()? },
        74 => Event::Teleport { id: r.var()?, to: Move::read(r)? },
        75 => Event::Rotated { yaw: r.f32()?, yaw_relative: r.bool()?, pitch: r.f32()?, pitch_relative: r.bool()? },
        85 => Event::Respawned(read_spawn(r, dimensions)?),
        87 => {
            let section = r.i64()?;
            let base = [(section >> 42) as i32 * 16, (section << 44 >> 44) as i32 * 16, (section << 22 >> 42) as i32 * 16];
            Event::Blocks(r.list(|r| {
                let v = r.var_long()?;
                let state = u16::try_from(v >> 12).map_err(|_| "id out of range")?;
                let v = v as i32;
                Ok(([base[0] + (v >> 8 & 15), base[1] + (v & 15), base[2] + (v >> 4 & 15)], state))
            })?)
        }
        34 => {
            let text = r.nbt()?;
            said(r, text)?
        }
        67 => {
            let (_index, _sender, _own_index) = (r.var()?, uuid(r)?, r.var()?);
            if r.bool()? {
                r.take(256)?;
            }
            let text = Nbt::String(r.string()?);
            let (_time, _salt) = (r.i64()?, r.i64()?);
            for _ in 0..r.count()? {
                // 0 is followed by the signature itself, others are known ones.
                if r.var()? == 0 {
                    r.take(256)?;
                }
            }
            let changed = r.option(Reader::nbt)?;
            if r.var()? == 2 {
                r.list(Reader::i64)?;
            }
            said(r, changed.unwrap_or(text))?
        }
        90 => Event::Chat { text: r.nbt()?, overlay: true },
        97 => Event::ViewCenter([r.var()?, r.var()?]),
        106 => Event::Experience { progress: r.f32()?, level: r.var()? },
        107 => Event::Health { health: r.f32()?, food: r.var()?, saturation: r.f32()? },
        108 => Event::HeldSlot(r.var()?),
        116 => Event::Time {
            game_time: r.i64()?,
            clocks: r.list(|r| {
                let clock = (id16(r)?, r.var_long()?);
                r.take(8)?;
                Ok(clock)
            })?,
        },
        125 => Event::Chat { text: r.nbt()?, overlay: r.bool()? },
        _ => return Ok(None),
    }))
}

fn particles(r: &mut Reader) -> Result<Event> {
    if before(V26_3) {
        r.take(2)?;
        let position = r.vec3()?;
        let spread = [r.f32()?, r.f32()?, r.f32()?];
        let (speed, count) = ([r.f32()?; 3], r.i32()?);
        let (kind, details) = item::particle(r)?;
        return Ok(Event::Particles { kind, details, position, spread, speed, count });
    }
    let (kind, details) = item::particle(r)?;
    r.take(2)?;
    let position = r.vec3()?;
    let spread = [r.f32()?, r.f32()?, r.f32()?];
    Ok(Event::Particles { kind, details, position, spread, speed: [r.f32()?, r.f32()?, r.f32()?], count: r.var()? })
}

fn sound(r: &mut Reader, goes_along: bool) -> Result<Event> {
    let (id, name) = item::sound(r)?;
    let source = r.var()? as u8;
    let at = if goes_along {
        SoundPlace::Entity(r.var()?)
    } else {
        SoundPlace::At([r.i32()?, r.i32()?, r.i32()?].map(|v| f64::from(v) / 8.0))
    };
    Ok(Event::Sound { id, name, source, at, volume: r.f32()?, pitch: r.f32()?, seed: r.i64()? })
}

/// A sound or particles in the server's form, which Minecraft's client next to Frost uses as well.
pub fn effect(r: &mut Reader) -> Result<Event> {
    if r.bool()? { sound(r, false) } else { particles(r) }
}

pub(crate) fn transfer(r: &mut Reader) -> Result<Event> {
    let host = r.string()?;
    Ok(Event::Transfer(host, u16::try_from(r.var()?).map_err(|_| "port out of range")?))
}

pub(crate) fn tags(r: &mut Reader) -> Result<Tags> {
    r.list(|r| Ok((r.string()?, r.list(|r| Ok((r.string()?, r.list(Reader::var)?)))?)))
}

fn read_spawn(r: &mut Reader, dimensions: &[(String, Nbt)]) -> Result<Spawn> {
    let dimension_type = usize::try_from(r.var()?).map_err(|_| "id out of range")?;
    let (_, info) = dimensions.get(dimension_type).ok_or("unknown kind of dimension")?;
    let int = |key| info.get(key).and_then(Nbt::int);
    let (min_y, height) = int("min_y").zip(int("height")).ok_or("dimension without a height")?;
    if !(-2048..2048).contains(&min_y) || !(16..=4096).contains(&height) {
        return Err("dimension of an impossible height".into());
    }
    let dimension = r.string()?;
    if before(V26_4) {
        r.i64()?; // The seed, scrambled.
    }
    let spawn = Spawn {
        dimension_type,
        dimension,
        game_mode: r.u8()?,
        min_section: (min_y >> 4) as i32,
        section_count: (height >> 4) as usize,
        has_skylight: int("has_skylight") != Some(0),
        sea_level: 0,
        death: None,
    };
    if before(V26_4) {
        r.take(2)?; // The game mode before, and a world for tests.
    } else {
        r.var()?; // The game mode before, plus one.
    }
    r.bool()?; // A flat world.
    let death = r.option(|r| Ok((r.string()?, r.block_pos()?)))?;
    r.var()?; // Ticks until a portal works again.
    Ok(Spawn { sea_level: r.var()?, death, ..spawn })
}

fn said(r: &mut Reader, text: Nbt) -> Result<Event> {
    // shortcut: a kind of chat that is described in the message itself loses the name of who said it.
    let Some(kind) = r.var()?.checked_sub(1).filter(|k| *k >= 0) else {
        return Ok(Event::Said { text, kind: None, name: Nbt::End, target: None });
    };
    Ok(Event::Said { text, kind: u16::try_from(kind).ok(), name: r.nbt()?, target: r.option(Reader::nbt)? })
}

pub(crate) fn links(r: &mut Reader) -> Result<Event> {
    let name = |r: &mut Reader| if r.bool()? { Ok(Nbt::Int(r.var()?.into())) } else { r.nbt() };
    Ok(Event::Links(r.list(|r| Ok((name(r)?, r.string()?)))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_add_only_what_is_relative() {
        let to = Move { position: [1.0, 2.0, 3.0], velocity: [0.0; 3], yaw: 10.0, pitch: 80.0, relative: Relative(0b1_1010) };
        let (position, velocity, yaw, pitch) = to.apply([10.0; 3], [1.0; 3], 5.0, 20.0);
        assert_eq!((position, velocity, yaw, pitch), ([1.0, 12.0, 3.0], [0.0; 3], 15.0, 90.0));
    }
}
