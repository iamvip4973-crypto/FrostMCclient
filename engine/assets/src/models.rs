//! Block models, turned into finished surfaces for every block state.

use std::collections::HashMap;
use std::ops::Range;

use frost_world::BlockTable;
use glam::{Mat3, Vec3};
use serde_json::{Map, Value};

use crate::pack::{Pack, local};
use crate::sprites::{Pass, Sprites};

/// In the order of the protocol's numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Direction {
    pub const ALL: [Self; 6] = [Self::Down, Self::Up, Self::North, Self::South, Self::West, Self::East];

    pub fn normal(self) -> [i32; 3] {
        match self {
            Self::Down => [0, -1, 0],
            Self::Up => [0, 1, 0],
            Self::North => [0, 0, -1],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::East => [1, 0, 0],
        }
    }

    pub fn opposite(self) -> Self {
        Self::ALL[self as usize ^ 1]
    }

    fn vector(self) -> Vec3 {
        Vec3::from_array(self.normal().map(|v| v as f32))
    }

    /// Where the texture's right and down point on this side of a block.
    fn texture_axes(self) -> [Vec3; 2] {
        match self {
            Self::Down => [Vec3::X, Vec3::NEG_Z],
            Self::Up => [Vec3::X, Vec3::Z],
            Self::North => [Vec3::NEG_X, Vec3::NEG_Y],
            Self::South => [Vec3::X, Vec3::NEG_Y],
            Self::West => [Vec3::Z, Vec3::NEG_Y],
            Self::East => [Vec3::NEG_Z, Vec3::NEG_Y],
        }
    }

    /// The side a vector points to most.
    fn nearest(v: Vec3) -> Self {
        Self::ALL.into_iter().max_by(|a, b| v.dot(a.vector()).total_cmp(&v.dot(b.vector()))).unwrap_or(Self::Up)
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        let names = ["down", "up", "north", "south", "west", "east"];
        names.iter().position(|n| *n == name).map(|i| Self::ALL[i])
    }
}

/// A finished surface. Corners go top left, bottom left, bottom right, top right, seen from its front.
#[derive(Clone, Debug)]
pub struct Quad {
    /// In blocks.
    pub corners: [Vec3; 4],
    /// 0 to 1 within the layer.
    pub uv: [[f32; 2]; 4],
    pub layer: u16,
    pub pass: Pass,
    /// Not drawn when the neighbour on this side hides it.
    pub cull: Option<Direction>,
    /// The side it faces most, for light.
    pub facing: Direction,
    /// Lies exactly in the plane of a side. Slanted surfaces are drawn from everywhere.
    pub aligned: bool,
    /// The side whose brightness it has.
    pub shade: Direction,
    pub tint: Option<u8>,
    /// Shows soft shadows in corners.
    pub occlusion: bool,
    pub emission: u8,
}

/// One of several looks, chosen by position.
#[derive(Clone, Debug)]
pub struct Part {
    total_weight: u32,
    choices: Box<[(u32, Range<u32>)]>,
}

#[derive(Default)]
pub struct Models {
    quads: Vec<Quad>,
    states: Vec<Box<[Part]>>,
    /// Water still, water flowing, lava still, lava flowing.
    pub fluids: [u16; 4],
    /// Texture of the particles, by state. Fluids of mods look like it, because how they are drawn is only in the mod's code.
    pub particles: Vec<u16>,
    /// The one for flowing, by the texture of a mod's fluid that stands still.
    pub flowing: HashMap<u16, u16>,
}

impl Models {
    /// Parts of the model of a state. `random` picks among the variants.
    pub fn quads(&self, state: u16, random: u32) -> impl Iterator<Item = &Quad> {
        let parts = self.states.get(usize::from(state)).map_or(&[][..], |parts| parts);
        parts.iter().flat_map(move |part| {
            let mut rest = random % part.total_weight.max(1);
            let choice = part.choices.iter().find(|(weight, _)| {
                let found = rest < *weight;
                rest = rest.wrapping_sub(*weight);
                found
            });
            let range = choice.map_or(0..0, |(_, range)| range.start as usize..range.end as usize);
            &self.quads[range]
        })
    }

