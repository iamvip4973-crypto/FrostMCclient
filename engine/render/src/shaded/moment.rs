//! What shader packs ask the game about, by the names that they use for it.

use std::collections::HashMap;
use std::f32::consts::TAU;

use frost_shaders::{Expression, Memory, Properties, Value};
use glam::{Mat4, Vec3, Vec4};

use super::program::Uniform;

/// The state of the game that no other part of a frame has.
#[derive(Clone, Debug)]
pub struct Moment {
    /// Of the day, 0 to 23999, and how many days there were.
    pub time: f32,
    pub day: i64,
    /// Turns of the sun since noon.
    pub sun: f32,
    pub moon_phase: u8,
    pub rain: f32,
    pub thunder: f32,
    /// Of blocks and the sky where the eyes are, 0 to 240.
    pub eye_light: [f32; 2],
    /// 1 in water, 2 in lava, 3 in powder snow.
    pub eyes_in: u8,
    pub night_vision: f32,
    pub blindness: f32,
    pub darkness: f32,
    /// Main hand and the other: the name, and the light that it would give as a block.
    pub held: [(String, u8); 2],
    pub hides_interface: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    pub burning: bool,
    pub hurt: bool,
    pub on_ground: bool,
    /// `minecraft:desert`.
    pub biome: String,
    pub temperature: f32,
    pub downfall: f32,
    /// In blocks.
    pub distance: f32,
    /// The setting for dark places, 0 to 1.
    pub brightness: f32,
    pub dimension: String,
}

impl Default for Moment {
    fn default() -> Self {
        Self {
            time: 6000.0,
            day: 0,
            sun: 0.0,
            moon_phase: 0,
            rain: 0.0,
            thunder: 0.0,
            eye_light: [0.0, 240.0],
            eyes_in: 0,
            night_vision: 0.0,
            blindness: 0.0,
            darkness: 0.0,
            held: Default::default(),
            hides_interface: false,
            sneaking: false,
            sprinting: false,
            burning: false,
            hurt: false,
            on_ground: true,
            biome: "minecraft:plains".into(),
            temperature: 0.8,
            downfall: 0.4,
            distance: 192.0,
            brightness: 0.5,
            dimension: "minecraft:overworld".into(),
        }
    }
}

/// Biomes have no numbers that everybody knows. This one is the same wherever the name is the same.
fn biome_number(name: &str) -> f32 {
    let hash = name.bytes().fold(0x811C_9DC5_u32, |h, b| (h ^ u32::from(b.to_ascii_uppercase())).wrapping_mul(0x0100_0193));
    // A float keeps whole numbers up to here.
    (hash >> 8) as f32
}

const CATEGORIES: [&str; 17] = [
    "NONE",
    "TAIGA",
    "EXTREME_HILLS",
    "JUNGLE",
    "MESA",
    "PLAINS",
    "SAVANNA",
    "ICY",
    "THE_END",
    "BEACH",
    "FOREST",
    "OCEAN",
    "DESERT",
    "RIVER",
    "SWAMP",
    "MUSHROOM",
    "NETHER",
];

/// Names in the pack's own sums that stand for a number.
fn constant(name: &str) -> Option<Value> {
    if let Some(biome) = name.strip_prefix("BIOME_") {
        return Some(biome_number(biome).into());
    }
    if let Some(category) = name.strip_prefix("CAT_") {
        return CATEGORIES.iter().position(|c| *c == category).map(|i| (i as f32).into());
    }
    let falls = ["PPT_NONE", "PPT_RAIN", "PPT_SNOW"];
    falls.iter().position(|p| *p == name).map(|i| (i as f32).into())
}

