//! Packets to the server while playing. Each function gives the finished packet for [`crate::Connection::send`].

use crate::buf::Writer;
use crate::item::Item;
use crate::nbt::Nbt;

/// Bits of the flags in the movement packets.
pub const ON_GROUND: u8 = 1;
pub const AGAINST_WALL: u8 = 2;

pub fn accept_teleport(id: i32, position: [f64; 3], yaw: f32, pitch: f32) -> Writer {
    Writer::packet(0).var(id).vec3(position).f32(yaw).f32(pitch)
}

pub fn attack(entity: i32) -> Writer {
    Writer::packet(1).var(entity)
}

/// A spectator wants to see through the eyes of this entity.
pub fn watch(entity: i32) -> Writer {
    Writer::packet(63).var(entity.wrapping_add(1))
}

/// A spectator goes to this player.
pub fn teleport_to(player: [u8; 16]) -> Writer {
    Writer::packet(64).raw(&player)
}

/// Data of a click that only the server understands. `playing` once the game has begun.
pub fn custom_click(playing: bool, id: &str, data: &Nbt) -> Writer {
    let mut bytes = Vec::new();
    data.write_network(&mut bytes);
    Writer::packet(if playing { 68 } else { 8 }).string(id).var(bytes.len() as i32).raw(&bytes)
}

pub fn accept_rules() -> Writer {
    Writer::packet(9)
}

pub fn command(text: &str) -> Writer {
    Writer::packet(7).string(text)
}

/// Unsigned, which servers accept unless they enforce secure profiles.
pub fn chat(text: &str, unix_ms: i64) -> Writer {
    Writer::packet(9).string(text).i64(unix_ms).i64(0).bool(false).var(0).raw(&[0; 3]).u8(0)
}

pub fn information(chunks: u8, language: &str) -> Writer {
    crate::conn::client_information(14, chunks, language)
}

pub fn respawn() -> Writer {
    Writer::packet(12).var(0)
}

pub fn ask_statistics() -> Writer {
    Writer::packet(12).var(1)
}

pub fn tick_end() -> Writer {
    Writer::packet(13)
}

pub fn close_container(id: i32) -> Writer {
    Writer::packet(19).var(id)
}

pub fn moved(position: Option<[f64; 3]>, look: Option<[f32; 2]>, flags: u8) -> Writer {
    let mut packet = Writer::packet(match (position, look) {
        (Some(_), None) => 30,
        (Some(_), Some(_)) => 31,
        (None, Some(_)) => 32,
        (None, None) => 33,
    });
    if let Some(position) = position {
        packet = packet.vec3(position);
    }
    if let Some([yaw, pitch]) = look {
        packet = packet.f32(yaw).f32(pitch);
    }
    packet.u8(flags)
}

pub fn flying(flying: bool) -> Writer {
    Writer::packet(40).u8(u8::from(flying) << 1)
}

#[derive(Clone, Copy, Debug)]
pub enum Dig {
    Start = 0,
    Abort = 2,
    Finish = 3,
}

pub fn dig(action: Dig, pos: [i32; 3], face: u8, sequence: i32) -> Writer {
    Writer::packet(41).var(action as i32).block_pos(pos).u8(face).var(sequence)
}

/// Kinds of [`dig`] packets that are about the held item.
const RELEASE: i32 = 6;
const SWAP: i32 = 8;

pub fn drop_item(whole_stack: bool) -> Writer {
    Writer::packet(41).var(if whole_stack { 4 } else { 5 }).block_pos([0; 3]).u8(0).var(0)
}

pub fn sprinting(entity: i32, sprinting: bool) -> Writer {
    Writer::packet(42).var(entity).var(if sprinting { 1 } else { 2 }).var(0)
}

/// What else the player does, besides moving.
#[derive(Clone, Copy, Debug)]
pub enum Deed {
    /// The mount jumps, with 0 to 100 as the strength.
    Leap = 3,
    OpenBags = 5,
    Glide = 6,
}

pub fn player_command(entity: i32, deed: Deed, strength: i32) -> Writer {
    Writer::packet(42).var(entity).var(deed as i32).var(strength)
}

/// Where the player steers a vehicle to.
pub fn vehicle(position: [f64; 3], [yaw, pitch]: [f32; 2], on_ground: bool) -> Writer {
    Writer::packet(34).vec3(position).f32(yaw).f32(pitch).bool(on_ground)
}

/// Which oars of a boat move.
pub fn oars(left: bool, right: bool) -> Writer {
    Writer::packet(35).bool(left).bool(right)
}

/// Bits: forward, back, left, right, jump, sneak, sprint.
pub fn input(keys: u8) -> Writer {
    Writer::packet(43).u8(keys)
}

pub fn loaded() -> Writer {
    Writer::packet(44)
}

/// Swings the arm.
pub fn punch() -> Writer {
    Writer::packet(46)
}

pub fn hold_slot(slot: i16) -> Writer {
    Writer::packet(54).i16(slot)
}

pub fn use_item(sequence: i32, yaw: f32, pitch: f32) -> Writer {
    Writer::packet(67).var(0).var(sequence).f32(yaw).f32(pitch)
}

