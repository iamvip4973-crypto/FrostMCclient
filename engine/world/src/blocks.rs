//! Facts about every block state, read from the file that `prepare/FrostPrepare.java` writes on the player's computer.

use std::collections::HashMap;

use serde_json::Value;

/// Bits of [`State::flags`], in the order `FrostPrepare` writes them.
pub mod flags {
    pub const AIR: u16 = 1;
    /// Has faces that can hide the neighbour's.
    pub const OCCLUDES: u16 = 2;
    /// A full opaque cube.
    pub const SOLID: u16 = 4;
    pub const SHAPE_BLOCKS_LIGHT: u16 = 8;
    pub const EMISSIVE: u16 = 16;
    pub const REPLACEABLE: u16 = 32;
    pub const NEEDS_TOOL: u16 = 64;
    /// Drawn at a random offset, like grass.
    pub const OFFSET: u16 = 128;
    pub const BLOCK_ENTITY: u16 = 256;
    pub const CONDUCTOR: u16 = 512;
    /// A piston breaks it.
    pub const POPS: u16 = 1024;
    /// A piston can push it, but nothing can pull it.
    pub const PUSH_ONLY: u16 = 2048;
    pub const IMMOVABLE: u16 = 4096;
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Fluid {
    #[default]
    None,
    Water,
    Lava,
}

/// What a face with a tint index is multiplied with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tint {
    Color([u8; 3]),
    Grass,
    Foliage,
    DryFoliage,
    Water,
}

#[derive(Clone, Debug)]
pub struct State {
    pub block: u16,
    pub flags: u16,
    pub light: u8,
    pub dampening: u8,
    pub collision: u16,
    pub outline: u16,
    pub occlusion: u16,
    /// One bit per direction (down, up, north, south, west, east): hidden behind the same state.
    pub same_culls: u8,
    /// How bright the block leaves the corners next to it: 1 for air, 0.2 for a full cube.
    pub shade: f32,
    /// Negative for unbreakable.
    pub hardness: f32,
    /// Drawn from its JSON model, not only by a block entity.
    pub has_model: bool,
    pub fluid: Fluid,
    /// 8 for a source or falling fluid.
    pub fluid_amount: u8,
    /// A mod's own fluid, which moves whoever is in it like water does.
    pub foreign_fluid: bool,
    pub tints: Box<[Tint]>,
}

impl State {
    pub fn is(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub name: String,
    pub friction: f32,
    pub speed_factor: f32,
    pub jump_factor: f32,
    pub bounce: f32,
    /// A click can do something, such as opening it.
    pub interactive: bool,
    /// Name in the `block_sound_set` registry.
    pub sounds: String,
    /// The state in which it usually is.
    pub usual: u16,
}

/// `[min x, min y, min z, max x, max y, max z]` in blocks.
pub type Aabb = [f64; 6];

#[derive(Debug, Default)]
pub struct BlockTable {
    pub states: Vec<State>,
    /// `facing=north,half=top`, sorted by name.
    pub properties: Vec<String>,
    pub blocks: Vec<Block>,
    pub shapes: Vec<Vec<Aabb>>,
    /// By shape and direction, which of the 16x16 cells of that side it fills.
    sides: Vec<[[u16; 16]; 6]>,
    first_state: HashMap<String, u16>,
}

impl BlockTable {
    pub fn parse(json: &str) -> Result<Self, String> {
        let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        Self::from_json(&root).ok_or_else(|| "blocks.json does not have the expected form".to_owned())
    }