fn category(biome: &str, dimension: &str) -> f32 {
    let is = |words: &[&str]| words.iter().any(|w| biome.contains(w));
    let name = match dimension {
        "minecraft:the_nether" => "NETHER",
        "minecraft:the_end" => "THE_END",
        _ if is(&["badlands"]) => "MESA",
        _ if is(&["jungle"]) => "JUNGLE",
        _ if is(&["savanna"]) => "SAVANNA",
        _ if is(&["taiga"]) => "TAIGA",
        _ if is(&["ocean"]) => "OCEAN",
        _ if is(&["river"]) => "RIVER",
        _ if is(&["beach", "shore"]) => "BEACH",
        _ if is(&["desert"]) => "DESERT",
        _ if is(&["swamp"]) => "SWAMP",
        _ if is(&["mushroom"]) => "MUSHROOM",
        _ if is(&["snowy_plains", "ice_spikes"]) => "ICY",
        _ if is(&["windswept", "peaks", "slopes"]) => "EXTREME_HILLS",
        _ if is(&["forest", "grove", "garden"]) => "FOREST",
        _ if is(&["plains", "meadow"]) => "PLAINS",
        _ => "NONE",
    };
    CATEGORIES.iter().position(|c| *c == name).unwrap_or(0) as f32
}

/// Matrices of a frame.
#[derive(Clone, Copy, Debug)]
pub struct Eyes {
    pub view: Mat4,
    pub projection: Mat4,
    pub shadow_view: Mat4,
    pub shadow_projection: Mat4,
    pub position: Vec3,
}

impl Default for Eyes {
    fn default() -> Self {
        let none = Mat4::IDENTITY;
        Self { view: none, projection: none, shadow_view: none, shadow_projection: none, position: Vec3::ZERO }
    }
}

/// The way from the middle of the sky to the sun, as seen by the player.
pub fn sun(turns: f32, tilt: f32) -> Vec3 {
    let (s, c) = (turns * TAU).sin_cos();
    Vec3::new(-s, c * tilt.to_radians().cos(), -c * tilt.to_radians().sin())
}

/// Whether the sun gives the light, and not the moon.
pub fn is_day(turns: f32) -> bool {
    !(0.25..0.75).contains(&turns.rem_euclid(1.0))
}

/// OpenGL's depth goes from -1 to 1.
pub fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov / 2.0).tan();
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, (far + near) / (near - far), -1.0),
        Vec4::new(0.0, 0.0, 2.0 * far * near / (near - far), 0.0),
    )
}

/// A square of light around the player that falls from the sun or the moon.
pub fn shadow(half: f32, near: f32, far: f32) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(1.0 / half, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / half, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -2.0 / (far - near), 0.0),
        Vec4::new(0.0, 0.0, -(far + near) / (far - near), 1.0),
    )
}

/// From blocks around the player to what the light sees. It moves in steps, so that the edges of shadows do not crawl.
pub fn shadow_view(turns: f32, tilt: f32, camera: glam::DVec3, step: f32) -> Mat4 {
    let turns = if is_day(turns) { turns } else { turns + 0.5 };
    let sun = Mat4::from_rotation_x(-tilt.to_radians()) * Mat4::from_rotation_z(turns * TAU);
    let steps = if step > 0.0 { camera.map(|v| v.rem_euclid(f64::from(step))).as_vec3() - step / 2.0 } else { Vec3::ZERO };
    Mat4::from_translation(Vec3::new(0.0, 0.0, -100.0))
        * Mat4::from_rotation_x(90_f32.to_radians())
        * sun.transpose()
        * Mat4::from_translation(steps)
}

/// A value that the pack works out itself.
struct Own {
    name: String,
    whole: bool,
    sum: Expression,
}

/// Everything that a program may ask for, and what has to be remembered for it from one frame to the next.
#[derive(Default)]
pub struct Values {
    pub all: HashMap<String, Uniform>,
    own: Vec<Own>,
    memory: Memory,
    /// Settings of the pack that are numbers.
    settings: HashMap<String, Value>,
    last: Eyes,
    wet: f32,
    eye_light: [f32; 2],
    middle_depth: f32,
    frames: u32,
    clock: f32,
}

