//! Which Minecraft this Frost plays. One process plays one version.
//!
//! The rest of the crate speaks of packets by their numbers in the newest version. Here they become those of an older one.
//! Their fields differ in few places, each marked with [`before`].

use std::sync::OnceLock;

use crate::buf::{Reader, Result, Writer};

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub name: String,
    pub protocol: i32,
    /// Number of the form in which it saves worlds.
    pub data: i64,
}

/// Protocols. That of 26.1 is also the one of 26.1.1 and 26.1.2.
pub const V26_1: i32 = 775;
pub const V26_2: i32 = 776;
pub const V26_3: i32 = 777;
pub const V26_4: i32 = 778;
pub const V26_4_1: i32 = 779;

static CURRENT: OnceLock<Version> = OnceLock::new();

/// Decides it for this process, before anything else of Frost asks.
pub fn play(version: Version) -> std::result::Result<(), String> {
    if !(V26_1..=V26_4_1).contains(&version.protocol) {
        return Err(format!("Frost Native cannot play Minecraft {} yet.", version.name));
    }
    CURRENT.set(version).map_err(|_| "the version is already decided".to_owned())
}

pub fn version() -> &'static Version {
    CURRENT.get_or_init(|| Version { name: "26.4.1".into(), protocol: V26_4_1, data: 5141 })
}

/// Whether this Minecraft is older than the one with this protocol.
pub fn before(protocol: i32) -> bool {
    version().protocol < protocol
}

/// Numbers of the newest version that packets, or particles, of an older one do not have. The others keep their order.
struct Lacks {
    configuration: &'static [i32],
    game: &'static [i32],
    particles: &'static [i32],
    /// Its own number of the snowball's particle, which is not there any more.
    snowball: i32,
    /// How many bits it uses for a block state.
    block_bits: u32,
}

const NOTHING: &Lacks = &Lacks { configuration: &[], game: &[], particles: &[], snowball: -1, block_bits: 16 };
const LACKS_26_3: &Lacks = &Lacks { configuration: &[21], game: &[2], particles: &[31], snowball: 64, block_bits: 16 };
const LACKS_26_2: &Lacks =
    &Lacks { configuration: &[10, 21], game: &[2, 38, 84, 124], particles: &[31, 44, 45, 46], snowball: 61, block_bits: 15 };
const LACKS_26_1: &Lacks = &Lacks { particles: &[4, 5, 6, 7, 8, 9, 10, 31, 44, 45, 46, 127], snowball: 54, ..*LACKS_26_2 };

fn lacks() -> &'static Lacks {
    match version().protocol {
        V26_1 => LACKS_26_1,
        V26_2 => LACKS_26_2,
        V26_3 => LACKS_26_3,
        _ => NOTHING,
    }
}

fn newest(number: i32, lacks: &[i32]) -> i32 {
    lacks.iter().fold(number, |number, lack| if number >= *lack { number + 1 } else { number })
}

pub(crate) fn block_bits() -> u32 {
    lacks().block_bits
}

pub(crate) fn configuration(id: i32) -> i32 {
    newest(id, lacks().configuration)
}

pub(crate) fn game(id: i32) -> i32 {
    newest(id, lacks().game)
}

/// The opposite of [`game`].
pub(crate) fn own_game(id: i32) -> i32 {
    id - lacks().game.iter().filter(|l| **l < id).count() as i32
}

/// The number of this particle in the newest version. None if it is not there any more.
pub(crate) fn particle(id: i32) -> Option<i32> {
    let Lacks { snowball, particles, .. } = *lacks();
    let after = snowball >= 0 && id > snowball;
    (id != snowball).then(|| newest(id - i32::from(after), particles))
}

/// A packet to the server of a game, as this version has it.
pub(crate) fn outgoing(packet: &[u8]) -> Result<Vec<u8>> {
    translated(packet, version().protocol)
}

fn translated(packet: &[u8], protocol: i32) -> Result<Vec<u8>> {
    let mut r = Reader::new(packet);
    let id = r.var()?;
    if protocol >= V26_4 || (protocol == V26_3 && id != 41) {
        return Ok(packet.to_vec());
    }
    Ok(match id {
        // Only the number of the teleport.
        0 => Writer::packet(0).var(r.var()?),
        // Use cannot be cancelled, only ended. Before 26.3 the direction does not change either.
        41 => {
            let action = match r.var()? {
                action @ 0..=6 => action,
                action => action - 1,
            };
            Writer::packet(41).var(if protocol < V26_3 && action > 1 { action - 1 } else { action }).raw(r.data)
        }
        // The blow is that of the main hand.
        46 => Writer::packet(63).var(0),
        62 => {
            let (pos, rest) = (r.take(8)?, r.data);
            let (front, lines) = rest.split_last().ok_or("packet too short")?;
            Writer::packet(61).raw(pos).u8(*front).raw(lines)
        }
        63 if protocol < V26_2 => Writer::packet(62).var(r.var()?.wrapping_sub(1)),
        47..=61 | 63 => Writer::packet(id - 1).raw(r.data),
        _ => return Ok(packet.to_vec()),
    }
    .0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::send;

    #[test]
    fn numbers_skip_what_was_not_there() {
        let all: Vec<i32> = (0..8).map(|id| newest(id, &[2, 5, 6])).collect();
        assert_eq!(all, [0, 1, 3, 4, 7, 8, 9, 10]);
    }

    #[test]
    fn an_older_server_gets_older_packets() {
        let old = |packet: Writer| translated(&packet.0, V26_1).unwrap();
        assert_eq!(old(send::accept_teleport(7, [1.0; 3], 0.0, 0.0)), [0, 7]);
        let dig = |action| old(send::dig(action, [0; 3], 1, 9))[..2].to_vec();
        assert_eq!([dig(send::Dig::Start), dig(send::Dig::Abort), dig(send::Dig::Finish)], [[41, 0], [41, 1], [41, 2]]);
        assert_eq!([old(send::stop_using())[1], old(send::swap_hands())[1]], [5, 6]);
        assert_eq!(old(send::punch()), [63, 0]);
        assert_eq!(old(send::watch(300)), Writer::packet(62).var(300).0);
        assert_eq!(old(send::hold_slot(3)), [53, 0, 3]);
        let sign = old(send::sign([0; 3], true, &["a".into(), String::new(), String::new(), String::new()]));
        assert_eq!(sign, [&[61][..], &[0; 8], &[1, 1, b'a', 0, 0, 0]].concat());
        assert_eq!(old(send::use_item(1, 0.0, 0.0))[0], 67);
        let action = |packet: Writer, protocol| translated(&packet.0, protocol).unwrap()[1];
        assert_eq!([action(send::stop_using(), V26_3), action(send::swap_hands(), V26_3)], [6, 7]);
        assert_eq!([action(send::stop_using(), V26_4), action(send::swap_hands(), V26_4)], [6, 8]);
        assert_eq!(translated(&send::watch(300).0, V26_2).unwrap(), Writer::packet(62).var(301).0);
    }
}
