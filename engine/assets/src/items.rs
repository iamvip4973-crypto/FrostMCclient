//! Models of items: which one an item has at the moment, and its surfaces.

use std::collections::HashMap;
use std::rc::Rc;

use glam::{Mat4, Quat, Vec3};
use serde_json::Value;

use crate::models::{Direction, Model, face_shape, model, numbers, texture, vector};
use crate::pack::local;
use crate::{Image, Pack};

/// Where an item is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    ThirdPersonRight,
    ThirdPersonLeft,
    FirstPersonRight,
    FirstPersonLeft,
    Interface,
    Ground,
    Head,
    Fixed,
}

impl View {
    pub fn name(self) -> &'static str {
        match self {
            Self::ThirdPersonRight => "thirdperson_righthand",
            Self::ThirdPersonLeft => "thirdperson_lefthand",
            Self::FirstPersonRight => "firstperson_righthand",
            Self::FirstPersonLeft => "firstperson_lefthand",
            Self::Interface => "gui",
            Self::Ground => "ground",
            Self::Head => "head",
            Self::Fixed => "fixed",
        }
    }

    fn left(self) -> Option<Self> {
        match self {
            Self::ThirdPersonLeft => Some(Self::ThirdPersonRight),
            Self::FirstPersonLeft => Some(Self::FirstPersonRight),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ItemQuad {
    /// In blocks.
    pub corners: [Vec3; 4],
    /// 0 to 1 within the texture.
    pub uv: [[f32; 2]; 4],
    /// For [`ItemModels::texture`].
    pub texture: u16,
    pub normal: Vec3,
    pub tint: Option<u8>,
    pub emission: u8,
}

/// A model that an item consists of.
#[derive(Debug, Default)]
pub struct ItemPart {
    pub quads: Vec<ItemQuad>,
    /// Drawn like the block or mob that it describes: chests, heads, shields and so on.
    pub special: Option<Value>,
    pub tints: Vec<Value>,
    pub front_light: bool,
    display: HashMap<String, [Vec3; 3]>,
}

impl ItemPart {
    /// From the model, a block with a corner at the origin, to the hand, the ground and so on.
    pub fn place(&self, view: View) -> Mat4 {
        let own = self.display.get(view.name());
        let values = own.or_else(|| self.display.get(view.left()?.name()));
        let [mut turn, mut shift, scale] = values.copied().unwrap_or([Vec3::ZERO, Vec3::ZERO, Vec3::ONE]);
        if view.left().is_some() {
            shift.x = -shift.x;
            (turn.y, turn.z) = (-turn.y, -turn.z);
        }
        let turn = turn * (std::f32::consts::PI / 180.0);
        let turn = Quat::from_rotation_x(turn.x) * Quat::from_rotation_y(turn.y) * Quat::from_rotation_z(turn.z);
        Mat4::from_scale_rotation_translation(scale, turn, shift) * Mat4::from_translation(Vec3::splat(-0.5))
    }
}

/// Reads models when they are needed for the first time.
#[derive(Default)]
pub struct ItemModels {
    files: HashMap<String, Model>,
    definitions: HashMap<String, Rc<Value>>,
    parts: HashMap<String, Rc<ItemPart>>,
    textures: Vec<String>,
}

impl ItemModels {
    /// Path of a texture below `textures/`, without its ending.
    pub fn texture(&self, id: u16) -> &str {
        self.textures.get(usize::from(id)).map_or("", String::as_str)
    }

    /// The models of an item, each with a change of its place. `ask` answers what a model wants to know about the item: a
    /// flag, a word or a number.
    pub fn parts(&mut self, pack: &mut Pack, item: &str, ask: &dyn Fn(&Value) -> Option<Value>) -> Vec<(Rc<ItemPart>, Mat4)> {
        let definition = match self.definitions.get(item) {
            Some(known) => Rc::clone(known),
            None => {
                let json = Rc::new(pack.json(&format!("items/{}.json", local(item))).unwrap_or_default());
                self.definitions.insert(item.to_owned(), Rc::clone(&json));
                json
            }
        };
        let mut chosen = Vec::new();
        choose(&definition["model"], ask, Mat4::IDENTITY, &mut chosen, 0);
        chosen.into_iter().map(|(node, place)| (self.part(pack, node), place)).collect()
    }

    fn part(&mut self, pack: &mut Pack, node: &Value) -> Rc<ItemPart> {
        // The text of the whole description, because the same model comes with several colours and places.
        let key = node.to_string();
        if let Some(part) = self.parts.get(&key) {
            return Rc::clone(part);
        }
        let special = local(node["type"].as_str().unwrap_or_default()) == "special";
        let file = node[if special { "base" } else { "model" }].as_str().unwrap_or_default();
        let model = model(pack, &mut self.files, file, 0);
        let display = model.display.iter().map(|(view, value)| {
            let read = |key: &str, default| value.get(key).and_then(vector).unwrap_or(default);
            let shift = read("translation", Vec3::ZERO).clamp(Vec3::splat(-80.0), Vec3::splat(80.0)) / 16.0;
            (view.clone(), [read("rotation", Vec3::ZERO), shift, read("scale", Vec3::ONE).min(Vec3::splat(4.0))])
        });
        let part = ItemPart {
            display: display.collect(),
            front_light: model.front_light,
            special: special.then(|| node["model"].clone()),
            tints: node["tints"].as_array().cloned().unwrap_or_default(),
            quads: if special {
                Vec::new()
            } else if model.flat {
                self.flat(pack, &model)
            } else {
                self.solid(&model)
            },
        };
        let part = Rc::new(part);
        self.parts.insert(key, Rc::clone(&part));
        part
    }

    fn texture_id(&mut self, name: &str) -> u16 {
        let known = self.textures.iter().position(|t| t == name);
        known.unwrap_or_else(|| {
            self.textures.push(name.to_owned());
            self.textures.len() - 1
        }) as u16
    }

    fn solid(&mut self, model: &Model) -> Vec<ItemQuad> {
        let mut quads = Vec::new();
        for element in &model.elements {
            for (side, face) in element["faces"].as_object().into_iter().flatten() {
                let shape = Direction::parse(side).and_then(|side| face_shape(element, side, face));
                let texture = face["texture"].as_str().and_then(|name| texture(&model.textures, name));
                let (Some((corners, uv)), Some((texture, _))) = (shape, texture) else { continue };
                let corners = corners.map(|c| c / 16.0);
                quads.push(ItemQuad {
                    corners,
                    uv,
                    texture: self.texture_id(texture),
                    normal: (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero(),
                    tint: face["tintindex"].as_u64().and_then(|t| t.try_into().ok()),
                    emission: element["light_emission"].as_u64().unwrap_or(0).min(15) as u8,
                });
            }
        }
        quads
    }

    /// A picture that is one sixteenth of a block thick.
    fn flat(&mut self, pack: &mut Pack, model: &Model) -> Vec<ItemQuad> {
        let mut quads = Vec::new();
        for layer in 0..8 {
            let Some((name, _)) = texture(&model.textures, &format!("layer{layer}")) else { break };
            let Some(image) = pack.read(&format!("textures/{}.png", painted(name).0)).and_then(|png| Image::decode(&png)) else {
                break;
            };
            let id = self.texture_id(name);
            quads.extend(extrude(&image).into_iter().map(|(corners, uv, normal)| ItemQuad {
                corners,
                uv,
                texture: id,
                normal,
                tint: Some(layer),
                emission: 0,
            }));
        }
        quads
    }
}

type Surface = ([Vec3; 4], [[f32; 2]; 4], Vec3);

/// Front, back and an edge wherever the picture ends.
fn extrude(image: &Image) -> Vec<Surface> {
    // shortcut: the first picture of an animated texture stands for all.
    let (width, height) = (image.width, image.height.min(image.width));
    let place = |x: usize, y: usize, z: f32| Vec3::new(x as f32 / width as f32, 1.0 - y as f32 / height as f32, z);
    let texture = |x: usize, y: usize| [x as f32 / width as f32, y as f32 / height as f32];
    let (front, back) = (8.5 / 16.0, 7.5 / 16.0);
    let ends = [(0, 0), (0, height), (width, height), (width, 0)];
    let mut out = vec![
        (ends.map(|(x, y)| place(x, y, front)), ends.map(|(x, y)| texture(x, y)), Vec3::Z),
        (
            [3, 2, 1, 0].map(|i| place(ends[i].0, ends[i].1, back)),
            [3, 2, 1, 0].map(|i| texture(ends[i].0, ends[i].1)),
            Vec3::NEG_Z,
        ),
    ];
    let filled = |x: usize, y: usize| x < width && y < height && image.at(x, y)[3] > 0;
    // Runs of pixels with the same open side share an edge.
    for (normal, across) in [(Vec3::Y, false), (Vec3::NEG_Y, false), (Vec3::NEG_X, true), (Vec3::X, true)] {
        let (lines, length) = if across { (width, height) } else { (height, width) };
        let ahead = normal.x > normal.y;
        for line in 0..lines {
            let at = |along: usize| if across { (line, along) } else { (along, line) };
            let open = |along: usize| {
                let (x, y) = at(along);
                let (nx, ny) = (x.wrapping_add_signed(normal.x as isize), y.wrapping_add_signed(-normal.y as isize));
                along < length && filled(x, y) && !filled(nx, ny)
            };
            let mut start = 0;
            while start < length {
                if !open(start) {
                    start += 1;
                    continue;
                }
                let end = (start..=length).find(|&i| !open(i)).unwrap_or(length);
                let edge = line + usize::from(ahead);
                let point = |along: usize, z| if across { place(edge, along, z) } else { place(along, edge, z) };
                let pixel = |along: usize, side: f32| {
                    let [line, along] = [line as f32 + side, along as f32];
                    let [x, y] = if across { [line, along] } else { [along, line] };
                    [x / width as f32, y / height as f32]
                };
                let corners = [point(start, back), point(start, front), point(end, front), point(end, back)];
                out.push((corners, [pixel(start, 0.1), pixel(start, 0.9), pixel(end, 0.9), pixel(end, 0.1)], normal));
                start = end;
            }
        }
    }
    out
}

fn transformation(json: &Value) -> Option<Mat4> {
    if let Some(rows) = numbers::<16>(json) {
        return Some(Mat4::from_cols_array(&rows).transpose());
    }
    let turn = |key: &str| json.get(key).and_then(numbers::<4>).map_or(Quat::IDENTITY, Quat::from_array);
    let read = |key: &str, default| json.get(key).and_then(vector).unwrap_or(default);
    let start = Mat4::from_rotation_translation(turn("left_rotation"), read("translation", Vec3::ZERO));
    Some(start * Mat4::from_scale(read("scale", Vec3::ONE)) * Mat4::from_quat(turn("right_rotation")))
}

/// Follows the conditions of an item's description down to its models.
fn choose<'a>(node: &'a Value, ask: &dyn Fn(&Value) -> Option<Value>, place: Mat4, out: &mut Vec<(&'a Value, Mat4)>, depth: u32) {
    if depth > 32 {
        return;
    }
    let place = node.get("transformation").and_then(transformation).map_or(place, |t| place * t);
    let mut follow = |node: &'a Value| choose(node, ask, place, out, depth + 1);
    match local(node["type"].as_str().unwrap_or_default()) {
        "composite" => node["models"].as_array().into_iter().flatten().for_each(follow),
        "condition" => {
            let holds = ask(node).and_then(|v| v.as_bool()) == Some(true);
            follow(&node[if holds { "on_true" } else { "on_false" }]);
        }
        "select" => {
            let value = ask(node);
            let fits = |when: &Value| value.as_ref().is_some_and(|v| v == when || when.as_array().is_some_and(|w| w.contains(v)));
            let case = node["cases"].as_array().into_iter().flatten().find(|c| fits(&c["when"]));
            follow(case.map_or(&node["fallback"], |c| &c["model"]));
        }
        "range_dispatch" => {
            let value = ask(node).and_then(|v| v.as_f64()).unwrap_or(0.0) * node["scale"].as_f64().unwrap_or(1.0);
            let entries = node["entries"].as_array().into_iter().flatten();
            let reached = entries.filter_map(|e| Some((e["threshold"].as_f64()?, &e["model"]))).filter(|e| e.0 <= value);
            follow(reached.max_by(|a, b| a.0.total_cmp(&b.0)).map_or(&node["fallback"], |e| e.1));
        }
        "model" | "special" => out.push((node, place)),
        // `bundle/selected_item` is left to the interface, which draws the item inside itself.
        _ => {}
    }
}

/// The picture and the palette that a texture is made of. `trims/items/boots_trim_gold` has no file of its own.
pub fn painted(name: &str) -> (&str, Option<&str>) {
    let trim = name.starts_with("trims/items/").then(|| name.split_once("_trim_")).flatten();
    trim.map_or((name, None), |(form, palette)| (&name[..form.len() + "_trim".len()], Some(palette)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_bow_changes_while_it_is_drawn() {
        let leaf = |name: &str| json!({"type": "minecraft:model", "model": name});
        let bow = json!({"type": "minecraft:condition", "property": "minecraft:using_item", "on_false": leaf("rest"), "on_true": {
            "type": "minecraft:range_dispatch", "property": "minecraft:use_duration", "scale": 0.05, "fallback": leaf("0"),
            "entries": [{"threshold": 0.65, "model": leaf("1")}, {"threshold": 0.9, "model": leaf("2")}]}});
        for (ticks, expected) in [(None, "rest"), (Some(3), "0"), (Some(14), "1"), (Some(40), "2")] {
            let ask = |node: &Value| match node["property"].as_str()? {
                "minecraft:using_item" => Some(ticks.is_some().into()),
                _ => ticks.map(Value::from),
            };
            let mut out = Vec::new();
            choose(&bow, &ask, Mat4::IDENTITY, &mut out, 0);
            assert_eq!(out, [(&leaf(expected), Mat4::IDENTITY)]);
        }
    }

    #[test]
    fn a_picture_gets_an_edge_around_it() {
        let mut image = Image { width: 4, height: 4, rgba: vec![[0; 4]; 16] };
        // Three pixels in the form of an L.
        for i in [5, 9, 10] {
            image.rgba[i] = [255; 4];
        }
        let quads = extrude(&image);
        assert_eq!(quads.len(), 2 + 2 + 1 + 1 + 2, "front, back, up, down, left, right");
        for (corners, _, normal) in quads {
            let drawn = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize();
            assert!(drawn.dot(normal).abs() > 0.999, "{normal}");
        }
    }
}