/// Goes half of the way in `half` seconds.
fn ease(from: f32, to: f32, passed: f32, half: f32) -> f32 {
    if half <= 0.0 { to } else { to + (from - to) * (-passed / half).exp2() }
}

/// Everything around a frame that decides about its values.
pub struct Frame<'a> {
    pub moment: &'a Moment,
    pub sky: &'a crate::Sky,
    pub eyes: Eyes,
    pub size: [u32; 2],
    /// Seconds since the last one.
    pub passed: f32,
    pub sheet: [usize; 2],
    pub tilt: f32,
    pub constant: &'a dyn Fn(&str) -> Option<f32>,
    /// How far the middle of the picture was away, last time: 0 to 1.
    pub middle_depth: f32,
    /// The pack's number for the name of an item.
    pub item: &'a dyn Fn(&str) -> i32,
}

impl Values {
    pub fn new(properties: &Properties, settings: HashMap<String, Value>) -> Self {
        let mut calls = 0;
        let mut own = Vec::new();
        for before in ["variable.", "uniform."] {
            for (key, sum) in properties.below(before) {
                let Some((kind, name)) = key.split_once('.') else { continue };
                let Some(sum) = Expression::parse(sum, &mut calls) else { continue };
                own.push(Own { name: name.to_owned(), whole: kind == "int", sum });
            }
        }
        Self { own, settings, ..Self::default() }
    }

