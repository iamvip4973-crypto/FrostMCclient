//! What servers write on the screen: boss bars, scores, teams, maps and the offers of traders.

use crate::buf::{Reader, Result};
use crate::item::{Item, component, id16};
use crate::nbt::Nbt;
use crate::version::{V26_2, before};

#[derive(Clone, Debug, PartialEq)]
pub enum Boss {
    /// `flags`: 1 darkens the sky, 4 makes fog.
    Added {
        title: Nbt,
        health: f32,
        color: i32,
        notches: i32,
        flags: u8,
    },
    Removed,
    Health(f32),
    Title(Nbt),
    Style(i32, i32),
    Flags(u8),
}

pub(crate) fn boss(r: &mut Reader) -> Result<Boss> {
    Ok(match r.var()? {
        0 => Boss::Added { title: r.nbt()?, health: r.f32()?, color: r.var()?, notches: r.var()?, flags: r.u8()? },
        1 => Boss::Removed,
        2 => Boss::Health(r.f32()?),
        3 => Boss::Title(r.nbt()?),
        4 => Boss::Style(r.var()?, r.var()?),
        5 => Boss::Flags(r.u8()?),
        _ => return Err("unknown change of a boss bar".into()),
    })
}

/// How a score is written.
#[derive(Clone, Debug, PartialEq)]
pub enum NumberFormat {
    Blank,
    /// The style as an empty text.
    Styled(Nbt),
    Fixed(Nbt),
}

