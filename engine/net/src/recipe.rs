//! Recipes as servers describe them for showing.

use crate::buf::{Reader, Result};
use crate::item::{Item, id16};
use crate::version::{V26_3, before};

/// What may lie in one place of a recipe.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Nothing,
    Item(Box<Item>),
    /// Any item of a tag.
    Tag(String),
    Any(Vec<Shown>),
}

impl Shown {
    fn read(r: &mut Reader, depth: u32) -> Result<Self> {
        if depth > 8 {
            return Err("a recipe within too many others".into());
        }
        let inner = |r: &mut Reader| Self::read(r, depth + 1);
        Ok(match r.var()? {
            0 | 1 => Self::Nothing,
            2 => inner(r)?,
            3 => {
                let shown = inner(r)?;
                r.var()?;
                shown
            }
            4 => Self::Item(Box::new(Item { id: id16(r)?, count: 1, ..Item::default() })),
            5 => Self::Item(Box::new(Item::template(r)?)),
            6 if before(V26_3) => Self::Tag(r.string()?),
            6 => match Items::read(r)? {
                Items::Tag(tag) => Self::Tag(tag),
                Items::These(ids) => {
                    Self::Any(ids.into_iter().map(|id| Self::Item(Box::new(Item { id, count: 1, ..Item::default() }))).collect())
                }
            },
            7 => {
                inner(r)?;
                inner(r)?
            }
            8 => {
                // shortcut: the item without its new trim. Show it once Frost draws trims on items.
                let shown = inner(r)?;
                inner(r)?;
                if r.var()? == 0 {
                    return Err("a trim that is described in the recipe itself".into());
                }
                shown
            }
            9 => {
                let shown = inner(r)?;
                inner(r)?;
                shown
            }
            10 => Self::Any(r.list(inner)?),
            // Of a mod. Frost makes the server of its worlds put the length in front.
            _ => {
                r.bytes()?;
                Self::Nothing
            }
        })
    }