    fn from_json(root: &Value) -> Option<Self> {
        let float = |v: &Value| v.as_f64().map(|v| v as f32);
        let mut table = Self::default();
        for row in root["blocks"].as_array()? {
            table.blocks.push(Block {
                name: row[0].as_str()?.to_owned(),
                friction: float(&row[1])?,
                speed_factor: float(&row[2])?,
                jump_factor: float(&row[3])?,
                bounce: float(&row[4])?,
                interactive: row[5].as_bool()?,
                sounds: row[6].as_str()?.to_owned(),
                usual: row[7].as_u64().map_or(0, |v| v as u16),
            });
        }
        for shape in root["shapes"].as_array()? {
            let edges: Vec<f64> = shape.as_array()?.iter().map(Value::as_f64).collect::<Option<_>>()?;
            let boxes = edges.as_chunks::<6>().0.to_vec();
            table.sides.push(std::array::from_fn(|side| filled(&boxes, side)));
            table.shapes.push(boxes);
        }
        for row in root["states"].as_array()? {
            let int = |i: usize| row[i].as_u64().and_then(|v| u16::try_from(v).ok());
            let state = State {
                block: int(0)?,
                flags: int(2)?,
                light: int(3)? as u8,
                dampening: int(4)? as u8,
                collision: int(5)?,
                outline: int(6)?,
                occlusion: int(7)?,
                same_culls: int(8)? as u8,
                shade: float(&row[9])?,
                hardness: float(&row[10])?,
                has_model: row[11] == "MODEL",
                fluid: match row[12].as_str()? {
                    "" => Fluid::None,
                    "lava" | "flowing_lava" => Fluid::Lava,
                    _ => Fluid::Water,
                },
                fluid_amount: int(13)? as u8,
                foreign_fluid: row[12].as_str()?.contains(':'),
                tints: row[14].as_array()?.iter().map(tint).collect::<Option<_>>()?,
            };
            let in_range = usize::from(state.block) < table.blocks.len()
                && [state.collision, state.outline, state.occlusion].iter().all(|&s| usize::from(s) < table.shapes.len());
            if !in_range {
                return None;
            }
            let id = u16::try_from(table.states.len()).ok()?;
            table.first_state.entry(table.blocks[usize::from(state.block)].name.clone()).or_insert(id);
            table.states.push(state);
            table.properties.push(row[1].as_str()?.to_owned());
        }
        Some(table)
    }

    /// Unknown ids count as air: the server may only send ids of its own version, but it is not trusted.
    pub fn state(&self, id: u16) -> &State {
        self.states.get(usize::from(id)).unwrap_or(&self.states[0])
    }

    pub fn block(&self, id: u16) -> &Block {
        &self.blocks[usize::from(self.state(id).block)]
    }

    /// Whether `neighbor` completely hides the side of `state` that points to it (down, up, north, south, west, east).
    pub fn hides(&self, neighbor: u16, state: u16, side: usize) -> bool {
        let (state, neighbor) = (self.state(state), self.state(neighbor));
        if neighbor.is(flags::SOLID) {
            return true;
        }
        if neighbor.block == state.block && state.same_culls >> side & 1 != 0 {
            return true;
        }
        if !neighbor.is(flags::OCCLUDES) {
            return false;
        }
        let cover = &self.sides[usize::from(neighbor.occlusion)][side ^ 1];
        let own = if state.is(flags::OCCLUDES) { self.sides[usize::from(state.occlusion)][side] } else { [u16::MAX; 16] };
        let own = if own == [0; 16] { [u16::MAX; 16] } else { own };
        own.iter().zip(cover).all(|(own, cover)| own & !cover == 0)
    }

    /// Whether the shapes of two neighbours close the opening between them, seen from the first.
    pub fn blocks_light(&self, from: u16, to: u16, side: usize) -> bool {
        let cover = |state: u16, side: usize| {
            let state = self.state(state);
            if state.is(flags::OCCLUDES) && state.is(flags::SHAPE_BLOCKS_LIGHT) {
                self.sides[usize::from(state.occlusion)][side]
            } else {
                [0; 16]
            }
        };
        cover(from, side).iter().zip(cover(to, side ^ 1)).all(|(a, b)| a | b == u16::MAX)
    }

    pub fn collision(&self, id: u16) -> &[Aabb] {
        &self.shapes[usize::from(self.state(id).collision)]
    }

    pub fn outline(&self, id: u16) -> &[Aabb] {
        &self.shapes[usize::from(self.state(id).outline)]
    }

    /// The value of a property such as `facing`.
    pub fn property(&self, id: u16, name: &str) -> Option<&str> {
        let all = self.properties.get(usize::from(id))?;
        all.split(',').find_map(|p| p.split_once('=').filter(|(key, _)| *key == name).map(|(_, value)| value))
    }