    pub fn load(pack: &mut Pack, table: &BlockTable) -> (Self, Sprites) {
        let sprites = Sprites::new(pack.finest_block());
        let mut baker = Baker { pack, sprites, files: HashMap::new(), baked: HashMap::new(), out: Self::default() };
        let mut start = 0;
        while start < table.states.len() {
            let block = table.states[start].block;
            let count = table.states[start..].iter().take_while(|s| s.block == block).count();
            let name = &table.blocks[usize::from(block)].name;
            let json = baker.pack.json(&format!("blockstates/{name}.json")).unwrap_or_default();
            for id in start..start + count {
                let properties: Vec<_> = table.properties[id].split(',').filter_map(|p| p.split_once('=')).collect();
                let applied = select(&json, &properties);
                // Blocks that shine have no soft shadows on themselves.
                let occlusion = table.states[id].light == 0;
                let particle = applied.first().map_or(0, |a| baker.particle(a));
                if table.states[id].foreign_fluid
                    && let Some(first) = applied.first()
                {
                    baker.flowing(first, particle);
                }
                let parts = applied.iter().map(|a| baker.part(a, occlusion)).collect();
                baker.out.states.push(parts);
                baker.out.particles.push(particle);
            }
            start += count;
        }
        for (i, name) in ["water_still", "water_flow", "lava_still", "lava_flow"].iter().enumerate() {
            baker.out.fluids[i] = baker.sprites.sprite(baker.pack, &format!("block/{name}"), &mut [[0.0; 2]; 4]).layer;
        }
        (baker.out, baker.sprites)
    }
}

/// The models a state consists of: one of `variants`, or every matching case of `multipart`.
fn select<'a>(json: &'a Value, properties: &[(&str, &str)]) -> Vec<&'a Value> {
    let has = |key: &str, value: &str| properties.iter().any(|(k, v)| *k == key && value.split('|').any(|x| x == *v));
    if let Some(variants) = json.get("variants").and_then(Value::as_object) {
        let matches = |key: &str| key.split(',').filter_map(|p| p.split_once('=')).all(|(k, v)| has(k, v));
        return variants.iter().find(|(key, _)| matches(key)).map(|(_, v)| v).into_iter().collect();
    }
    fn holds(when: &Value, has: &impl Fn(&str, &str) -> bool) -> bool {
        let Some(when) = when.as_object() else {
            return false;
        };
        when.iter().all(|(key, value)| match (key.as_str(), value) {
            ("OR", Value::Array(cases)) => cases.iter().any(|c| holds(c, has)),
            ("AND", Value::Array(cases)) => cases.iter().all(|c| holds(c, has)),
            (key, Value::String(value)) => has(key, value),
            (key, value) => has(key, &value.to_string()),
        })
    }
    let cases = json.get("multipart").and_then(Value::as_array).into_iter().flatten();
    cases.filter(|c| c.get("when").is_none_or(|w| holds(w, &has))).filter_map(|c| c.get("apply")).collect()
}

/// A model file merged with its parents.
#[derive(Clone, Default)]
pub(crate) struct Model {
    pub textures: Map<String, Value>,
    pub elements: Vec<Value>,
    pub occlusion: Option<bool>,
    /// How items are held, by the kind of view.
    pub display: Map<String, Value>,
    /// Lit from the front in the interface, as flat things are.
    pub front_light: bool,
    /// Made from flat pictures, without elements.
    pub flat: bool,
}

