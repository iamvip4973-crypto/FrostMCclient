//! The plans of buildings as they lie in the player's own Minecraft, and the rules that change some of their blocks.

use std::io::Read;

use flate2::read::GzDecoder;
use frost_net::Nbt;
use frost_world::BlockTable;
use serde_json::Value;

use crate::facts::{Facts, short};
use crate::grow::chance;
use crate::land::random::Random;
use crate::land::rules::Rules;
use crate::place::{NAMES, turned};
use crate::save;

/// Where a plan can be joined to another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    pub pos: [i32; 3],
    /// To which side it opens, and which side of it is up.
    pub front: usize,
    pub top: usize,
    /// Whether what is joined to it may be turned another way.
    pub loose: bool,
    pub name: String,
    pub target: String,
    pub pool: String,
    /// Joints with a higher number are done first, and what is joined there goes on first.
    pub order: [i64; 2],
}

#[derive(Default)]
pub struct Plan {
    pub size: [i32; 3],
    /// Some plans come in several woods or grades of decay.
    pub palettes: Vec<Vec<u16>>,
    /// Place, number in the palette, and what else is known of the block.
    pub blocks: Vec<([i32; 3], u16, Option<Box<Nbt>>)>,
    pub joints: Vec<Joint>,
    pub lives: Vec<([f64; 3], Nbt)>,
}

/// The size after some quarter turns clockwise.
pub fn turned_size([x, y, z]: [i32; 3], turns: u8) -> [i32; 3] {
    if turns.is_multiple_of(2) { [x, y, z] } else { [z, y, x] }
}

/// A place inside of a plan after some quarter turns clockwise. `size` is the one before.
pub fn turned_place([x, y, z]: [i32; 3], size: [i32; 3], turns: u8) -> [i32; 3] {
    match turns % 4 {
        0 => [x, y, z],
        1 => [size[2] - 1 - z, y, x],
        2 => [size[0] - 1 - x, y, size[2] - 1 - z],
        _ => [z, y, size[0] - 1 - x],
    }
}

pub fn turned_side(side: usize, turns: u8) -> usize {
    if side < 2 { side } else { (0..turns % 4).fold(side, |s, _| turned(s)) }
}

/// A block after some quarter turns clockwise.
pub fn turned_state(table: &BlockTable, state: u16, turns: u8) -> u16 {
    let properties = &table.properties[usize::from(state)];
    if turns.is_multiple_of(4) || properties.is_empty() {
        return state;
    }
    let turn = |word: &str| NAMES.iter().position(|n| *n == word).map_or(word, |side| NAMES[turned_side(side, turns)]).to_owned();
    let pairs = properties.split(',').filter_map(|p| p.split_once('=')).map(|(key, value)| {
        let value = match key {
            "axis" if turns % 2 == 1 => ["z", "y", "x"][["x", "y", "z"].iter().position(|a| *a == value).unwrap_or(1)].into(),
            "rotation" => ((value.parse::<u8>().unwrap_or(0) + 4 * (turns % 4)) % 16).to_string(),
            // Rails, and the blocks with two directions. Those that are no directions stay.
            "shape" | "orientation" | "facing" => {
                let mut words: Vec<String> = value.split('_').map(turn).collect();
                let first = words[0].clone();
                if key == "shape" && (first == "west" || first == "east" && words[1] != "west" || words == ["south", "north"]) {
                    words.reverse();
                }
                words.join("_")
            }
            _ => value.to_owned(),
        };
        format!("{}={value}", turn(key))
    });
    let name = &table.block(state).name;
    table.read_state(&format!("{name}[{}]", pairs.collect::<Vec<_>>().join(","))).unwrap_or(state)
}

fn ints(nbt: Option<&Nbt>) -> Option<[i32; 3]> {
    let all: Vec<i32> = nbt?.list().iter().filter_map(|v| Some(v.int()? as i32)).collect();
    all.try_into().ok()
}