    pub fn update(&mut self, f: &Frame) {
        let Frame { moment: m, sky, eyes, passed, .. } = *f;
        let or = |name: &str, usual: f32| (f.constant)(name).unwrap_or(usual);
        self.frames = (self.frames + 1) % 720_720;
        self.clock = (self.clock + passed) % 3600.0;
        // Half-lives of the format are in ticks for the weather, and in tenths of seconds for the eyes.
        let half = if m.rain > self.wet { or("wetnessHalflife", 600.0) } else { or("drynessHalflife", 200.0) };
        self.wet = if self.frames == 1 { m.rain } else { ease(self.wet, m.rain, passed, half / 20.0) };
        let half = or("eyeBrightnessHalflife", 10.0) / 10.0;
        self.eye_light =
            if self.frames == 1 { m.eye_light } else { [0, 1].map(|i| ease(self.eye_light[i], m.eye_light[i], passed, half)) };
        self.middle_depth = ease(self.middle_depth, f.middle_depth, passed, or("centerDepthHalflife", 1.0) / 10.0);
        let turns = m.sun.rem_euclid(1.0);
        let to_sun = sun(turns, f.tilt);
        let light = if is_day(turns) { to_sun } else { -to_sun };
        let seen = |v: Vec3| (eyes.view.transform_vector3(v) * 100.0).to_array();
        let sun_angle = (turns + 0.25).rem_euclid(1.0);
        let flag = |b: bool| f32::from(u8::from(b));
        let [width, height] = f.size.map(|v| v as f32);
        let (camera, before) = (eyes.position, self.last.position);
        let snows = m.temperature < 0.15;
        let all = &mut self.all;
        let mut set = |name: &str, value: Uniform| match all.get_mut(name) {
            Some(place) => *place = value,
            None => {
                all.insert(name.to_owned(), value);
            }
        };
        for (name, value) in [
            ("viewWidth", width),
            ("viewHeight", height),
            ("aspectRatio", width / height),
            ("near", 0.05),
            ("far", m.distance),
            ("worldTime", m.time.floor()),
            ("worldDay", m.day as f32),
            ("moonPhase", m.moon_phase.into()),
            ("frameCounter", self.frames as f32),
            ("frameTime", passed),
            ("frameTimeCounter", self.clock),
            ("sunAngle", sun_angle),
            ("shadowAngle", sun_angle % 0.5),
            ("rainStrength", m.rain),
            ("wetness", self.wet),
            ("thunderStrength", m.thunder),
            ("eyeAltitude", camera.y),
            ("isEyeInWater", m.eyes_in.into()),
            ("nightVision", m.night_vision),
            ("blindness", m.blindness),
            ("darknessFactor", m.darkness),
            ("darknessLightFactor", 0.0),
            ("screenBrightness", m.brightness),
            ("playerMood", 0.0),
            ("constantMood", 0.0),
            ("hideGUI", flag(m.hides_interface)),
            ("centerDepthSmooth", self.middle_depth),
            ("heldBlockLightValue", m.held[0].1.into()),
            ("heldBlockLightValue2", m.held[1].1.into()),
            ("heldItemId", (f.item)(&m.held[0].0) as f32),
            ("heldItemId2", (f.item)(&m.held[1].0) as f32),
            ("is_sneaking", flag(m.sneaking)),
            ("is_sprinting", flag(m.sprinting)),
            ("is_burning", flag(m.burning)),
            ("is_hurt", flag(m.hurt)),
            ("is_on_ground", flag(m.on_ground)),
            ("is_invisible", 0.0),
            ("biome", biome_number(m.biome.rsplit(':').next().unwrap_or_default())),
            ("biome_category", category(&m.biome, &m.dimension)),
            ("biome_precipitation", if m.downfall <= 0.0 { 0.0 } else { 1.0 + flag(snows) }),
            ("rainfall", m.downfall),
            ("temperature", m.temperature),
            ("fogMode", 9729.0),
            ("fogShape", 1.0),
            ("fogDensity", 0.0),
            ("fogStart", sky.haze[0].max(sky.fog_start)),
            ("fogEnd", sky.fog_end),
            ("alphaTestRef", 0.1),
            ("entityId", 0.0),
            ("blockEntityId", 0.0),
            ("currentRenderedItemId", 0.0),
            ("instanceId", 0.0),
            ("renderStage", 0.0),
            ("bossBattle", 0.0),
        ] {
            set(name, value.into());
        }
        for (name, value) in [
            ("cameraPosition", camera.to_array()),
            // A pack takes a far jump for a fast ride and smears the picture.
            ("previousCameraPosition", if camera.distance(before) > 64.0 { camera } else { before }.to_array()),
            ("sunPosition", seen(to_sun)),
            ("moonPosition", seen(-to_sun)),
            ("shadowLightPosition", seen(light)),
            ("upPosition", seen(Vec3::Y)),
            ("fogColor", sky.fog.to_array()),
            ("skyColor", sky.color.to_array()),
            ("chunkOffset", [0.0; 3]),
            ("modelOffset", [0.0; 3]),
        ] {
            set(name, value.into());
        }
        set("entityColor", [0.0; 4].into());
        set("eyeBrightness", m.eye_light.into());
        set("eyeBrightnessSmooth", self.eye_light.into());
        set("atlasSize", f.sheet.map(|v| v as f32).into());
        let last = if self.frames == 1 { eyes } else { self.last };
        for (name, matrix) in [
            ("gbufferModelView", eyes.view),
            ("gbufferModelViewInverse", eyes.view.inverse()),
            ("gbufferProjection", eyes.projection),
            ("gbufferProjectionInverse", eyes.projection.inverse()),
            ("gbufferPreviousModelView", last.view),
            ("gbufferPreviousProjection", last.projection),
            ("shadowModelView", eyes.shadow_view),
            ("shadowModelViewInverse", eyes.shadow_view.inverse()),
            ("shadowProjection", eyes.shadow_projection),
            ("shadowProjectionInverse", eyes.shadow_projection.inverse()),
        ] {
            set(name, Uniform::Matrix(matrix));
        }
        self.last = eyes;
        self.work_out(passed);
    }

