//! What a server with Fabric API says before the game: which numbers the blocks and items of its mods have.
//!
//! Written from the behaviour of Fabric API 0.170.1 (Apache-2.0), `fabric-registry-sync-v0` and `fabric-networking-api-v1`.

use crate::buf::{Reader, Result, Writer};

const REGISTER: &str = "minecraft:register";
const SYNC: &str = "fabric:registry/sync";
pub(crate) const SYNCED: &str = "fabric:registry/sync/complete";
/// The versions of its mods that a server wants a player to have, and the player's.
const WANTED: &str = "fabric:mod_protocol/request/v1";
const HAD: &str = "fabric:mod_protocol/response/v1";
/// Parts of a packet that is too long for the protocol.
const SPLIT: &str = "fabric:split";
const MAX_SPLIT: usize = 1 << 24;

/// By registry, the numbers of its entries, with full names.
pub type Numbers = Vec<(String, Vec<(i32, String)>)>;

#[derive(Debug, Default)]
pub struct Fabric {
    /// The server of a world on this computer, whose mods Frost has read. Others are not told that Frost has them.
    pub own: bool,
    /// Length of the whole, and what has come of it.
    pub split: Option<(usize, Vec<u8>)>,
}

/// An answer to the server, or numbers to compare.
#[derive(Debug, PartialEq)]
pub enum Heard {
    Nothing,
    Answer(Writer),
    Numbers(Numbers, Writer),
}

/// Whether a packet of the configuration begins the numbers, which are answered with `SYNCED`.
pub(crate) fn begins_numbers(packet: &[u8]) -> bool {
    let mut r = Reader::new(packet);
    match (r.var(), r.string().as_deref()) {
        (Ok(1), Ok(SYNC)) => true,
        // After the length and the number of the packet within.
        (Ok(1), Ok(SPLIT)) => r.var().is_ok() && r.var() == Ok(1) && r.string().as_deref() == Ok(SYNC),
        _ => false,
    }
}

impl Fabric {
    /// Takes the fields of a custom packet of the configuration.
    pub fn hear(&mut self, r: &mut Reader) -> Result<Heard> {
        let channel = r.string()?;
        let answer = |channel: &str| Writer::packet(2).string(channel);
        match channel.as_str() {
            // It lists what it understands. Servers without mods never see an answer.
            REGISTER if r.data.split(|b| *b == 0).any(|c| c == SYNCED.as_bytes()) => {
                let channels = if self.own { format!("{SYNC}\0{WANTED}") } else { SYNC.to_owned() };
                Ok(Heard::Answer(answer(REGISTER).raw(channels.as_bytes())))
            }
            WANTED if self.own => {
                let count = r.count()?;
                let mut had = answer(HAD).var(count as i32);
                for _ in 0..count {
                    let (id, _name, version, _required) = (r.string()?, r.string()?, r.string()?, r.string()?);
                    had = had.string(&id).string(&version);
                }
                // Nothing that the server lacks.
                Ok(Heard::Answer(had.var(0)))
            }
            SYNC => Ok(Heard::Numbers(numbers(r)?, answer(SYNCED))),
            SPLIT => {
                let (size, mut whole) = match self.split.take() {
                    Some(split) => split,
                    None => (usize::try_from(r.var()?).ok().filter(|s| *s <= MAX_SPLIT).ok_or("packet too long")?, Vec::new()),
                };
                whole.extend_from_slice(r.data);
                if whole.len() < size {
                    self.split = Some((size, whole));
                    return Ok(Heard::Nothing);
                }
                let mut r = Reader::new(&whole);
                // Nothing in it may be split again.
                if r.var()? == 1 && !r.data.starts_with(&Writer(Vec::new()).string(SPLIT).0) {
                    self.hear(&mut r)
                } else {
                    Ok(Heard::Nothing)
                }
            }
            _ => Ok(Heard::Nothing),
        }
    }
}