fn joint(pos: [i32; 3], table: &BlockTable, state: u16, nbt: &Nbt) -> Option<Joint> {
    let (front, top) = table.property(state, "orientation")?.split_once('_')?;
    let side = |word: &str| NAMES.iter().position(|n| *n == word);
    let text = |key: &str| short(nbt.get(key).and_then(Nbt::str).unwrap_or("empty")).to_owned();
    let order = |key: &str| nbt.get(key).and_then(Nbt::int).unwrap_or(0);
    let front = side(front)?;
    Some(Joint {
        pos,
        front,
        top: side(top)?,
        loose: nbt.get("joint").and_then(Nbt::str).map_or(front < 2, |j| j == "rollable"),
        name: text("name"),
        target: text("target"),
        pool: text("pool"),
        order: [order("selection_priority"), order("placement_priority")],
    })
}

impl Plan {
    /// By its name in Minecraft's files.
    pub fn load(rules: &Rules, facts: &Facts, name: &str) -> Result<Self, String> {
        let bytes = rules.bytes("structure", &format!("{name}.nbt"))?;
        let mut open = Vec::new();
        GzDecoder::new(&bytes[..]).read_to_end(&mut open).map_err(|e| format!("{name}: {e}"))?;
        let nbt = Nbt::read_file(&open).map_err(|e| format!("{name}: {e:?}"))?;
        Self::read(&nbt, facts).map_err(|e| format!("{name}: {e}"))
    }

    fn read(nbt: &Nbt, facts: &Facts) -> Result<Self, String> {
        let table = &facts.table;
        let palette = |all: &Nbt| all.list().iter().map(|b| save::state(table, b)).collect::<Result<Vec<u16>, String>>();
        let mut palettes = match nbt.get("palettes") {
            Some(all) => all.list().iter().map(palette).collect::<Result<Vec<_>, _>>()?,
            None => vec![palette(nbt.get("palette").ok_or("a plan without blocks")?)?],
        };
        let size = ints(nbt.get("size")).ok_or("a plan without a size")?;
        let (mut blocks, mut joints) = (Vec::new(), Vec::new());
        for block in nbt.get("blocks").map_or(&[][..], Nbt::list) {
            let pos = ints(block.get("pos")).ok_or("a block without a place")?;
            let mut number = block.get("state").and_then(Nbt::int).ok_or("a block without a state")? as u16;
            let state = *palettes.first().and_then(|p| p.get(usize::from(number))).ok_or("a block outside of the palette")?;
            let own = block.get("nbt");
            if table.block(state).name == "jigsaw"
                && let Some(own) = own
            {
                joints.extend(joint(pos, table, state, own));
                let last = own.get("final_state").and_then(Nbt::str).unwrap_or("air");
                let last = table.read_state(last).ok_or_else(|| format!("the unknown block {last}"))?;
                number = palettes[0].len() as u16;
                palettes.iter_mut().for_each(|p| p.push(last));
                blocks.push((pos, number, None));
                continue;
            }
            blocks.push((pos, number, own.cloned().map(Box::new)));
        }
        let live = |e: &Nbt| {
            let place: Vec<f64> = e.get("pos")?.list().iter().filter_map(Nbt::float).collect();
            Some((place.try_into().ok()?, e.get("nbt")?.clone()))
        };
        let lives = nbt.get("entities").map_or(&[][..], Nbt::list).iter().filter_map(live).collect();
        Ok(Self { size, palettes, blocks, joints, lives })
    }
}

// ---- Changes

enum Test {
    Always,
    Block(u16),
    State(u16),
    Part(u16, f32),
    /// By the number of a block.
    Tag(Vec<bool>),
}

pub struct Rule {
    own: Test,
    there: Test,
    /// The most likely it gets, and at how many blocks from the corner.
    far: Option<(f32, f32)>,
    // shortcut: what lies in suspicious gravel is left out until brushes do something.
    to: u16,
}

pub enum Change {
    /// The first rule that fits.
    Rules(Vec<Rule>),
    /// How much stays, and of which blocks.
    Decay(f32, Option<Vec<bool>>),
    /// Blocks of the land that stay as they are.
    Spare(Vec<bool>),
    /// Only so many blocks of a piece.
    Few(usize, Box<Change>),
}

fn tag(facts: &Facts, name: &str) -> Vec<bool> {
    facts.table.blocks.iter().map(|b| facts.names("block", name, &b.name)).collect()
}

fn state(facts: &Facts, form: &Value) -> Result<u16, String> {
    let name = form.as_str().or(form["id"].as_str()).unwrap_or("");
    let pairs = form["properties"].as_object().into_iter().flatten();
    let pairs = pairs.filter_map(|(k, v)| Some(format!("{k}={}", v.as_str()?))).collect::<Vec<_>>().join(",");
    facts.table.read_state(&format!("{name}[{pairs}]")).ok_or_else(|| format!("the unknown block {form}"))
}

