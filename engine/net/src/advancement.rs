//! What players can achieve, and how far this one is.

use std::collections::HashMap;

use crate::buf::{Reader, Result};
use crate::item::Item;
use crate::nbt::Nbt;
use crate::version::{V26_3, before};

/// How an advancement is shown. Those without it only give recipes or are for data packs.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub title: Nbt,
    pub description: Nbt,
    pub icon: Item,
    /// 0 a task, 1 a challenge, 2 a goal.
    pub frame: i32,
    /// Whether the player is told about it.
    pub toast: bool,
    /// Not shown before it is reached.
    pub hidden: bool,
    /// Column and row in its tree.
    pub place: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Advancement {
    pub parent: Option<String>,
    pub display: Option<Display>,
    /// Of each group one condition is needed.
    pub needs: Vec<Vec<String>>,
}

impl Advancement {
    fn read(r: &mut Reader) -> Result<Self> {
        let parent = r.option(Reader::string)?;
        let mut display = r.option(|r| {
            let (title, description, icon, frame) = (r.nbt()?, r.nbt()?, Item::template(r)?, r.var()?);
            let flags = r.i32()?;
            if flags & 1 != 0 {
                r.string()?; // The picture behind the tree.
            }
            let (toast, hidden) = (flags & 2 != 0, flags & 4 != 0);
            let place = if before(V26_3) { [r.f32()?, r.f32()?] } else { [0.0; 2] };
            Ok(Display { title, description, icon, frame, toast, hidden, place })
        })?;
        let needs = r.list(|r| r.list(Reader::string))?;
        r.bool()?; // Whether Mojang is told.
        // Also there for those that are not shown.
        if !before(V26_3) {
            let place = [r.f32()?, r.f32()?];
            if let Some(display) = &mut display {
                display.place = place;
            }
        }
        Ok(Self { parent, display, needs })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Advancements {
    /// Everything before is forgotten.
    pub reset: bool,
    pub added: Vec<(String, Advancement)>,
    pub removed: Vec<String>,
    /// For each advancement its conditions, and which of them are met.
    pub progress: Vec<(String, HashMap<String, bool>)>,
    /// Whether to tell the player what is new.
    pub tell: bool,
}

pub(crate) fn read(r: &mut Reader) -> Result<Advancements> {
    Ok(Advancements {
        reset: r.bool()?,
        added: r.list(|r| Ok((r.string()?, Advancement::read(r)?)))?,
        removed: r.list(Reader::string)?,
        progress: r.list(|r| {
            let id = r.string()?;
            Ok((id, r.list(|r| Ok((r.string()?, r.option(Reader::i64)?.is_some())))?.into_iter().collect()))
        })?,
        tell: r.bool()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_follow_what_is_needed() {
        let text = [8, 0, 1, b't'];
        let shown = [&[1, 1, b'b', 1, 1, b'a', 1][..], &text, &text, &[5, 1, 0, 0, 1], &[0, 0, 0, 6]].concat();
        let rest = [&[1, 1, 1, b'x', 1][..], &1.0_f32.to_be_bytes(), &2.5_f32.to_be_bytes()].concat();
        let progress = [&[0, 1, 1, b'b', 2, 1, b'x', 1][..], &[0; 8], &[1, b'y', 0, 1]].concat();
        let bytes = [vec![0], shown, rest, progress, vec![99]].concat();
        let mut r = Reader::new(&bytes);
        let all = read(&mut r).unwrap();
        assert_eq!(r.data, [99]);
        let (id, advancement) = &all.added[0];
        let display = advancement.display.as_ref().unwrap();
        assert_eq!((id.as_str(), advancement.parent.as_deref(), display.place), ("b", Some("a"), [1.0, 2.5]));
        assert_eq!((display.icon.id, display.frame, display.toast, display.hidden), (5, 1, true, true));
        assert_eq!((all.progress[0].1["x"], all.progress[0].1["y"], all.tell), (true, false, true));
    }
}
