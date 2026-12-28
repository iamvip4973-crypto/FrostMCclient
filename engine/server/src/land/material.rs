//! The rules in Minecraft's files that say what the ground is made of: grass, sand, deepslate, veins of ore.
//! How they are to be read is described in misode's deepslate (MIT) and on the Minecraft Wiki.

use std::collections::HashMap;

use serde_json::Value;

use super::density::{Functions, Id, Memory};
use super::noise::lerp;
use super::random::{Family, Random};
use super::rules::Rules;

enum Rule {
    Block(u16),
    Sequence(Vec<Rule>),
    If(Test, Box<Rule>),
    Vein { density: Id, richness: Id, gap: Id, ore: u16, raw: u16, filler: u16, raw_chance: f32 },
    Bands,
}

enum Test {
    AboveSurface,
    Biome(Vec<u16>),
    Hole,
    Not(Box<Test>),
    Steep,
    Noise { noise: usize, tall: bool, from: f64, to: f64 },
    Depth { ceiling: bool, offset: i32, surface: bool, second: i32 },
    Gradient { family: Family, sure: i32, never: i32 },
    Water { offset: i32, factor: i32, stone: bool },
    Above { y: i32, factor: i32, stone: bool },
}

/// What the rules need to know about a block.
pub struct Spot<'a> {
    pub place: [i32; 3],
    pub column: &'a Column,
    pub biome: u16,
    /// Blocks of ground above it up to air or water, and below it, itself included.
    pub above: i32,
    pub below: i32,
    /// The height of the water above it.
    pub water: Option<i32>,
}

pub struct Column {
    /// How thick the cover is.
    depth: i32,
    second: f64,
    /// Below this is no surface.
    lowest: i32,
    pub steep: bool,
}

pub struct Materials {
    rule: Rule,
    /// What the numbers of blocks stand for. 0 is air, 1 the stone of this world.
    pub blocks: Vec<String>,
    family: Family,
    veins: Family,
    surface: usize,
    second: usize,
    level: Id,
    bands: Vec<u16>,
    shift: usize,
    bottom: i32,
}

struct Reader<'a, 'b> {
    rules: &'a Rules,
    functions: &'b mut Functions,
    biomes: &'a [String],
    heights: [i32; 2],
    family: Family,
    blocks: Vec<String>,
    shared: HashMap<String, Value>,
}

impl Reader<'_, '_> {
    /// The rule behind a name.
    fn open(&mut self, kind: &str, form: &Value) -> Result<Value, String> {
        let Some(name) = form.as_str() else { return Ok(form.clone()) };
        let key = format!("{kind}/{name}");
        if let Some(known) = self.shared.get(&key) {
            return Ok(known.clone());
        }
        let read = self.rules.read(kind, name)?;
        self.shared.insert(key, read.clone());
        Ok(read)
    }

    fn block(&mut self, form: &Value) -> Result<u16, String> {
        let name = match form.as_str() {
            Some(name) => name.to_owned(),
            None => {
                let name = form["id"].as_str().or(form["Name"].as_str()).ok_or("a block without a name")?;
                let properties = form["properties"].as_object().into_iter().flatten();
                let mut properties: Vec<_> = properties.map(|(k, v)| format!("{k}={}", v.as_str().unwrap_or_default())).collect();
                properties.sort();
                format!("{name}[{}]", properties.join(","))
            }
        };
        Ok(self.blocks.iter().position(|b| *b == name).unwrap_or_else(|| {
            self.blocks.push(name);
            self.blocks.len() - 1
        }) as u16)
    }

    fn height(&self, form: &Value) -> Result<i32, String> {
        let get = |key: &str| form[key].as_i64().map(|v| v as i32);
        let bottom = get("above_bottom").map(|v| self.heights[0] + v);
        get("absolute").or(bottom).or_else(|| get("below_top").map(|v| self.heights[1] - v)).ok_or("no such height".into())
    }