pub(crate) fn model(pack: &mut Pack, files: &mut HashMap<String, Model>, id: &str, depth: u32) -> Model {
    let id = local(id);
    if let Some(model) = files.get(id) {
        return model.clone();
    }
    if id == "builtin/generated" {
        return Model { flat: true, ..Model::default() };
    }
    let json = pack.json(&format!("models/{id}.json")).unwrap_or_default();
    let parent = json.get("parent").and_then(Value::as_str).filter(|_| depth < 32);
    let mut model = parent.map_or_else(Model::default, |p| self::model(pack, files, p, depth + 1));
    if let Some(textures) = json.get("textures").and_then(Value::as_object) {
        model.textures.extend(textures.clone());
    }
    if let Some(elements) = json.get("elements").and_then(Value::as_array) {
        model.elements.clone_from(elements);
        model.flat = false;
    }
    if let Some(display) = json.get("display").and_then(Value::as_object) {
        model.display.extend(display.clone());
    }
    if let Some(light) = json.get("gui_light").and_then(Value::as_str) {
        model.front_light = light == "front";
    }
    model.occlusion = json.get("ambientocclusion").and_then(Value::as_bool).or(model.occlusion);
    files.insert(id.to_owned(), model.clone());
    model
}

struct Baker<'a> {
    pack: &'a mut Pack,
    sprites: Sprites,
    files: HashMap<String, Model>,
    /// The same model in the same position is stored once.
    baked: HashMap<(String, [i64; 3], bool, bool), Range<u32>>,
    out: Models,
}

