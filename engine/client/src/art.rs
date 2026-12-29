//! Turns mobs, items and blocks into quads for the drawing layer.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use frost_assets::{Direction, Image, ItemModels, ItemPart, Pack, Pass, View, painted};
use frost_net::{Item, Nbt, V26_3, before};
use frost_render::{Atlas, BRIGHT, Batch, GLINT, Look, Point, Rect, Scene};
use glam::{Mat4, Vec3};
use serde_json::{Value, json};

use crate::facts::{Facts, local, read};
use crate::files::Unifont;
use crate::font::Fonts;
use crate::skins::Skins;
use crate::text::Sheet;

type BoneQuad = ([(Vec3, [f32; 2]); 4], Vec3);

/// A part of a mob's body with its place on the part it hangs on.
#[derive(Debug)]
pub struct Bone {
    pub name: String,
    parent: Option<usize>,
    /// Position in sixteenths, turns around x, y and z, and size.
    pub pose: [f32; 9],
    /// For each quad four corners with their texture place, and the normal.
    quads: Vec<BoneQuad>,
}

/// Whether the place, turn or size changes, and the moments.
type Channel = (usize, Vec<[f32; 5]>);

/// Of each bone: whether it is the place, turn or size that changes, and per moment the time, the change, and 1 if the way to it is a curve.
#[derive(Debug, Default)]
pub struct Animation {
    length: f32,
    bones: HashMap<String, Vec<Channel>>,
}

impl Animation {
    fn read(json: &Value) -> Self {
        let channel = |channel: &Value| {
            let numbers = channel.as_array().into_iter().flatten().map(|v| v.as_f64().unwrap_or(0.0) as f32);
            let numbers: Vec<f32> = numbers.collect();
            let (what, moments) = numbers.split_first()?;
            Some(((*what as usize).min(2), moments.as_chunks::<5>().0.to_vec()))
        };
        let bones = json["parts"].as_object().into_iter().flatten();
        let bones = bones.map(|(name, all)| (name.clone(), all.as_array().into_iter().flatten().filter_map(channel).collect()));
        Self { length: json["length"].as_f64().unwrap_or(0.0) as f32, bones: bones.collect() }
    }