    /// The same block with another value of a property.
    pub fn with(&self, id: u16, name: &str, value: &str) -> u16 {
        let change = |p: &str| if p.split('=').next() == Some(name) { format!("{name}={value}") } else { p.to_owned() };
        let wanted = self.properties[usize::from(id)].split(',').map(change).collect::<Vec<_>>().join(",");
        let block = self.state(id).block;
        // All states of a block are next to each other.
        let first = self.first_state.get(&self.blocks[usize::from(block)].name).map_or(0, |f| usize::from(*f));
        let mut states = (first..self.states.len()).take_while(|i| self.states[*i].block == block);
        states.find(|i| self.properties[*i] == wanted).map_or(id, |i| i as u16)
    }

    /// Whether nothing is open on this side of a block for whoever stands on it or leans against it.
    pub fn is_full(&self, id: u16, side: usize) -> bool {
        self.sides[usize::from(self.state(id).collision)][side] == [u16::MAX; 16]
    }

    /// From `minecraft:name` or `name[key=value,…]`. Properties that are not named are the usual ones.
    pub fn read_state(&self, text: &str) -> Option<u16> {
        let text = text.strip_prefix("minecraft:").unwrap_or(text);
        let (name, properties) = text.trim_end_matches(']').split_once('[').unwrap_or((text, ""));
        let usual = self.block(self.find(name)?).usual;
        let pairs = properties.split(',').filter_map(|p| p.split_once('='));
        Some(pairs.fold(usual, |id, (key, value)| self.with(id, key, value)))
    }

    /// The first state of a block, which is not always its default one.
    pub fn find(&self, name: &str) -> Option<u16> {
        self.first_state.get(name).copied()
    }
}

fn tint(value: &Value) -> Option<Tint> {
    Some(match value.as_str() {
        None => {
            let [_, r, g, b] = u32::try_from(value.as_u64()?).ok()?.to_be_bytes();
            Tint::Color([r, g, b])
        }
        Some("grass") => Tint::Grass,
        Some("foliage") => Tint::Foliage,
        Some("dry_foliage") => Tint::DryFoliage,
        Some("water") => Tint::Water,
        _ => return None,
    })
}

fn filled(boxes: &[Aabb], side: usize) -> [u16; 16] {
    let axis = [1, 1, 2, 2, 0, 0][side];
    let (a, b) = [(1, 2), (0, 2), (0, 1)][axis];
    let mut cells = [0; 16];
    for area in boxes {
        let touches = if side.is_multiple_of(2) { area[axis] <= 0.0 } else { area[axis + 3] >= 1.0 };
        if !touches {
            continue;
        }
        let inside = |axis: usize, cell: usize| area[axis] * 16.0 <= cell as f64 && area[axis + 3] * 16.0 >= cell as f64 + 1.0;
        for (_, cells) in cells.iter_mut().enumerate().filter(|(row, _)| inside(b, *row)) {
            *cells |= (0..16).filter(|&c| inside(a, c)).fold(0, |bits, c| bits | 1 << c);
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Air, stone, a lower slab, glass.
    fn table() -> BlockTable {
        let state = |block: u8, flags: u8, shape: u8, same: u8| {
            format!(r#"[{block},"",{flags},0,0,{shape},{shape},{shape},{same},1,1,"MODEL","",0,[]]"#)
        };
        let states = [state(0, 1, 0, 0), state(1, 6, 1, 0), state(2, 2, 2, 0), state(3, 0, 0, 63)].join(",");
        let blocks = ["air", "stone", "slab", "glass"].map(|n| format!(r#"["{n}",0.6,1,1,0,false,""]"#)).join(",");
        BlockTable::parse(&format!(r#"{{"blocks":[{blocks}],"states":[{states}],"shapes":[[],[0,0,0,1,1,1],[0,0,0,1,0.5,1]]}}"#))
            .unwrap()
    }

    #[test]
    fn neighbors_hide_only_what_they_cover() {
        let t = table();
        assert!(t.hides(1, 2, 2) && t.hides(2, 2, 4), "a slab is hidden by stone and by a slab beside it");
        assert!(!t.hides(2, 1, 4), "a slab covers half of the stone beside it");
        assert!(t.hides(2, 1, 1) && !t.hides(2, 1, 0), "a slab covers the stone below it, not the one above it");
        assert!(t.hides(3, 3, 0) && !t.hides(3, 1, 0), "glass hides only glass");
        assert!(!t.hides(0, 1, 0));
    }
}