/// `cursor` is the place on the block, 0 to 1.
pub fn use_item_on(pos: [i32; 3], face: u8, cursor: [f32; 3], inside: bool, sequence: i32) -> Writer {
    let packet = Writer::packet(66).var(0).block_pos(pos).var(face.into());
    let packet = cursor.into_iter().fold(packet, Writer::f32);
    packet.bool(inside).bool(false).var(sequence)
}

/// How a click in a container is meant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Click {
    /// Button 0 is left, 1 is right.
    Pickup = 0,
    /// With shift: moves the stack to the other part.
    Quick = 1,
    /// Button is the hotbar slot.
    Swap = 2,
    /// Copies a stack in creative mode.
    Clone = 3,
    /// Button 1 drops the whole stack.
    Throw = 4,
    /// Spreads the carried items. Button: 0, 1, 2 start, add a slot and end with the left button, 4, 5, 6 with the right one.
    Drag = 5,
    /// Double click: collects the same items.
    Collect = 6,
}

/// Slot -999 is outside of the window.
///
/// shortcut: says that nothing has changed on our side, so the server sends every slot that did. Costs one round trip
/// until the click is visible. Predict it when that is too slow for somebody.
pub fn click(container: i32, state: i32, slot: i16, button: u8, click: Click) -> Writer {
    let packet = Writer::packet(18).var(container).var(state).i16(slot).u8(button);
    packet.var(click as i32).var(0).bool(false)
}

/// Lets the server say everything that the player carries, by a click on nothing that knows an old state.
pub fn ask_for_inventory() -> Writer {
    click(0, -1, -1, 0, Click::Pickup)
}

/// Creative mode puts any item into the inventory. Slot numbers are those of window 0, -1 throws.
pub fn creative_slot(slot: i16, item: Option<&Item>) -> Writer {
    let packet = Writer::packet(57).i16(slot);
    match item {
        Some(item) => item.write(packet),
        None => packet.var(0),
    }
}

/// Asks the server to put what a recipe needs into the container, once or as often as possible.
pub fn place_recipe(container: i32, recipe: i32, all: bool) -> Writer {
    Writer::packet(39).var(container).var(recipe).bool(all)
}

/// Keeps how the book of recipes of one kind of container is shown.
pub fn recipe_book(kind: usize, [open, possible]: [bool; 2]) -> Writer {
    Writer::packet(47).var(kind as i32).bool(open).bool(possible)
}

pub fn recipe_seen(id: i32) -> Writer {
    Writer::packet(48).var(id)
}

/// Right click on an entity.
pub fn interact(entity: i32, place: [f64; 3], sneaking: bool) -> Writer {
    let packet = Writer::packet(26).var(entity).var(0);
    packet.packed_vec3(place).bool(sneaking)
}

pub fn stop_using() -> Writer {
    Writer::packet(41).var(RELEASE).block_pos([0; 3]).u8(0).var(0)
}

/// Exchanges the items of the two hands.
pub fn swap_hands() -> Writer {
    Writer::packet(41).var(SWAP).block_pos([0; 3]).u8(0).var(0)
}

/// A button of a container, such as an enchantment or a recipe.
pub fn container_button(id: i32, button: i32) -> Writer {
    Writer::packet(17).var(id).var(button)
}

/// Asks for the item of a block. `data` also copies what is in it.
pub fn pick_block(pos: [i32; 3], data: bool) -> Writer {
    Writer::packet(36).block_pos(pos).bool(data)
}

pub fn pick_entity(id: i32, data: bool) -> Writer {
    Writer::packet(37).var(id).bool(data)
}

/// Whether a crafter fills this place.
pub fn crafter_slot(container: i32, slot: i32, used: bool) -> Writer {
    Writer::packet(20).var(slot).var(container).bool(used)
}

pub fn leave_bed(entity: i32) -> Writer {
    Writer::packet(42).var(entity).var(0).var(0)
}

/// Asks what could follow a command that is not complete.
pub fn suggest(id: i32, text: &str) -> Writer {
    Writer::packet(15).var(id).string(text)
}

pub fn sign(pos: [i32; 3], front: bool, lines: &[String; 4]) -> Writer {
    let packet = Writer::packet(62).block_pos(pos);
    lines.iter().fold(packet, |p, line| p.string(line)).bool(front)
}

/// `slot` of the hotbar, or 40 for the other hand. A title ends the writing for ever.
pub fn book(slot: i32, pages: &[String], title: Option<&str>) -> Writer {
    let packet = pages.iter().fold(Writer::packet(24).var(slot).var(pages.len() as i32), |p, page| p.string(page));
    let packet = packet.bool(title.is_some());
    match title {
        Some(title) => packet.string(title),
        None => packet,
    }
}

pub fn choose_trade(offer: i32) -> Writer {
    Writer::packet(52).var(offer)
}

/// The name for an item in an anvil.
pub fn rename(name: &str) -> Writer {
    Writer::packet(49).string(name)
}

/// Which item comes out of the bundle in this slot next. -1 for the usual one.
pub fn bundle_item(slot: i32, item: i32) -> Writer {
    Writer::packet(3).var(slot).var(item)
}

/// The two effects of a beacon by their ids.
pub fn beacon(effects: [Option<i32>; 2]) -> Writer {
    effects.into_iter().fold(Writer::packet(53), |p, e| {
        let p = p.bool(e.is_some());
        match e {
            Some(e) => p.var(e),
            None => p,
        }
    })
}