    /// Moves a bone as it is after so many seconds. Once it is over, it stays as it is at the end.
    pub fn pose(&self, bone: &str, seconds: f32, repeats: bool, weight: f32, p: &mut [f32; 9]) {
        let seconds = if repeats && self.length > 0.0 { seconds.rem_euclid(self.length) } else { seconds };
        for (what, moments) in self.bones.get(bone).into_iter().flatten() {
            let next = moments.partition_point(|m| m[0] <= seconds);
            let at = |i: usize| moments[i.min(moments.len() - 1)];
            if moments.is_empty() {
                continue;
            }
            let (from, to) = (at(next.saturating_sub(1)), at(next));
            let t = if to[0] > from[0] { ((seconds - from[0]) / (to[0] - from[0])).clamp(0.0, 1.0) } else { 0.0 };
            let (before, after) = (at(next.saturating_sub(2)), at(next + 1));
            for k in 0..3 {
                let [a, b, c, d] = [before, from, to, after].map(|m| m[k + 1]);
                let value = if to[4] > 0.0 {
                    // A Catmull-Rom curve.
                    0.5 * (2.0 * b
                        + (c - a) * t
                        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                        + (3.0 * b - a - 3.0 * c + d) * t.powi(3))
                } else {
                    b + (c - b) * t
                };
                p[what * 3 + k] += value * weight;
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct Skeleton {
    /// Parents come before their children. The first one is the whole body.
    pub bones: Vec<Bone>,
}

impl Skeleton {
    fn read(json: &Value) -> Self {
        fn add(json: &Value, name: &str, parent: Option<usize>, bones: &mut Vec<Bone>) {
            let numbers = |key: &str| json[key].as_array().into_iter().flatten().map(|v| v.as_f64().unwrap_or(0.0) as f32);
            let mut pose = [0.0; 9];
            pose.iter_mut().zip(numbers("pose")).for_each(|(to, from)| *to = from);
            let numbers: Vec<f32> = numbers("quads").collect();
            let quads = numbers.as_chunks::<23>().0.iter().map(|q| {
                let corner = |i: usize| (Vec3::new(q[i * 5], q[i * 5 + 1], q[i * 5 + 2]), [q[i * 5 + 3], q[i * 5 + 4]]);
                (std::array::from_fn(corner), Vec3::new(q[20], q[21], q[22]))
            });
            let me = bones.len();
            bones.push(Bone { name: name.to_owned(), parent, pose, quads: quads.collect() });
            for (name, child) in json["children"].as_object().into_iter().flatten() {
                add(child, name, Some(me), bones);
            }
        }
        let mut bones = Vec::new();
        add(json, "", None, &mut bones);
        Self { bones }
    }

    /// Where each bone is. `pose` may move them first.
    pub fn places(&self, root: Mat4, mut pose: impl FnMut(&Bone, &mut [f32; 9])) -> Vec<Mat4> {
        let mut places: Vec<Mat4> = Vec::with_capacity(self.bones.len());
        for bone in &self.bones {
            let mut values = bone.pose;
            pose(bone, &mut values);
            let [x, y, z, rx, ry, rz, sx, sy, sz] = values;
            let turn = Mat4::from_rotation_z(rz) * Mat4::from_rotation_y(ry) * Mat4::from_rotation_x(rx);
            let own = Mat4::from_translation(Vec3::new(x, y, z) / 16.0) * turn * Mat4::from_scale(Vec3::new(sx, sy, sz));
            places.push(bone.parent.map_or(root, |p| places[p]) * own);
        }
        places
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    pub fn draw(&self, places: &[Mat4], texture: Rect, paint: Paint, batch: &mut Batch) {
        for (bone, place) in self.bones.iter().zip(places) {
            bone.draw(*place, texture, paint, batch);
        }
    }
}

impl Bone {
    pub fn draw(&self, place: Mat4, texture: Rect, paint: Paint, batch: &mut Batch) {
        for (corners, normal) in &self.quads {
            let color = paint.shaded(place.transform_vector3(*normal));
            batch.quad(corners.map(|(at, uv)| Point {
                position: place.transform_point3(at / 16.0),
                uv: spot(texture, uv),
                color,
                light: paint.light,
                flags: paint.flags,
                hurt: paint.hurt,
                layer: 0,
            }));
        }
    }
}

pub fn spot(texture: Rect, [u, v]: [f32; 2]) -> [f32; 2] {
    [texture.x + u * texture.width * texture.zoom, texture.y + v * texture.height * texture.zoom]
}

#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub color: [u8; 4],
    pub light: [u8; 2],
    pub flags: u8,
    pub hurt: u8,
    /// Two lamps that make sides differ in brightness. `None` is the same from everywhere.
    pub lamps: Option<[Vec3; 2]>,
}

/// Where the light of the world comes from, for mobs and items.
pub const WORLD_LAMPS: [Vec3; 2] = [Vec3::new(0.16, 0.8, -0.57), Vec3::new(-0.16, 0.8, 0.57)];
/// The same for items in the interface, where y points down and z to the viewer: bright from above, dimmer from the left and
/// dimmest from the right.
pub const ICON_LAMPS: [Vec3; 2] = [Vec3::new(-0.24, -0.51, 1.11), Vec3::ZERO];

impl Paint {
    pub fn new(light: [u8; 2]) -> Self {
        Self { color: [255; 4], light: light.map(|l| l * 17), flags: 0, hurt: 0, lamps: Some(WORLD_LAMPS) }
    }

    pub fn tinted(self, color: [u8; 4]) -> Self {
        Self { color, ..self }
    }

    pub fn bright(self) -> Self {
        Self { flags: self.flags | BRIGHT, lamps: None, ..self }
    }

    pub fn enchanted(self) -> Self {
        Self { flags: self.flags | GLINT, ..self }
    }

    pub fn shaded(&self, normal: Vec3) -> [u8; 4] {
        let Some(lamps) = self.lamps else { return self.color };
        let normal = normal.normalize_or_zero();
        let strength = (0.4 + lamps.iter().map(|l| 0.6 * l.dot(normal).max(0.0)).sum::<f32>()).min(1.0);
        let [r, g, b, a] = self.color;
        let [r, g, b] = [r, g, b].map(|c| (f32::from(c) * strength) as u8);
        [r, g, b, a]
    }
}

pub fn rgb(color: i64) -> [u8; 4] {
    [(color >> 16) as u8, (color >> 8) as u8, color as u8, 255]
}

pub const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// Colours of dyed wool and the like.
pub fn dye(id: usize) -> [u8; 4] {
    const COLORS: [i64; 16] = [
        0xf9fffe, 0xf9801d, 0xc74ebd, 0x3ab3da, 0xfed83d, 0x80c71f, 0xf38baa, 0x474f52, 0x9d9d97, 0x169c9c, 0x8932b8, 0x3c44aa,
        0x835432, 0x5e7c16, 0xb02e26, 0x1d1d21,
    ];
    rgb(COLORS[id % 16])
}

/// What an item's look depends on besides the item.
#[derive(Clone, Copy, Debug, Default)]
pub struct Situation {
    /// Ticks since its use began.
    pub used: Option<f32>,
    /// A fishing rod whose hook is out.
    pub cast: bool,
}

pub struct Art {
    pack: Pack,
    items: ItemModels,
    skeletons: HashMap<String, Rc<Skeleton>>,
    /// The entity models that are not needed yet.
    models: Value,
    /// How creatures move, by `creature/NAME`.
    animations: HashMap<String, Rc<Animation>>,
    equipment: HashMap<String, Rc<Value>>,
    borders: HashMap<String, Option<f32>>,
    /// What moving pictures of items show, by the number of the picture.
    moving: HashMap<u16, Vec<(usize, u32)>>,
    /// Ticks so far, for these pictures.
    pub ticks: u64,
    clouds: Option<Rc<Vec<bool>>>,
    pub cloud_sides: crate::weather::Sides,
    /// Pictures of each kind of particle, by name.
    particles: HashMap<String, Rc<Vec<String>>>,
    /// Letters of Frost's own pages.
    pub fonts: Fonts,
    pub look: Arc<Look>,
    pub named: Rc<Named>,
    pub needles: crate::ways::Needles,
    pub skins: Skins,
}

/// What the server's registries say about pictures, by the numbers that items have.
#[derive(Debug, Default)]
pub struct Named {
    pub banners: Vec<String>,
    /// Name and palette of what armour is trimmed with.
    metals: Vec<(String, String)>,
    trims: Vec<String>,
}

impl Named {
    pub fn new<'a>(registry: impl Fn(&str) -> &'a [(String, Nbt)]) -> Self {
        let field = |entry: &Nbt, key: &str| entry.get(key).and_then(Nbt::str).map(local).unwrap_or_default().to_owned();
        let list = |name, key| registry(name).iter().map(|(_, e)| field(e, key)).collect();
        let metals = registry("trim_material").iter().map(|(id, e)| {
            let old = before(V26_3).then(|| format!("trim/{}", field(e, "asset_name")));
            (id.clone(), old.unwrap_or_else(|| field(e, "palette_id")))
        });
        let metals = metals.collect();
        Self { banners: list("banner_pattern", "asset_id"), metals, trims: list("trim_pattern", "asset_id") }
    }

    /// The patterns of a banner or shield with their dyes.
    pub fn patterns(&self, item: &Item) -> Vec<(String, usize)> {
        let layers = item.component("banner_patterns").map_or(&[][..], Nbt::list).iter().map(Nbt::list);
        let layer = |l: &[Nbt]| {
            // Either a number or the pattern itself.
            let own = || Some(local(l.first()?.list().first()?.str()?).to_owned());
            let known = l.first()?.int().and_then(|id| self.banners.get(usize::try_from(id).ok()?).cloned());
            Some((known.or_else(own)?, l.get(1)?.int()? as usize % 16))
        };
        layers.filter_map(layer).collect()
    }

    /// Name and palette of the material, and the pattern.
    pub fn trim(&self, item: &Item) -> Option<(String, String, String)> {
        let [metal, pattern] = item.component("trim")?.list() else { return None };
        let own = |v: &Nbt| Some(local(v.list().first()?.str()?).to_owned());
        let (name, palette) = match metal.int() {
            Some(id) => self.metals.get(usize::try_from(id).ok()?)?.clone(),
            None => (String::new(), own(metal)?),
        };
        let pattern = match pattern.int() {
            Some(id) => self.trims.get(usize::try_from(id).ok()?)?.clone(),
            None => own(pattern)?,
        };
        Some((name, palette, pattern))
    }
}

/// Gives a grey picture the colours of a palette in place of those of another.
fn repaint(mut image: Image, from: &Image, to: &Image) -> Image {
    for pixel in &mut image.rgba {
        let [r, g, b, a] = *pixel;
        if let Some(i) = from.rgba.iter().position(|p| p[..3] == [r, g, b])
            && let Some([r, g, b, own]) = to.rgba.get(i)
        {
            *pixel = [*r, *g, *b, (u16::from(a) * u16::from(*own) / 255) as u8];
        }
    }
    image
}

impl Art {
    pub fn new(pack: Pack, data: &Path, look: &Arc<Look>, letters: &Rc<Unifont>) -> Result<Self, String> {
        let json = |name: &str| match data.exists() {
            true => serde_json::from_str(&read(&data.join(name))?).map_err(|e| format!("{name}: {e}")),
            false => Ok(Value::Null),
        };
        let models = json("models.json")?;
        let animations = json("animations.json")?;
        let animations = animations.as_object().into_iter().flatten().map(|(n, a)| (n.clone(), Rc::new(Animation::read(a))));
        Ok(Self {
            pack,
            items: ItemModels::default(),
            skeletons: HashMap::new(),
            models,
            animations: animations.collect(),
            equipment: HashMap::new(),
            borders: HashMap::new(),
            clouds: None,
            cloud_sides: Default::default(),
            particles: HashMap::new(),
            moving: HashMap::new(),
            ticks: 0,
            fonts: Fonts::load(letters)?,
            look: Arc::clone(look),
            named: Rc::default(),
            needles: Default::default(),
            skins: Skins::default(),
        })
    }

    pub fn skeleton(&mut self, name: &str) -> Option<Rc<Skeleton>> {
        if let Some(known) = self.skeletons.get(name) {
            return Some(Rc::clone(known));
        }
        let json = self.models.get_mut(name)?.take();
        let skeleton = Rc::new(Skeleton::read(&json));
        self.skeletons.insert(name.to_owned(), Rc::clone(&skeleton));
        Some(skeleton)
    }

    pub fn animation(&self, name: &str) -> Option<Rc<Animation>> {
        self.animations.get(name).cloned()
    }

    /// A picture below `textures/`, or one that a player wears.
    pub fn texture(&mut self, atlas: &mut Atlas, name: &str) -> Option<Rect> {
        if name.starts_with("skin/") || name.starts_with("cape/") {
            return atlas.get(name, || self.skins.picture(name));
        }
        atlas.get_fine(name, || {
            let file = format!("textures/{name}.png");
            let image = Image::decode(&self.pack.read(&file)?)?;
            let usual = self.pack.usual_width(&file).unwrap_or(image.width).max(1);
            let zoom = image.width as f32 / usual as f32;
            Some((image, zoom))
        })
    }

    /// The letters of a font. Its description counts in pixels of this very picture.
    pub fn letters(&mut self, atlas: &mut Atlas, sheet: Sheet) -> Option<Rect> {
        let name = match sheet {
            Sheet::File(name) => name,
            Sheet::Own(letter, drawn) => return atlas.get(&format!("unifont {letter}"), || Some(drawn.image())),
        };
        atlas.get(&format!("{name} as letters"), || Image::decode(&self.pack.read(&format!("textures/{name}.png"))?))
    }

    pub fn fonts(&mut self) -> std::collections::BTreeMap<String, Vec<Value>> {
        self.pack.fonts()
    }

    /// A trim of armour in the colours of its material. Both are below `textures/`.
    pub fn trim(&mut self, atlas: &mut Atlas, picture: &str, palette: &str) -> Option<Rect> {
        atlas.get(&format!("{picture} in {palette}"), || {
            let mut read = |name: &str| Image::decode(&self.pack.read(&format!("textures/{name}.png"))?);
            let (base, own) = if before(V26_3) {
                (
                    "trims/color_palettes/trim_palette",
                    format!("trims/color_palettes/{}", local(palette).trim_start_matches("trim/")),
                )
            } else {
                ("palettes/trim_base", format!("palettes/{palette}"))
            };
            let (from, to) = (read(base)?, read(&own)?);
            Some(repaint(read(picture)?, &from, &to))
        })
    }

    /// The shade at the edges of the screen: how dark it is becomes how thick it is.
    pub fn shade(&mut self, atlas: &mut Atlas) -> Option<Rect> {
        atlas.get("misc/vignette as shade", || {
            let mut image = Image::decode(&self.pack.read("textures/misc/vignette.png")?)?;
            image.rgba.iter_mut().for_each(|p| *p = [255, 255, 255, p[0]]);
            Some(image)
        })
    }

    /// Width of the border of a picture whose middle may be stretched.
    pub fn border(&mut self, name: &str) -> Option<f32> {
        if let Some(known) = self.borders.get(name) {
            return *known;
        }
        let json = self.pack.json(&format!("textures/{name}.png.mcmeta")).unwrap_or_default();
        let border = &json["gui"]["scaling"]["border"];
        let border = border.as_f64().or(border["left"].as_f64()).map(|b| b as f32);
        self.borders.insert(name.to_owned(), border);
        border
    }

    pub fn particle(&mut self, name: &str) -> Rc<Vec<String>> {
        if let Some(known) = self.particles.get(name) {
            return Rc::clone(known);
        }
        let json = self.pack.json(&format!("particles/{name}.json")).unwrap_or_default();
        let list = json["textures"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let list = Rc::new(list.map(|t| format!("particle/{}", local(t))).collect::<Vec<_>>());
        self.particles.insert(name.to_owned(), Rc::clone(&list));
        list
    }

    /// Where clouds are, on a map of 256 by 256 cells.
    pub fn clouds(&mut self) -> Option<Rc<Vec<bool>>> {
        if self.clouds.is_none() {
            let image = Image::decode(&self.pack.read("textures/environment/clouds.png")?)?;
            let cells = (0..256 * 256).map(|i| image.at(i % 256 * image.width / 256, i / 256 * image.height / 256)[3] > 10);
            self.clouds = Some(Rc::new(cells.collect()));
        }
        self.clouds.clone()
    }

    pub fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.pack.read(path)
    }

    /// This file of Minecraft and of every mod.
    pub fn every_json(&mut self, path: &str) -> Vec<Value> {
        self.pack.every_json(path)
    }

    /// Pictures of a piece of clothing for a kind of body.
    pub fn equipment(&mut self, asset: &str) -> Rc<Value> {
        if let Some(known) = self.equipment.get(asset) {
            return Rc::clone(known);
        }
        let json = Rc::new(self.pack.json(&format!("equipment/{}.json", local(asset))).unwrap_or_default());
        self.equipment.insert(asset.to_owned(), Rc::clone(&json));
        json
    }

    pub fn parts(&mut self, facts: &Facts, item: &Item, view: View, situation: Situation) -> Vec<(Rc<ItemPart>, Mat4)> {
        let kind = facts.item(item.id);
        let name = item.component("item_model").and_then(Nbt::str).unwrap_or(&kind.name);
        let ask = |node: &Value| {
            Some(match local(node["property"].as_str()?) {
                "display_context" => json!(view.name()),
                "using_item" => json!(situation.used.is_some()),
                "use_duration" => json!(situation.used?),
                "crossbow/pull" => json!(situation.used? / 25.0),
                "use_cycle" => json!(situation.used? % node["period"].as_f64()? as f32),
                "fishing_rod/cast" => json!(situation.cast),
                "time" if node["source"] == "daytime" => json!(self.needles.time),
                "time" => json!(self.needles.lost),
                "compass" => json!(self.needles.compass(node["target"].as_str()?, item)),
                "custom_model_data" => {
                    let kind = match local(node["type"].as_str()?) {
                        "range_dispatch" => 0,
                        "condition" => 1,
                        _ => 2,
                    };
                    let at = node["index"].as_u64().unwrap_or(0) as usize;
                    match item.component("custom_model_data")?.list().get(kind)?.list().get(at)? {
                        Nbt::Float(number) => json!(number),
                        Nbt::Int(flag) => json!(*flag != 0),
                        other => json!(other.str()?),
                    }
                }
                "context_dimension" => json!(self.needles.dimension),
                "charge_type" => {
                    let loaded = item.component("charged_projectiles")?.list().first()?;
                    let rocket = loaded
                        .list()
                        .first()
                        .and_then(Nbt::int)
                        .is_some_and(|id| facts.item(id as u16).name == "firework_rocket");
                    json!(if rocket { "rocket" } else { "arrow" })
                }
                "has_component" => json!(item.component(local(node["component"].as_str()?)).is_some()),
                "broken" => {
                    let damage = item.component("damage").and_then(Nbt::int).unwrap_or(0);
                    json!(damage + 1 >= facts.component(item, "max_damage").as_i64()?)
                }
                "block_state" => {
                    let wanted = node["block_state_property"].as_str()?;
                    let states = item.component("block_state")?.list().iter().map(Nbt::list);
                    json!(states.into_iter().find(|s| s[0].str() == Some(wanted))?[1].str()?)
                }
                "local_time" => json!(crate::sky::month_and_day()),
                "trim_material" => json!(self.named.trim(item)?.0),
                // shortcut: what a bundle has selected is not shown in it.
                _ => return None,
            })
        };
        self.items.parts(&mut self.pack, name, &ask)
    }

    /// The colour that a part of a model gets for this item.
    fn tint(facts: &Facts, item: &Item, tint: &Value) -> Option<[u8; 4]> {
        let default = |key: &str| tint[key].as_i64().map(rgb);
        match local(tint["type"].as_str()?) {
            "constant" => default("value"),
            "dye" => item.component("dyed_color").and_then(Nbt::int).map(rgb).or_else(|| default("default")),
            // The usual colour of grass in a plain.
            "grass" => Some(rgb(0x7cbd6b)),
            "potion" => {
                let own = item.component("potion_contents");
                let custom = own.and_then(|p| p.list().get(1)).and_then(Nbt::int);
                let potion = own.and_then(|p| p.list().first()).and_then(Nbt::int);
                let named = potion.map(|id| potion_color(facts.name("potion", id)));
                custom.map(rgb).or(named).or_else(|| default("default"))
            }
            "custom_model_data" => {
                let at = tint["index"].as_u64().unwrap_or(0) as usize;
                let own = item.component("custom_model_data").and_then(|d| d.list().get(3)?.list().get(at)?.int());
                own.map(rgb).or_else(|| default("default"))
            }
            "firework" => default("default"),
            "map_color" => default("default"),
            _ => default("default"),
        }
    }

    /// Draws an item whose middle is at the origin of `place`.
    #[allow(clippy::too_many_arguments)]
    pub fn item(
        &mut self,
        atlas: &mut Atlas,
        facts: &Facts,
        item: &Item,
        view: View,
        how: Situation,
        place: Mat4,
        paint: Paint,
        batch: &mut Batch,
    ) {
        let paint = if has_glint(facts, item) { paint.enchanted() } else { paint };
        for (part, own) in self.parts(facts, item, view, how) {
            let place = place * part.place(view) * own;
            if let Some(special) = &part.special {
                self.special(atlas, special, item, place, paint, batch);
                continue;
            }
            for quad in &part.quads {
                let Some(texture) = self.items_texture(atlas, quad.texture) else { continue };
                let tint = quad.tint.and_then(|t| part.tints.get(usize::from(t))).and_then(|t| Self::tint(facts, item, t));
                let paint = tint.map_or(paint, |t| paint.tinted(multiply(paint.color, t)));
                let color = paint.shaded(place.transform_vector3(quad.normal));
                batch.quad(std::array::from_fn(|i| Point {
                    position: place.transform_point3(quad.corners[i]),
                    uv: spot(texture, quad.uv[i]),
                    color,
                    light: [paint.light[0], paint.light[1].max(quad.emission * 17)],
                    flags: paint.flags,
                    hurt: paint.hurt,
                    layer: 0,
                }));
            }
        }
    }

    /// The picture of an item as it is now.
    pub fn items_texture(&mut self, atlas: &mut Atlas, id: u16) -> Option<Rect> {
        if let (picture, Some(palette)) = painted(self.items.texture(id)) {
            let (picture, palette) = (picture.to_owned(), palette.to_owned());
            return self.trim(atlas, &picture, &format!("trim/{palette}"));
        }
        let Self { items, pack, moving, .. } = self;
        let file = format!("textures/{}.png", items.texture(id));
        let whole = atlas.get(items.texture(id), || Image::decode(&pack.read(&file)?))?;
        // Moving ones have their pictures below each other. shortcut: they change at once, without blending.
        let size = whole.width.min(whole.height);
        let steps = moving.entry(id).or_insert_with(|| match pack.json(&format!("{file}.mcmeta")) {
            Some(about) if whole.height > size => {
                about.get("animation").map_or_else(Vec::new, |a| frost_assets::steps(a, (whole.height / size) as usize))
            }
            _ => Vec::new(),
        });
        let frame = frost_assets::step_at(steps, self.ticks).map_or(0, |(step, _)| steps[step].0);
        Some(whole.part(0.0, frame as f32 * size, whole.width, size))
    }

    /// Things without a model file. `place` puts a block with its corner at the origin.
    fn special(&mut self, atlas: &mut Atlas, node: &Value, item: &Item, place: Mat4, paint: Paint, batch: &mut Batch) {
        let texture = |default: &str| local(node["texture"].as_str().unwrap_or(default)).to_owned();
        let (skeleton, picture, place) = match local(node["type"].as_str().unwrap_or_default()) {
            "chest" => ("chest#main", format!("entity/chest/{}", texture("normal")), place),
            "shulker_box" => ("shulker_box#main", format!("entity/shulker/{}", texture("shulker")), place),
            "head" => {
                let (model, picture) = match node["kind"].as_str().unwrap_or_default() {
                    "skeleton" => ("skeleton_skull#main", "skeleton/skeleton"),
                    "wither_skeleton" => ("wither_skeleton_skull#main", "skeleton/wither_skeleton"),
                    "creeper" => ("creeper_head#main", "creeper/creeper"),
                    "dragon" => ("dragon_skull#main", "enderdragon/dragon"),
                    "piglin" => ("piglin_head#main", "piglin/piglin"),
                    _ => ("zombie_head#main", "zombie/zombie"),
                };
                (model, format!("entity/{picture}"), place)
            }
            "player_head" => {
                let skin = self.skins.of_profile(item.component("profile").unwrap_or(&Nbt::End));
                ("player_head#main", skin.texture, place)
            }
            "shield" => {
                let base = item.component("base_color").and_then(Nbt::int);
                let Some(base) = base else {
                    let plain = ("shield#main", "entity/shield/shield_base_nopattern");
                    return self.draw_special(atlas, plain, place, paint, batch);
                };
                self.draw_special(atlas, ("shield#main", "entity/shield/shield_base"), place, paint, batch);
                let Some(shield) = self.skeleton("shield#main") else { return };
                let plate = shield.places(place, |_, _| {});
                let plate: Vec<Mat4> =
                    shield.bones.iter().zip(plate).map(|(b, p)| if b.name == "plate" { p } else { Mat4::ZERO }).collect();
                let layers = [("base".to_owned(), base as usize % 16)].into_iter().chain(self.named.patterns(item));
                for (pattern, color) in layers.collect::<Vec<_>>() {
                    if let Some(picture) = self.texture(atlas, &format!("entity/shield/{pattern}")) {
                        shield.draw(&plate, picture, paint.tinted(multiply(paint.color, dye(color))), batch);
                    }
                }
                return;
            }
            "trident" => ("trident#main", "entity/trident/trident".to_owned(), place),
            // Only before 26.4. Later beds are models like others.
            "bed" => {
                let model = if node["part"] == "head" { "bed_head#main" } else { "bed_foot#main" };
                (model, format!("entity/bed/{}", texture("red")), place)
            }
            "conduit" => ("conduit#shell", "entity/conduit/base".to_owned(), place),
            "decorated_pot" => {
                if let (Some(sides), Some(picture)) =
                    (self.skeleton("decorated_pot_sides#main"), self.texture(atlas, "entity/decorated_pot/decorated_pot_side"))
                {
                    sides.draw(&sides.places(place, |_, _| {}), picture, paint, batch);
                }
                ("decorated_pot_base#main", "entity/decorated_pot/decorated_pot_base".to_owned(), place)
            }
            "copper_golem_statue" => {
                let pose = match node["pose"].as_str().unwrap_or_default() {
                    "running" => "copper_golem_running#main",
                    "sitting" => "copper_golem_sitting#main",
                    "star" => "copper_golem_star#main",
                    _ => "copper_golem#main",
                };
                let picture = texture("textures/entity/copper_golem/copper_golem.png");
                let picture = picture.trim_start_matches("textures/").trim_end_matches(".png").to_owned();
                (pose, picture, place)
            }
            "banner" => {
                let color = DYES.iter().position(|d| Some(*d) == node["color"].as_str()).unwrap_or(0);
                let layers = [("base".to_owned(), color)].into_iter().chain(self.named.patterns(item));
                for (pattern, color) in layers.collect::<Vec<_>>() {
                    let paint = paint.tinted(multiply(paint.color, dye(color)));
                    let picture = format!("entity/banner/{pattern}");
                    self.draw_special(atlas, ("standing_banner#flag", &picture), place, paint, batch);
                }
                ("standing_banner#main", "entity/banner/banner_base".to_owned(), place)
            }
            _ => return,
        };
        self.draw_special(atlas, (skeleton, &picture), place, paint, batch);
    }

    fn draw_special(&mut self, atlas: &mut Atlas, (model, picture): (&str, &str), place: Mat4, paint: Paint, batch: &mut Batch) {
        if let (Some(skeleton), Some(picture)) = (self.skeleton(model), self.texture(atlas, picture)) {
            skeleton.draw(&skeleton.places(place, |_, _| {}), picture, paint, batch);
        }
    }

    /// A block with its corner at the origin of `place`, as falling sand or in a minecart.
    pub fn block(&self, state: u16, place: Mat4, paint: Paint, scene: &mut Scene) {
        for quad in self.look.models.quads(state, 0) {
            let strength = match quad.shade {
                Direction::Up => 1.0,
                Direction::Down => 0.5,
                Direction::North | Direction::South => 0.8,
                _ => 0.6,
            };
            // shortcut: grass on its own always has the colour of a plain.
            let tint = if quad.tint.is_some() { rgb(0x7cbd6b) } else { [255; 4] };
            let [r, g, b, a] = multiply(paint.color, tint);
            let [r, g, b] = [r, g, b].map(|c| (f32::from(c) * strength) as u8);
            let batch = if quad.pass == Pass::Translucent { &mut scene.translucent } else { &mut scene.solid };
            batch.quad(std::array::from_fn(|i| Point {
                position: place.transform_point3(quad.corners[i]),
                uv: quad.uv[i],
                color: [r, g, b, a],
                light: [paint.light[0], paint.light[1].max(quad.emission * 17)],
                flags: paint.flags,
                hurt: paint.hurt,
                layer: u32::from(quad.layer) + 1,
            }));
        }
    }
}

pub fn has_glint(facts: &Facts, item: &Item) -> bool {
    let forced = item.component("enchantment_glint_override").and_then(Nbt::int).map(|v| v != 0);
    let enchanted = || item.component("enchantments").is_some_and(|e| !e.list().is_empty());
    forced.unwrap_or_else(|| enchanted() || facts.component(item, "enchantment_glint_override").as_bool() == Some(true))
}

pub fn multiply(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|i| (u16::from(a[i]) * u16::from(b[i]) / 255) as u8)
}

fn potion_color(name: &str) -> [u8; 4] {
    let name = name.trim_start_matches("long_").trim_start_matches("strong_");
    rgb(match name {
        "night_vision" => 0xc2ff66,
        "invisibility" => 0xf6f6f6,
        "leaping" => 0xfdff84,
        "fire_resistance" => 0xff9900,
        "swiftness" => 0x33ebff,
        "slowness" => 0x8bafe0,
        "turtle_master" => 0x8d82e6,
        "water_breathing" => 0x98dac0,
        "healing" => 0xf82423,
        "harming" => 0xa9656a,
        "poison" => 0x87a363,
        "regeneration" => 0xcd5cab,
        "strength" => 0xffc700,
        "weakness" => 0x484d48,
        "luck" => 0x59c106,
        "slow_falling" => 0xf3cfb9,
        "wind_charged" => 0xbdc9ff,
        "weaving" => 0x78695a,
        "oozing" => 0x99ffa3,
        "infested" => 0x8c9b8c,
        _ => 0x385dc6,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_palette_replaces_only_its_own_colours() {
        let row = |rgba: &[[u8; 4]]| Image { width: rgba.len(), height: 1, rgba: rgba.to_vec() };
        let picture = row(&[[1, 1, 1, 255], [2, 2, 2, 100], [9, 9, 9, 255], [0; 4]]);
        let made = repaint(picture, &row(&[[1, 1, 1, 255], [2, 2, 2, 255]]), &row(&[[50, 0, 0, 255], [0, 60, 0, 255]]));
        assert_eq!(made.rgba, [[50, 0, 0, 255], [0, 60, 0, 100], [9, 9, 9, 255], [0; 4]]);
    }

    #[test]
    fn animations_go_from_moment_to_moment() {
        let json = serde_json::json!({"length": 2.0, "parts": {"leg": [[1, 0.0, 0.0, 0.0, 0.0, 0, 1.0, 1.0, 0.0, 0.0, 0, 2.0, 0.0, 0.0, 0.0, 1], [2]]}});
        let animation = Animation::read(&json);
        let turn = |seconds, repeats| {
            let mut p = [0.0; 9];
            animation.pose("leg", seconds, repeats, 2.0, &mut p);
            animation.pose("arm", seconds, repeats, 2.0, &mut p);
            p[3]
        };
        assert_eq!([turn(-1.0, false), turn(0.5, false), turn(1.0, false), turn(9.0, false)], [0.0, 1.0, 2.0, 0.0]);
        assert_eq!(turn(2.5, true), 1.0);
        assert!((1.0..1.5).contains(&turn(1.5, false)), "curves leave slowly: {}", turn(1.5, false));
    }

    #[test]
    fn patterns_come_by_number_or_by_themselves() {
        let named = Named { banners: vec!["base".into(), "cross".into()], ..Named::default() };
        let kind = frost_net::components().iter().position(|c| c.0 == "banner_patterns").unwrap() as u16;
        let own = Nbt::List(vec![Nbt::String("minecraft:star".into()), Nbt::End]);
        let layers = [(Nbt::Int(1), 3), (own, 5), (Nbt::Int(99), 1)];
        let layers = layers.map(|(p, c)| Nbt::List(vec![p, Nbt::Int(c)])).to_vec();
        let item = Item { components: vec![(kind, Nbt::List(layers), Box::default())], ..Item::default() };
        assert_eq!(named.patterns(&item), [("cross".to_owned(), 3), ("star".to_owned(), 5)]);
    }
}