    /// One item that stands for all.
    pub fn item(&self) -> Option<&Item> {
        match self {
            Self::Item(item) => Some(item),
            Self::Any(all) => all.iter().find_map(Self::item),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Items {
    Tag(String),
    These(Vec<u16>),
}

impl Items {
    fn read(r: &mut Reader) -> Result<Self> {
        Ok(match r.var()? {
            0 => Self::Tag(r.string()?),
            n if n > 0 && (n as usize - 1) <= r.data.len() => Self::These((1..n).map(|_| id16(r)).collect::<Result<_>>()?),
            _ => return Err("bad number of items".into()),
        })
    }
}

/// How a recipe looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    /// Columns and rows, if the places matter.
    pub size: Option<[usize; 2]>,
    /// Row by row, without fuel.
    pub needs: Vec<Shown>,
    pub result: Shown,
}

impl Recipe {
    pub(crate) fn read(r: &mut Reader) -> Result<Self> {
        let shown = |r: &mut Reader| Shown::read(r, 0);
        let mut size = None;
        let kind = r.var()?;
        let needs = match kind {
            0 => r.list(shown)?,
            1 => {
                let sides = [r.var()?, r.var()?];
                if !sides.iter().all(|s| (1..=3).contains(s)) {
                    return Err("recipe of an impossible size".into());
                }
                size = Some(sides.map(|s| s as usize));
                r.list(shown)?
            }
            2 => {
                let needs = vec![shown(r)?];
                shown(r)?; // The fuel.
                needs
            }
            3 => vec![shown(r)?],
            4 => vec![shown(r)?, shown(r)?, shown(r)?],
            // The same.
            _ => {
                r.bytes()?;
                return Ok(Self { size: None, needs: Vec::new(), result: Shown::Nothing });
            }
        };
        let result = shown(r)?;
        shown(r)?; // Where it is made.
        if kind == 2 {
            r.var()?; // Ticks.
            r.f32()?; // Experience.
        }
        Ok(Self { size, needs, result })
    }
}

/// A recipe that the player has found.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub id: i32,
    pub recipe: Recipe,
    /// In the `recipe_book_category` registry.
    pub category: usize,
    /// Those of one group are shown together.
    pub group: Option<i32>,
    /// The player has not seen it yet.
    pub new: bool,
    /// Of each one is used up.
    pub needs: Option<Vec<Items>>,
}

/// New recipes, and whether to tell the player about them.
pub(crate) fn known(r: &mut Reader) -> Result<(Vec<Known>, bool)> {
    let mut tell = false;
    let mut all = r.list(|r| {
        let (id, recipe) = (r.var()?, Recipe::read(r)?);
        let group = r.var()?.checked_sub(1).filter(|g| *g >= 0);
        let category = usize::try_from(r.var()?).map_err(|_| "id out of range")?;
        let needs = r.option(|r| r.list(Items::read))?;
        let flags = r.u8()?;
        tell |= flags & 1 != 0;
        Ok(Known { id, recipe, category, needs, group, new: flags & 2 != 0 })
    })?;
    // Those of mods for machines of their own, which are in their own books.
    all.retain(|k| k.recipe.result != Shown::Nothing);
    Ok((all, tell))
}

/// What a stonecutter makes of what.
pub(crate) fn stonecutter(r: &mut Reader) -> Result<Vec<(Items, Shown)>> {
    // Which items fit into which places. The server checks that.
    for _ in 0..r.count()? {
        r.string()?;
        r.list(id16)?;
    }
    r.list(|r| Ok((Items::read(r)?, Shown::read(r, 0)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_of_mods_do_not_hide_the_others() {
        // Number 7 of a kind that is unknown, with two bytes. Number 8 makes item 5 out of item 6.
        let unknown = [7, 9, 2, 88, 89, 0, 0, 0, 0];
        let usual = [8, 0, 1, 4, 6, 4, 5, 0, 0, 0, 0, 1];
        let bytes = [&[2][..], &unknown, &usual].concat();
        let (all, tell) = known(&mut Reader::new(&bytes)).unwrap();
        assert_eq!((all.len(), all[0].id, tell), (1, 8, true));
        assert_eq!(all[0].recipe.result.item().map(|i| i.id), Some(5));
    }

    #[test]
    fn endless_recipes_end_with_an_error() {
        assert!(Shown::read(&mut Reader { data: &[2; 100] }, 0).is_err());
        assert!(Items::read(&mut Reader { data: &[255, 255, 255, 255, 7] }).is_err());
        let shown = Shown::read(&mut Reader { data: &[9, 4, 7, 0] }, 0).unwrap();
        assert_eq!(shown.item().map(|i| i.id), Some(7));
    }

    #[test]
    fn a_new_recipe_is_read() {
        // Two of anything of a tag above each other make item 9, in a group, with a note.
        let place = [6, 0, 1, b't'];
        let shaped = [&[1, 7, 1, 1, 2, 2][..], &place, &place, &[5, 9, 4, 0, 0, 0]].concat();
        let rest = [3, 2, 1, 2, 0, 1, b't', 2, 5, 1, 99];
        let bytes = [shaped, rest.to_vec()].concat();
        let mut r = Reader { data: &bytes };
        let (all, tell) = known(&mut r).unwrap();
        assert_eq!((r.data, tell, all.len()), (&[99][..], true, 1));
        assert_eq!((all[0].id, all[0].category, all[0].recipe.size), (7, 2, Some([1, 2])));
        assert_eq!((all[0].group, all[0].new), (Some(2), false));
        assert_eq!(all[0].recipe.needs, [Shown::Tag("t".into()), Shown::Tag("t".into())]);
        assert_eq!(all[0].recipe.result.item().map(|i| (i.id, i.count)), Some((9, 4)));
        assert_eq!(all[0].needs, Some(vec![Items::Tag("t".into()), Items::These(vec![5])]));
    }
}