impl Baker<'_> {
    fn model(&mut self, id: &str) -> Model {
        model(self.pack, &mut self.files, id, 0)
    }

    fn particle(&mut self, apply: &Value) -> u16 {
        let first = apply.get(0).unwrap_or(apply);
        let model = self.model(first["model"].as_str().unwrap_or_default());
        let Some((texture, _)) = texture(&model.textures, "#particle") else {
            return 0;
        };
        self.sprites.sprite(self.pack, texture, &mut [[0.0; 2]; 4]).layer
    }

    /// Finds the texture for flowing by its usual names.
    fn flowing(&mut self, apply: &Value, still: u16) {
        let model = self.model(apply.get(0).unwrap_or(apply)["model"].as_str().unwrap_or_default());
        let Some((texture, _)) = texture(&model.textures, "#particle") else { return };
        let names = ["flow", "flowing"].map(|to| texture.replace("still", to));
        let found = names.iter().find(|n| *n != texture && self.pack.read(&format!("textures/{n}.png")).is_some());
        if let Some(name) = found {
            let flowing = self.sprites.sprite(self.pack, name, &mut [[0.0; 2]; 4]).layer;
            self.out.flowing.insert(still, flowing);
        }
    }

    fn part(&mut self, apply: &Value, occlusion: bool) -> Part {
        let choices = apply.as_array().map_or(std::slice::from_ref(apply), Vec::as_slice);
        let choices: Box<[_]> = choices
            .iter()
            .map(|choice| {
                let weight = choice.get("weight").and_then(Value::as_u64).unwrap_or(1).min(1 << 16) as u32;
                (weight, self.place(choice, occlusion))
            })
            .collect();
        Part { total_weight: choices.iter().map(|c| c.0).sum(), choices }
    }

    fn place(&mut self, choice: &Value, occlusion: bool) -> Range<u32> {
        let id = choice["model"].as_str().unwrap_or_default();
        let turn = ["x", "y", "z"].map(|axis| choice.get(axis).and_then(Value::as_i64).unwrap_or(0));
        let lock = choice.get("uvlock").and_then(Value::as_bool).unwrap_or(false);
        let key = (id.to_owned(), turn, lock, occlusion);
        if let Some(range) = self.baked.get(&key) {
            return range.clone();
        }
        let model = self.model(id);
        let start = self.out.quads.len() as u32;
        let [x, y, z] = turn.map(|t| -(t as f32).to_radians());
        let turn = Mat3::from_rotation_y(y) * Mat3::from_rotation_x(x) * Mat3::from_rotation_z(z);
        let occlusion = occlusion && model.occlusion.unwrap_or(true);
        for element in &model.elements {
            for (name, face) in element.get("faces").and_then(Value::as_object).into_iter().flatten() {
                let quad = Direction::parse(name).and_then(|side| self.quad(&model, element, side, face, turn, lock));
                self.out.quads.extend(quad.map(|quad| Quad { occlusion, ..quad }));
            }
        }
        let range = start..self.out.quads.len() as u32;
        self.baked.insert(key, range.clone());
        range
    }

    fn quad(&mut self, model: &Model, element: &Value, side: Direction, face: &Value, turn: Mat3, lock: bool) -> Option<Quad> {
        let (corners, mut uv) = face_shape(element, side, face)?;
        let axes = side.texture_axes();
        let corners = corners.map(|c| (turn * (c / 16.0 - 0.5)) + 0.5);
        let corners = corners.map(|c| {
            // Rotations leave tiny errors, which would open gaps between blocks.
            let fine = (c * 16384.0).round() / 16384.0;
            if (fine - c).abs().max_element() < 1e-5 { fine } else { c }
        });
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero();
        let facing = Direction::nearest(normal);
        if lock {
            let new_axes = Direction::nearest(turn * side.vector()).texture_axes();
            let [right, down] = axes.map(|a| turn * a);
            uv = uv.map(|[u, v]| {
                let place = right * (u - 0.5) + down * (v - 0.5);
                new_axes.map(|axis| place.dot(axis) + 0.5)
            });
        }
        uv = uv.map(|c| c.map(|v| v.clamp(0.0, 1.0)));

        let (texture, translucent) = texture(&model.textures, face.get("texture")?.as_str()?)?;
        let sprite = self.sprites.sprite(self.pack, texture, &mut uv);
        let pass = match sprite.pass {
            _ if translucent => Pass::Translucent,
            Pass::Cutout if self.sprites.is_opaque(sprite, &uv) => Pass::Solid,
            pass => pass,
        };
        let turned = |name: Option<&Value>| {
            name.and_then(Value::as_str).and_then(Direction::parse).map(|d| Direction::nearest(turn * d.vector()))
        };
        Some(Quad {
            corners,
            uv,
            layer: sprite.layer,
            pass,
            cull: turned(face.get("cullface")),
            facing,
            aligned: normal.dot(facing.vector()) > 0.9999,
            shade: turned(element.get("shade_direction_override")).unwrap_or(facing),
            tint: face.get("tintindex").and_then(Value::as_u64).and_then(|t| t.try_into().ok()),
            occlusion: true,
            emission: element.get("light_emission").and_then(Value::as_u64).unwrap_or(0).min(15) as u8,
        })
    }
}

/// Corners of a side of an element in sixteenths of a block, and the texture there, 0 to 1.
pub(crate) fn face_shape(element: &Value, side: Direction, face: &Value) -> Option<([Vec3; 4], [[f32; 2]; 4])> {
    let (from, to) = (vector(&element["from"])?, vector(&element["to"])?);
    let axes = side.texture_axes();
    let coordinates = match face.get("uv").and_then(numbers::<4>) {
        Some(uv) => uv,
        None => {
            // The part of the texture that lies where the element is.
            let along = |axis: Vec3| {
                let (a, b) = ((from - 8.0).dot(axis) + 8.0, (to - 8.0).dot(axis) + 8.0);
                [a.min(b), a.max(b)]
            };
            let ([u1, u2], [v1, v2]) = (along(axes[0]), along(axes[1]));
            [u1, v1, u2, v2]
        }
    };
    let [u1, v1, u2, v2] = coordinates.map(|v| v / 16.0);
    let texture_corners = [[u1, v1], [u1, v2], [u2, v2], [u2, v1]];
    let quarter_turns = face.get("rotation").and_then(Value::as_i64).unwrap_or(0) / 90;
    let uv: [[f32; 2]; 4] = std::array::from_fn(|i| texture_corners[(i as i64 + quarter_turns).rem_euclid(4) as usize]);

    let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
    let corners = [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)];
    let mut corners = corners.map(|(u, v)| middle + half * (axes[0] * u + axes[1] * v + side.vector()));
    if let Some(rotation) = element.get("rotation") {
        let (matrix, origin) = element_rotation(rotation)?;
        corners = corners.map(|c| matrix * (c - origin) + origin);
    }
    Some((corners, uv))
}