    fn rule(&mut self, form: &Value) -> Result<Rule, String> {
        let form = &self.open("worldgen/material_rule", form)?;
        let kind = form["type"].as_str().ok_or("a rule without a type")?;
        Ok(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
            "block" => Rule::Block(self.block(&form["result_state"])?),
            "sequence" => {
                let all = form["sequence"].as_array().ok_or("a sequence without rules")?;
                Rule::Sequence(all.iter().map(|r| self.rule(r)).collect::<Result<_, _>>()?)
            }
            "condition" => Rule::If(self.test(&form["if_true"])?, Box::new(self.rule(&form["then_run"])?)),
            "ore_vein" => Rule::Vein {
                density: self.functions.read(self.rules, &form["density"])?,
                richness: self.functions.read(self.rules, &form["richness"])?,
                gap: self.functions.read(self.rules, &form["filler_gap"])?,
                ore: self.block(&form["ore_block"])?,
                raw: self.block(&form["raw_ore_block"])?,
                filler: self.block(&form["filler_block"])?,
                raw_chance: form["raw_ore_chance"].as_f64().ok_or("a vein without a chance")? as f32,
            },
            "bandlands" => Rule::Bands,
            other => return Err(format!("the rule {other} is not known")),
        })
    }

    fn test(&mut self, form: &Value) -> Result<Test, String> {
        let form = &self.open("worldgen/material_condition", form)?;
        let kind = form["type"].as_str().ok_or("a condition without a type")?;
        let whole = |key: &str| form[key].as_i64().map(|v| v as i32).ok_or_else(|| format!("{kind} without {key}"));
        let yes = |key: &str| form[key].as_bool().unwrap_or(false);
        Ok(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
            "above_preliminary_surface" => Test::AboveSurface,
            "biome" => {
                let one = std::slice::from_ref(&form["biome_is"]);
                let names = form["biome_is"].as_array().map_or(one, |a| a);
                let short = |n: &Value| n.as_str().map(|n| n.strip_prefix("minecraft:").unwrap_or(n).to_owned());
                let names: Vec<String> = names.iter().filter_map(short).collect();
                Test::Biome((0..self.biomes.len()).filter(|i| names.contains(&self.biomes[*i])).map(|i| i as u16).collect())
            }
            "hole" => Test::Hole,
            "not" => Test::Not(Box::new(self.test(&form["invert"])?)),
            "steep" => Test::Steep,
            "noise_threshold" => Test::Noise {
                noise: self.functions.noise(self.rules, form["noise"].as_str().ok_or("a threshold without a noise")?)?,
                tall: yes("is_3d"),
                from: form["min_threshold"].as_f64().ok_or("no threshold")?,
                to: form["max_threshold"].as_f64().ok_or("no threshold")?,
            },
            "stone_depth" => Test::Depth {
                ceiling: form["surface_type"] == "ceiling",
                offset: whole("offset")?,
                surface: yes("add_surface_depth"),
                second: whole("secondary_depth_range")?,
            },
            "vertical_gradient" => Test::Gradient {
                family: self.family.named(form["random_name"].as_str().ok_or("a gradient without a name")?).fork(),
                sure: self.height(&form["true_at_and_below"])?,
                never: self.height(&form["false_at_and_above"])?,
            },
            "water" => Test::Water {
                offset: whole("offset")?,
                factor: whole("surface_depth_multiplier")?,
                stone: yes("add_stone_depth"),
            },
            "y_above" => {
                let y = self.height(&form["anchor"])?;
                Test::Above { y, factor: whole("surface_depth_multiplier")?, stone: yes("add_stone_depth") }
            }
            other => return Err(format!("the condition {other} is not known")),
        })
    }
}

/// Layers of coloured clay for the badlands. shortcut: Minecraft's own order of layers is not described anywhere we may read, so
/// these are ours; use its order once such a description exists.
fn bands(random: &mut Random, colours: [u16; 7]) -> Vec<u16> {
    let [plain, orange, yellow, brown, red, white, light_gray] = colours;
    let mut bands = vec![plain; 192];
    let mut lay = |count: u32, colour: u16, thick: u32, edge: Option<u16>| {
        for _ in 0..count {
            let (from, thick) = (random.below(192) as usize, 1 + random.below(thick) as usize);
            for (i, band) in bands.iter_mut().enumerate().skip(from).take(thick + 1) {
                *band = if i < from + thick { colour } else { edge.unwrap_or(*band) };
            }
        }
    };
    lay(60, orange, 1, None);
    lay(10, yellow, 2, None);
    lay(10, brown, 3, None);
    lay(10, red, 2, None);
    lay(12, white, 1, Some(light_gray));
    bands
}

