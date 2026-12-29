//! Which numbers the blocks and items of mods have on a server with NeoForge or Forge.
//!
//! Written from what servers with NeoForge 26.4.1.5-beta and Forge 26.4.1-68.0.2 were seen to send. Everything else that
//! they want to know before the game is answered by their own client: see `relay.rs`.

use crate::buf::{Reader, Result};

/// The name of a registry, and the number and name of each entry.
type Numbers = (String, Vec<(i32, String)>);

/// Takes the fields of a custom packet of the configuration. None if it is about something else.
pub(crate) fn numbers(r: &mut Reader) -> Result<Option<Numbers>> {
    match r.string()?.as_str() {
        // After the entries come other names for some of them.
        "neoforge:frozen_registry" => Ok(Some((r.string()?, r.list(|r| Ok((r.var()?, r.string()?)))?))),
        // The fourth kind of its packets, which are counted.
        "forge:handshake" if r.var()? == 4 => {
            r.var()?;
            let named = |r: &mut Reader| r.string().and_then(|name| Ok((r.var()?, name)));
            Ok(Some((r.string()?, r.list(named)?)))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buf::Writer;

    #[test]
    fn numbers_are_read() {
        let expected = Some(("minecraft:item".to_owned(), vec![(0, "minecraft:air".to_owned()), (300, "m:x".to_owned())]));
        let start = |channel: &str| Writer(Vec::new()).string(channel);
        let neo = start("neoforge:frozen_registry").string("minecraft:item").var(2);
        let neo = neo.var(0).string("minecraft:air").var(300).string("m:x").var(0);
        assert_eq!(numbers(&mut Reader::new(&neo.0)).unwrap(), expected);
        let forge = start("forge:handshake").var(4).var(6).string("minecraft:item").var(2);
        let forge = forge.string("minecraft:air").var(0).string("m:x").var(300).var(0);
        assert_eq!(numbers(&mut Reader::new(&forge.0)).unwrap(), expected);
        assert!(numbers(&mut Reader::new(&forge.0[..40])).is_err());
        assert_eq!(numbers(&mut Reader::new(&start("forge:handshake").var(0).0)).unwrap(), None);
    }
}