    /// A value may need another one that comes later. Then it is tried again, and stands behind it from then on.
    fn work_out(&mut self, passed: f32) {
        self.memory.passed = passed;
        let mut waiting = std::mem::take(&mut self.own);
        let mut done = Vec::with_capacity(waiting.len());
        loop {
            let before = waiting.len();
            for own in std::mem::take(&mut waiting) {
                let names = |name: &str| look_up(&self.all, &self.settings, name);
                match own.sum.value(&names, &mut self.memory) {
                    Some(mut value) => {
                        if own.whole {
                            value.parts = value.parts.map(f32::trunc);
                        }
                        self.all.insert(own.name.clone(), Uniform::Value(value));
                        done.push(own);
                    }
                    None => waiting.push(own),
                }
            }
            if waiting.is_empty() || waiting.len() == before {
                break;
            }
        }
        done.append(&mut waiting);
        self.own = done;
    }
}

fn look_up(all: &HashMap<String, Uniform>, settings: &HashMap<String, Value>, name: &str) -> Option<Value> {
    match all.get(name) {
        Some(Uniform::Value(v)) => return Some(*v),
        Some(Uniform::Matrix(_)) => return None,
        None => {}
    }
    if let Some(value) = settings.get(name).copied().or_else(|| constant(name)) {
        return Some(value);
    }
    // `gbufferModelView.0.3` is row 0, column 3.
    let mut parts = name.split('.');
    let Some(Uniform::Matrix(m)) = all.get(parts.next()?) else { return None };
    let mut index = || parts.next()?.parse::<usize>().ok().filter(|i| *i < 4);
    let (row, column) = (index()?, index()?);
    Some(m.col(column)[row].into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_rises_in_the_east_and_the_light_comes_from_it() {
        let near = |a: Vec3, b: Vec3| assert!(a.distance(b) < 1e-4, "{a} is not {b}");
        near(sun(0.0, 0.0), Vec3::Y);
        near(sun(0.75, 0.0), Vec3::X);
        for (turns, tilt) in [(0.0, 0.0), (0.1, 30.0), (0.9, -40.0), (0.4, 20.0)] {
            let light = if is_day(turns) { sun(turns, tilt) } else { -sun(turns, tilt) };
            let view = shadow_view(turns, tilt, glam::DVec3::ZERO, 0.0);
            // What is nearer to the light lies nearer to its eye, straight above.
            near(view.transform_point3(light * 10.0), Vec3::new(0.0, 0.0, -90.0));
        }
    }

    #[test]
    fn shadows_move_in_steps() {
        let place = |camera: f64| {
            let camera = glam::DVec3::splat(camera);
            shadow_view(0.1, 0.0, camera, 2.0).transform_point3((glam::DVec3::splat(100.0) - camera).as_vec3())
        };
        assert!(place(10.1).distance(place(11.9)) < 1e-3, "the same step");
        assert!((place(11.9) - place(12.1)).length() > 1.0);
    }

    #[test]
    fn a_pack_works_out_its_own_values() {
        let text = "variable.float.a=b*2\nuniform.int.c=a+0.7\nvariable.float.b=if(biome==BIOME_DESERT,SIZE,1)\n\
            uniform.float.d=gbufferModelView.0.3+worldTime\nuniform.float.e=nobody";
        let properties = Properties::read(text, &Default::default());
        let mut values = Values::new(&properties, HashMap::from([("SIZE".into(), 4.0.into())]));
        let moment = Moment { biome: "minecraft:desert".into(), ..Moment::default() };
        let view = Mat4::from_translation(Vec3::X * 3.0);
        values.update(&Frame {
            moment: &moment,
            sky: &crate::Sky::default(),
            eyes: Eyes { view, ..Eyes::default() },
            size: [16, 9],
            passed: 0.05,
            sheet: [16, 16],
            tilt: 0.0,
            constant: &|_| None,
            middle_depth: 0.0,
            item: &|_| 0,
        });
        let number = |name| look_up(&values.all, &values.settings, name).map(|v| v.parts[0]);
        assert_eq!([number("c"), number("d"), number("e")], [Some(8.0), Some(6003.0), None]);
    }
}