impl Materials {
    /// `settings` is a file of `worldgen/noise_settings`, `heights` the lowest block and the one above the highest.
    pub fn new(
        settings: &Value,
        rules: &Rules,
        biomes: &[String],
        heights: [i32; 2],
        family: Family,
        functions: &mut Functions,
    ) -> Result<Self, String> {
        let blocks = vec!["minecraft:air".to_owned(), "minecraft:stone".to_owned()];
        let surface = functions.noise(rules, "minecraft:surface")?;
        let second = functions.noise(rules, "minecraft:surface_secondary")?;
        let shift = functions.noise(rules, "minecraft:clay_bands_offset")?;
        let level = functions.read(rules, &settings["noise_router"]["chunk_surface_level"])?;
        let mut reader = Reader { rules, functions, biomes, heights, family, blocks, shared: HashMap::new() };
        let rule = reader.rule(&settings["material_rule"])?;
        let mut colours = [0; 7];
        for (number, colour) in colours.iter_mut().zip(["", "orange_", "yellow_", "brown_", "red_", "white_", "light_gray_"]) {
            *number = reader.block(&format!("minecraft:{colour}terracotta").into())?;
        }
        let blocks = reader.blocks;
        let bands = bands(&mut family.named("minecraft:clay_bands"), colours);
        let veins = family.named("minecraft:ore").fork();
        Ok(Self { rule, blocks, family, veins, surface, second, level, bands, shift, bottom: heights[0] })
    }

    pub fn column(&self, functions: &Functions, [x, z]: [i32; 2], memory: &mut Memory) -> Column {
        let flat = |noise: usize| functions.noises[noise].at([x.into(), 0.0, z.into()]);
        let depth = (flat(self.surface) * 2.75 + 3.0 + self.family.at([x, 0, z]).double() * 0.25) as i32;
        let lowest = functions.at(self.level, [x, 0, z], memory).floor() as i32 + depth - 8;
        Column { depth, second: flat(self.second), lowest, steep: false }
    }

    /// `None` where the ground stays plain stone.
    pub fn block(&self, functions: &Functions, spot: &Spot, memory: &mut Memory) -> Option<u16> {
        self.apply(&self.rule, functions, spot, memory)
    }

    fn apply(&self, rule: &Rule, functions: &Functions, spot: &Spot, memory: &mut Memory) -> Option<u16> {
        match rule {
            Rule::Block(block) => Some(*block),
            Rule::Sequence(all) => all.iter().find_map(|r| self.apply(r, functions, spot, memory)),
            Rule::If(test, then) => self.holds(test, functions, spot).then(|| self.apply(then, functions, spot, memory))?,
            Rule::Vein { density, richness, gap, ore, raw, filler, raw_chance } => {
                let chance = functions.along(*density, spot.place, self.bottom, memory);
                if chance <= 0.0 {
                    return None;
                }
                let mut random = self.veins.at(spot.place);
                if random.float() > chance {
                    return None;
                }
                let rich = random.float() < functions.at(*richness, spot.place, memory) as f32;
                Some(if !rich || functions.at(*gap, spot.place, memory) >= 0.0 {
                    *filler
                } else if random.float() < *raw_chance {
                    *raw
                } else {
                    *ore
                })
            }
            Rule::Bands => {
                let [x, y, z] = spot.place;
                let shift = (functions.noises[self.shift].at([x.into(), 0.0, z.into()]) * 4.0).round() as i32;
                Some(self.bands[(y + shift).rem_euclid(self.bands.len() as i32) as usize])
            }
        }
    }

    fn holds(&self, test: &Test, functions: &Functions, spot: &Spot) -> bool {
        let [x, y, z] = spot.place;
        let column = spot.column;
        let stone = |yes: bool| if yes { spot.above } else { 0 };
        match test {
            Test::AboveSurface => y >= column.lowest,
            Test::Biome(biomes) => biomes.contains(&spot.biome),
            Test::Hole => column.depth <= 0,
            Test::Not(test) => !self.holds(test, functions, spot),
            Test::Steep => column.steep,
            Test::Noise { noise, tall, from, to } => {
                let value = functions.noises[*noise].at([x.into(), if *tall { y.into() } else { 0.0 }, z.into()]);
                (*from..=*to).contains(&value)
            }
            Test::Depth { ceiling, offset, surface, second } => {
                let second = (lerp((column.second + 1.0) / 2.0, 0.0, f64::from(*second))) as i32;
                let surface = if *surface { column.depth } else { 0 };
                (if *ceiling { spot.below } else { spot.above }) <= 1 + offset + surface + second
            }
            Test::Gradient { family, sure, never } => {
                y <= *sure
                    || y < *never && {
                        let chance = lerp(f64::from(y - sure) / f64::from(never - sure), 1.0, 0.0);
                        f64::from(family.at(spot.place).float()) < chance
                    }
            }
            Test::Water { offset, factor, stone: add } => {
                spot.water.is_none_or(|water| y + stone(*add) >= water + offset + column.depth * factor)
            }
            Test::Above { y: from, factor, stone: add } => y + stone(*add) >= from + column.depth * factor,
        }
    }
}