/// Grouped by namespace, and entries in runs of numbers that follow each other.
fn numbers(r: &mut Reader) -> Result<Numbers> {
    let space = |r: &mut Reader| r.string().map(|s| if s.is_empty() { "minecraft".to_owned() } else { s });
    let mut all = Vec::new();
    for _ in 0..r.count()? {
        let registry_space = space(r)?;
        for _ in 0..r.count()? {
            let registry = format!("{registry_space}:{}", r.string()?);
            let optional = r.take(1)? != [0];
            let (mut entries, mut last) = (Vec::new(), 0i32);
            for _ in 0..r.count()? {
                let entry_space = space(r)?;
                for _ in 0..r.count()? {
                    let first = last.wrapping_add(r.var()?);
                    for i in 0..r.count()? as i32 {
                        last = first.wrapping_add(i);
                        entries.push((last, format!("{entry_space}:{}", r.string()?)));
                    }
                }
            }
            // A client may do without these.
            if !optional {
                all.push((registry, entries));
            }
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(channel: &str) -> Writer {
        Writer(Vec::new()).string(channel)
    }

    fn sync() -> Writer {
        let w = payload(SYNC).var(1).string("").var(2);
        let w = w.string("item").u8(0).var(2);
        let w = w.string("").var(2).var(0).var(2).string("air").string("stone").var(4).var(1).string("dirt");
        let w = w.string("m").var(1).var(1).var(1).string("x");
        w.string("stat").u8(1).var(0)
    }

    #[test]
    fn numbers_are_read() {
        let named = |list: &[(i32, &str)]| list.iter().map(|(i, n)| (*i, (*n).to_owned())).collect::<Vec<_>>();
        let expected = vec![(
            "minecraft:item".to_owned(),
            named(&[(0, "minecraft:air"), (1, "minecraft:stone"), (5, "minecraft:dirt"), (6, "m:x")]),
        )];
        let expected = Heard::Numbers(expected, Writer::packet(2).string(SYNCED));
        assert_eq!(Fabric::default().hear(&mut Reader::new(&sync().0)).unwrap(), expected);

        // The same in two parts.
        let whole = Writer::packet(1).raw(&sync().0).0;
        let mut fabric = Fabric::default();
        let first = payload(SPLIT).var(whole.len() as i32).raw(&whole[..9]);
        assert_eq!(fabric.hear(&mut Reader::new(&first.0)).unwrap(), Heard::Nothing);
        assert_eq!(fabric.hear(&mut Reader::new(&payload(SPLIT).raw(&whole[9..]).0)).unwrap(), expected);
    }

    #[test]
    fn only_servers_with_fabric_get_an_answer() {
        let hear = |text: &str| Fabric::default().hear(&mut Reader::new(&payload(REGISTER).raw(text.as_bytes()).0)).unwrap();
        assert_eq!(hear("a:b\0c:d"), Heard::Nothing);
        assert!(matches!(hear("a:b\0fabric:registry/sync/complete"), Heard::Answer(_)));
    }

    #[test]
    fn only_own_worlds_hear_of_mods() {
        let wanted = payload(WANTED).var(1).string("cc:id").string("CC").string("1.2").string("1.2").u8(1).0;
        let mut own = Fabric { own: true, ..Fabric::default() };
        let expected = Writer::packet(2).string(HAD).var(1).string("cc:id").string("1.2").var(0);
        assert_eq!(own.hear(&mut Reader::new(&wanted)).unwrap(), Heard::Answer(expected));
        assert_eq!(Fabric::default().hear(&mut Reader::new(&wanted)).unwrap(), Heard::Nothing);
    }

    #[test]
    fn damaged_numbers_are_refused() {
        let whole = sync().0;
        for len in 0..whole.len() {
            assert!(Fabric::default().hear(&mut Reader::new(&whole[..len])).is_err(), "{len}");
        }
    }
}