impl Test {
    fn read(facts: &Facts, form: &Value) -> Result<Self, String> {
        let block = || state(facts, &form["block"]).map(|s| facts.table.state(s).block);
        Ok(match short(form["predicate_type"].as_str().unwrap_or("always_true")) {
            "always_true" => Self::Always,
            "block_match" => Self::Block(block()?),
            "random_block_match" => Self::Part(block()?, form["probability"].as_f64().unwrap_or(1.0) as f32),
            "blockstate_match" => Self::State(state(facts, &form["block_state"])?),
            "tag_match" => Self::Tag(tag(facts, &format!("#{}", form["tag"].as_str().unwrap_or("")))),
            other => return Err(format!("the unknown condition {other}")),
        })
    }

    fn holds(&self, facts: &Facts, state: u16, random: &mut Random) -> bool {
        let block = facts.table.state(state).block;
        match self {
            Self::Always => true,
            Self::Block(b) => *b == block,
            Self::State(s) => *s == state,
            Self::Part(b, part) => *b == block && chance(random, *part),
            Self::Tag(all) => all[usize::from(block)],
        }
    }
}

impl Change {
    pub fn read(facts: &Facts, form: &Value) -> Result<Self, String> {
        Ok(match short(form["processor_type"].as_str().unwrap_or("")) {
            "rule" => {
                let rule = |r: &Value| {
                    let far = &r["position_predicate"];
                    let number = |key: &str| far[key].as_f64().unwrap_or(0.0) as f32;
                    Ok(Rule {
                        own: Test::read(facts, &r["input_predicate"])?,
                        there: Test::read(facts, &r["location_predicate"])?,
                        far: far.is_object().then(|| (number("max_chance"), number("max_dist"))),
                        to: state(facts, &r["output_state"])?,
                    })
                };
                let rules = form["rules"].as_array().into_iter().flatten().map(rule);
                Self::Rules(rules.collect::<Result<_, String>>()?)
            }
            "block_rot" => Self::Decay(
                form["integrity"].as_f64().unwrap_or(1.0) as f32,
                form["rottable_blocks"].as_str().map(|t| tag(facts, t)),
            ),
            "protected_blocks" => Self::Spare(tag(facts, form["value"].as_str().unwrap_or(""))),
            "capped" => Self::Few(form["limit"].as_u64().unwrap_or(0) as usize, Box::new(Self::read(facts, &form["delegate"])?)),
            other => return Err(format!("the unknown change {other}")),
        })
    }

    /// What becomes of `own` where `there` is now. `None` if it is not put there. `far` is how far from the corner of all it is.
    pub fn apply(&self, facts: &Facts, own: u16, there: u16, far: i32, random: &mut Random) -> Option<u16> {
        match self {
            Self::Rules(rules) => {
                let fits = |r: &&Rule| {
                    r.own.holds(facts, own, random)
                        && r.there.holds(facts, there, random)
                        && r.far.is_none_or(|(most, end)| chance(random, most * (far as f32 / end).min(1.0)))
                };
                Some(rules.iter().find(fits).map_or(own, |r| r.to))
            }
            Self::Decay(stays, which) => {
                let block = usize::from(facts.table.state(own).block);
                (which.as_ref().is_some_and(|w| !w[block]) || chance(random, *stays)).then_some(own)
            }
            Self::Spare(all) => (!all[usize::from(facts.table.state(there).block)]).then_some(own),
            Self::Few(..) => Some(own),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_quarter_turns_lead_back() {
        let size = [3, 2, 5];
        for turns in 0..4 {
            let to = turned_place([1, 1, 4], size, turns);
            let wide = turned_size(size, turns);
            assert!((0..3).all(|i| (0..wide[i]).contains(&to[i])), "{turns}: {to:?} in {wide:?}");
            assert_eq!(turned_place(to, wide, 4 - turns), [1, 1, 4]);
        }
        // What was in the north is then in the east.
        assert_eq!((turned_place([1, 0, 0], size, 1), turned_side(2, 1)), ([4, 0, 1], 5));
    }
}
