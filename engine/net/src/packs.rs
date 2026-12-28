//! Resource packs that servers want their players to use.

use crate::buf::{Bad, Reader, Result, Writer};
use crate::nbt::Nbt;

#[derive(Clone, Debug, PartialEq)]
pub struct PackOffer {
    pub id: [u8; 16],
    pub url: String,
    /// SHA-1 in hexadecimal digits, or nothing.
    pub hash: String,
    /// Who does not use it has to leave.
    pub forced: bool,
    /// What the server says about it.
    pub prompt: Option<Nbt>,
    /// Whether it came in the game, not on the way there: the answers have another number.
    // shortcut: a server that sends the player on while the pack is still loading gets an answer of the wrong kind.
    playing: bool,
}

/// What became of a pack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PackNews {
    Loaded = 0,
    Declined = 1,
    NoDownload = 2,
    Accepted = 3,
    Downloaded = 4,
    BadAddress = 5,
    Unusable = 6,
}

fn id(r: &mut Reader) -> Result<[u8; 16]> {
    r.take(16)?.try_into().map_err(|_| Bad::from("no id"))
}

impl PackOffer {
    pub fn read(r: &mut Reader, playing: bool) -> Result<Self> {
        let id = id(r)?;
        Ok(Self { id, url: r.string()?, hash: r.string()?, forced: r.bool()?, prompt: r.option(Reader::nbt)?, playing })
    }

    pub fn answer(&self, news: PackNews) -> Writer {
        Writer::packet(if self.playing { 50 } else { 6 }).raw(&self.id).var(news as i32)
    }
}

/// The pack that is no longer wanted. `None` for all.
pub(crate) fn over(r: &mut Reader) -> Result<Option<[u8; 16]>> {
    r.option(id)
}