pub(crate) fn numbers<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let list: Vec<f32> = value.as_array()?.iter().map(|v| v.as_f64().map(|v| v as f32)).collect::<Option<_>>()?;
    list.try_into().ok()
}

pub(crate) fn vector(value: &Value) -> Option<Vec3> {
    numbers(value).map(Vec3::from_array)
}

fn element_rotation(rotation: &Value) -> Option<(Mat3, Vec3)> {
    let origin = vector(rotation.get("origin")?)?;
    let radians = |key: &str| rotation.get(key).and_then(Value::as_f64).map_or(0.0, |v| v.to_radians() as f32);
    let Some(axis) = rotation.get("axis").and_then(Value::as_str) else {
        let [x, y, z] = ["x", "y", "z"].map(radians);
        return Some((Mat3::from_rotation_z(z) * Mat3::from_rotation_y(y) * Mat3::from_rotation_x(x), origin));
    };
    let angle = radians("angle");
    // "rescale" stretches the element so that it fills the block again.
    let stretch = if rotation.get("rescale").and_then(Value::as_bool) == Some(true) { 1.0 / angle.cos() } else { 1.0 };
    let (matrix, scale) = match axis {
        "x" => (Mat3::from_rotation_x(angle), Vec3::new(1.0, stretch, stretch)),
        "y" => (Mat3::from_rotation_y(angle), Vec3::new(stretch, 1.0, stretch)),
        "z" => (Mat3::from_rotation_z(angle), Vec3::new(stretch, stretch, 1.0)),
        _ => return None,
    };
    Some((Mat3::from_diagonal(scale) * matrix, origin))
}

/// Follows `#name` references to a texture, and tells whether the model wants it drawn as see-through.
pub(crate) fn texture<'a>(textures: &'a Map<String, Value>, reference: &str) -> Option<(&'a str, bool)> {
    let mut value = textures.get(reference.strip_prefix('#').unwrap_or(reference))?;
    for _ in 0..32 {
        let id = value.as_str().or_else(|| value.get("sprite")?.as_str())?;
        match id.strip_prefix('#') {
            Some(name) => value = textures.get(name)?,
            None => {
                return Some((local(id), value.get("force_translucent").and_then(Value::as_bool) == Some(true)));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn states_choose_their_models() {
        let variants = json!({"variants": {"half=top": 1, "facing=east,half=bottom": 2}});
        assert_eq!(select(&variants, &[("facing", "east"), ("half", "bottom")]), [&json!(2)]);
        let multipart = json!({"multipart": [
            {"apply": 1},
            {"when": {"north": "true", "amount": "2|3"}, "apply": 2},
            {"when": {"OR": [{"north": "false"}, {"AND": [{"north": "true"}, {"amount": "4"}]}]}, "apply": 3},
        ]});
        assert_eq!(select(&multipart, &[("north", "true"), ("amount", "3")]), [&json!(1), &json!(2)]);
        assert_eq!(select(&multipart, &[("north", "true"), ("amount", "4")]), [&json!(1), &json!(3)]);
    }

    #[test]
    fn every_side_faces_outwards() {
        for side in Direction::ALL {
            let [right, down] = side.texture_axes();
            assert_eq!(down.cross(right), side.vector(), "{side:?}");
        }
    }
}
