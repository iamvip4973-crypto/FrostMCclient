//! Vertices as shader packs want them: with everything that they may ask for, and not packed together.

use frost_shaders::{ShaderPack, numbered};
use frost_world::BlockTable;
use glam::{Vec2, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Corner {
    pub position: [f32; 3],
    pub color: [u8; 4],
    pub normal: [i8; 4],
    /// Where u grows, and on which side v does.
    pub tangent: [i8; 4],
    pub uv: [f32; 2],
    /// The middle of the quad on the picture.
    pub middle: [f32; 2],
    /// Block and sky light, 0 to 240.
    pub light: [i16; 2],
    /// The pack's number for the block, and 1 for water and lava.
    pub block: [i16; 2],
    /// From here to the middle of the block, in 1/64 blocks.
    pub to_middle: [i8; 4],
}

impl Corner {
    /// From the light of the sky and of blocks, 0 to 255.
    pub fn light([sky, block]: [u8; 2]) -> [i16; 2] {
        [block, sky].map(|l| (u16::from(l) * 240 / 255) as i16)
    }
}

/// Works out what follows from the places and the picture.
pub fn finish(quad: &mut [Corner; 4]) {
    let at = quad.map(|c| Vec3::from_array(c.position));
    let uv = quad.map(|c| Vec2::from_array(c.uv));
    let normal = (at[2] - at[0]).cross(at[3] - at[1]).normalize_or(Vec3::Y);
    // Along the diagonals, because a side may have no length.
    let (a, b) = (at[2] - at[0], at[3] - at[1]);
    let (ua, ub) = (uv[2] - uv[0], uv[3] - uv[1]);
    let turn = ua.x * ub.y - ub.x * ua.y;
    let along = |x: f32, y: f32| ((a * y - b * x) * turn.signum()).normalize_or_zero();
    let tangent = along(ua.y, ub.y) + Vec3::ZERO;
    let tangent = if tangent == Vec3::ZERO { normal.any_orthonormal_vector() } else { tangent };
    let down = (b * ua.x - a * ub.x) * turn.signum();
    let side = if tangent.cross(normal).dot(down) < 0.0 { -127 } else { 127 };
    let middle = (uv.iter().sum::<Vec2>() / 4.0).to_array();
    let small = |v: Vec3, w: i8| {
        let [x, y, z] = v.to_array().map(|v| (v * 127.0).round() as i8);
        [x, y, z, w]
    };
    for corner in quad {
        (corner.normal, corner.tangent, corner.middle) = (small(normal, 0), small(tangent, side), middle);
    }
}

/// All pictures of blocks side by side on one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sheet {
    /// Edge of one picture in pixels.
    pub size: usize,
    pub columns: usize,
    pub rows: usize,
}

impl Sheet {
    pub fn new(size: usize, count: usize) -> Self {
        let columns = count.max(1).next_power_of_two();
        let columns = 1 << columns.ilog2().div_ceil(2);
        Self { size, columns, rows: count.div_ceil(columns).max(1).next_power_of_two() }
    }

    pub fn pixels(self) -> [usize; 2] {
        [self.columns * self.size, self.rows * self.size]
    }

    /// Pixels from the upper left corner.
    pub fn corner(self, layer: usize) -> [usize; 2] {
        [layer % self.columns * self.size, layer / self.columns * self.size]
    }

    /// From a place on one picture, 0 to 1, to one on the sheet.
    pub fn place(self, layer: u16, [u, v]: [f32; 2]) -> [f32; 2] {
        let layer = usize::from(layer);
        [((layer % self.columns) as f32 + u) / self.columns as f32, ((layer / self.columns) as f32 + v) / self.rows as f32]
    }
}

/// What the pack wants to know about blocks.
#[derive(Debug)]
pub struct Shading {
    pub sheet: Sheet,
    /// The pack's number for each state of a block, -1 without one.
    pub blocks: Vec<i16>,
    /// Sides are darker by their direction, as they are without a pack.
    pub old_light: bool,
    /// The shade in corners goes into the alpha of the colour.
    pub open_apart: bool,
}

impl Shading {
    pub fn new(pack: &ShaderPack, table: &BlockTable, size: usize, count: usize) -> Self {
        let named = numbered(&pack.properties("block.properties"), "block.");
        let mut by_name = std::collections::HashMap::<&str, Vec<_>>::new();
        for (number, block) in &named {
            by_name.entry(&block.name).or_default().push((*number, block));
        }
        let number = |state: usize| {
            let block = &table.blocks[usize::from(table.states[state].block)];
            let name = if block.name.contains(':') { block.name.clone() } else { format!("minecraft:{}", block.name) };
            let value = |key: &str| {
                let all = table.properties[state].split(',').filter_map(|p| p.split_once('='));
                all.into_iter().find(|(k, _)| *k == key).map(|(_, v)| v)
            };
            let fits = by_name.get(name.as_str()).into_iter().flatten().find(|(_, b)| b.fits(&name, value));
            fits.map_or(-1, |(number, _)| *number as i16)
        };
        let properties = pack.properties("shaders.properties");
        let is = |key: &str| properties.get(key) == Some("true");
        Self {
            sheet: Sheet::new(size, count),
            blocks: (0..table.states.len()).map(number).collect(),
            old_light: is("oldLighting"),
            open_apart: is("separateAo"),
        }
    }

    pub(crate) fn finish(&self, quad: &mut [Corner; 4], state: u16, fluid: bool, block: [i32; 3]) {
        finish(quad);
        let number = self.blocks.get(usize::from(state)).copied().unwrap_or(-1);
        let middle = Vec3::from_array(block.map(|v| v as f32 + 0.5));
        for corner in quad {
            corner.block = [number, if fluid { 1 } else { -1 }];
            let [x, y, z] = ((middle - Vec3::from_array(corner.position)) * 64.0).to_array().map(|v| v.round() as i8);
            corner.to_middle = [x, y, z, 0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_floor_has_its_picture_the_right_way_round() {
        // Upper side of a block: u goes east, v goes south.
        let places = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let mut quad = places.map(|[x, z]| Corner { position: [x, 1.0, z], uv: [x / 4.0, z / 4.0], ..Corner::default() });
        finish(&mut quad);
        assert_eq!((quad[0].normal, quad[0].tangent, quad[0].middle), ([0, 127, 0, 0], [127, 0, 0, 127], [0.125, 0.125]));
        // The same with the picture mirrored.
        quad.iter_mut().for_each(|c| c.uv[0] = -c.uv[0]);
        finish(&mut quad);
        assert_eq!(quad[0].tangent, [-127, 0, 0, -127]);
    }

    #[test]
    fn all_pictures_have_room() {
        for count in [1, 2, 3, 5, 1000, 1025, 4096] {
            let sheet = Sheet::new(16, count);
            assert!(sheet.columns * sheet.rows >= count, "{sheet:?}");
        }
        assert_eq!(Sheet::new(16, 1000), Sheet { size: 16, columns: 32, rows: 32 });
        assert_eq!(Sheet::new(16, 8).place(5, [0.5, 1.0]), [1.5 / 4.0, 1.0]);
    }
}