fn number_format(r: &mut Reader) -> Result<NumberFormat> {
    Ok(match r.var()? {
        0 => NumberFormat::Blank,
        1 => NumberFormat::Styled(r.nbt()?),
        2 => NumberFormat::Fixed(r.nbt()?),
        _ => return Err("unknown format of a score".into()),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Objective {
    pub title: Nbt,
    pub hearts: bool,
    pub format: Option<NumberFormat>,
}

/// `None` removes it.
pub(crate) fn objective(r: &mut Reader) -> Result<(String, Option<Objective>)> {
    let name = r.string()?;
    if r.u8()? == 1 {
        return Ok((name, None));
    }
    Ok((name, Some(Objective { title: r.nbt()?, hearts: r.var()? == 1, format: r.option(number_format)? })))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub owner: String,
    pub objective: String,
    pub value: i32,
    pub shown: Option<Nbt>,
    pub format: Option<NumberFormat>,
}

pub(crate) fn score(r: &mut Reader) -> Result<Score> {
    Ok(Score {
        owner: r.string()?,
        objective: r.string()?,
        value: r.var()?,
        shown: r.option(Reader::nbt)?,
        format: r.option(number_format)?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TeamLook {
    pub name: Nbt,
    pub prefix: Nbt,
    pub suffix: Nbt,
    /// One of the sixteen chat colours.
    pub color: Option<u8>,
    /// 0 always, 1 never, 2 hidden from other teams, 3 hidden from the own team.
    pub name_tags: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Team {
    Created(TeamLook, Vec<String>),
    Removed,
    Changed(TeamLook),
    Joined(Vec<String>),
    Left(Vec<String>),
}

fn team_look(r: &mut Reader) -> Result<TeamLook> {
    let name = r.nbt()?;
    if before(V26_2) {
        r.u8()?;
        let name_tags = r.var()?;
        r.var()?; // Whether members push each other.
        let color = u8::try_from(r.var()?).ok().filter(|c| *c < 16);
        return Ok(TeamLook { name, prefix: r.nbt()?, suffix: r.nbt()?, color, name_tags });
    }
    let (prefix, suffix) = (r.nbt()?, r.nbt()?);
    let name_tags = r.var()?;
    r.var()?; // Whether members push each other.
    let color = r.option(Reader::var)?.and_then(|c| u8::try_from(c).ok()).filter(|c| *c < 16);
    r.u8()?;
    Ok(TeamLook { name, prefix, suffix, color, name_tags })
}

pub(crate) fn team(r: &mut Reader) -> Result<Team> {
    Ok(match r.u8()? {
        0 => Team::Created(team_look(r)?, r.list(Reader::string)?),
        1 => Team::Removed,
        2 => Team::Changed(team_look(r)?),
        3 => Team::Joined(r.list(Reader::string)?),
        4 => Team::Left(r.list(Reader::string)?),
        _ => return Err("unknown change of a team".into()),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapSign {
    /// Id in the registry of map decorations.
    pub kind: u16,
    /// -128 to 127 from edge to edge.
    pub at: [i8; 2],
    /// In sixteenths of a turn.
    pub turn: u8,
    pub name: Option<Nbt>,
}

/// What has changed on a map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapChange {
    pub id: i32,
    pub signs: Option<Vec<MapSign>>,
    /// Left, top, width and the colours, row by row.
    pub part: Option<([usize; 3], Vec<u8>)>,
}

pub(crate) fn map(r: &mut Reader) -> Result<MapChange> {
    let id = r.var()?;
    r.u8()?; // How much of the world it shows.
    r.bool()?; // Locked.
    let signs = r.option(|r| {
        r.list(|r| {
            let kind = id16(r)?;
            let at = [r.u8()? as i8, r.u8()? as i8];
            Ok(MapSign { kind, at, turn: r.u8()? & 15, name: r.option(Reader::nbt)? })
        })
    })?;
    let width = usize::from(r.u8()?);
    let part = if width > 0 {
        let height = usize::from(r.u8()?);
        let (left, top) = (usize::from(r.u8()?), usize::from(r.u8()?));
        let colors = r.bytes()?;
        if left + width > 128 || top + height > 128 || colors.len() != width * height {
            return Err("a part beyond the edge of a map".into());
        }
        Some(([left, top, width], colors.to_vec()))
    } else {
        None
    };
    Ok(MapChange { id, signs, part })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub wants: [Option<Item>; 2],
    pub gives: Option<Item>,
    pub sold_out: bool,
    /// What the first item costs now, after discounts.
    pub price: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Offers {
    pub container: i32,
    pub offers: Vec<Offer>,
    pub level: i32,
    pub experience: i32,
    /// Whether the trader has levels at all.
    pub regular: bool,
}

fn cost(r: &mut Reader) -> Result<Item> {
    let (id, count) = (id16(r)?, r.var()?);
    let components = r.list(|r| {
        let kind = id16(r)?;
        let start = r.data;
        let value = component(r, kind)?;
        Ok((kind, value, start[..start.len() - r.data.len()].into()))
    })?;
    Ok(Item { id, count, components, removed: Vec::new() })
}

pub(crate) fn offers(r: &mut Reader) -> Result<Offers> {
    let container = r.var()?;
    let offers = r.list(|r| {
        let first = cost(r)?;
        let gives = Item::read(r)?;
        let second = r.option(cost)?;
        let sold_out = r.bool()?;
        r.i32()?; // Uses, and how many are possible.
        r.i32()?;
        r.i32()?; // Experience.
        let special = r.i32()?;
        let (factor, demand) = (r.f32()?, r.i32()?);
        let raised = (first.count as f32 * demand as f32 * factor).floor().max(0.0) as i32;
        let price = first.count.saturating_add(raised).saturating_add(special).clamp(1, 99);
        Ok(Offer { wants: [Some(first), second], gives, sold_out, price })
    })?;
    let (level, experience, regular) = (r.var()?, r.var()?, r.bool()?);
    r.bool()?; // Whether it fills up again.
    Ok(Offers { container, offers, level, experience, regular })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Writer;

    #[test]
    fn parts_of_maps_stay_on_the_map() {
        let packet = |left: u8, bytes: &[u8]| {
            let w = Writer(Vec::new()).var(5).u8(0).bool(false).bool(false).u8(2).u8(2).u8(left).u8(0);
            w.var(bytes.len() as i32).raw(bytes)
        };
        let good = map(&mut Reader::new(&packet(126, &[1, 2, 3, 4]).0)).unwrap();
        assert_eq!(good.part, Some(([126, 0, 2], vec![1, 2, 3, 4])));
        assert!(map(&mut Reader::new(&packet(127, &[1, 2, 3, 4]).0)).is_err());
        assert!(map(&mut Reader::new(&packet(0, &[1, 2, 3]).0)).is_err());
    }
}
