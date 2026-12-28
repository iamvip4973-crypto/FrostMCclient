//! Which state a block gets where a player puts it, and what its neighbours do about it.

use frost_world::{BlockTable, ChunkMap, flags};

use crate::facts::Facts;

/// Down, up, north, south, west, east, as in packets.
const SIDES: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
pub const NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
pub const UP: usize = 1;

/// A click with a block in the hand.
pub struct Click {
    pub block: [i32; 3],
    pub face: usize,
    /// Chests put down while sneaking stay alone.
    pub sneaking: bool,
    /// Where on the block, 0 to 1.
    pub cursor: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

pub fn beside(pos: [i32; 3], side: usize) -> [i32; 3] {
    std::array::from_fn(|i| pos[i] + SIDES[side][i])
}

/// The horizontal direction of a look.
fn way(yaw: f32) -> usize {
    [3, 4, 2, 5][(yaw / 90.0).round().rem_euclid(4.0) as usize % 4]
}

pub fn turned(side: usize) -> usize {
    [2, 3, 5, 4, 2, 3][side]
}

pub struct Rules<'a> {
    pub map: &'a ChunkMap,
    pub facts: &'a Facts,
}

impl Rules<'_> {
    fn table(&self) -> &BlockTable {
        &self.facts.table
    }

    fn at(&self, pos: [i32; 3]) -> u16 {
        self.map.block(pos).unwrap_or(0)
    }

    fn name(&self, state: u16) -> &str {
        &self.table().block(state).name
    }

    fn is(&self, state: u16, tag: &str) -> bool {
        self.facts.tagged("block", tag, self.name(state))
    }

    fn has(&self, state: u16, name: &str) -> bool {
        self.table().property(state, name).is_some()
    }

    /// The same state if the block has no such value.
    fn with(&self, state: u16, name: &str, value: &str) -> u16 {
        self.table().with(state, name, value)
    }

    /// Everything that changes when `name` is put there. Empty if it cannot be.
    pub fn put(&self, name: &str, click: &Click) -> Vec<([i32; 3], u16)> {
        let old = self.at(click.block);
        let same = self.name(old) == name;
        if same && let Some(more) = self.more(old, click, true) {
            return self.settled(vec![(click.block, more)]);
        }
        let inside = self.table().state(old).is(flags::REPLACEABLE) && !same;
        let pos = if inside { click.block } else { beside(click.block, click.face) };
        let before = self.at(pos);
        if self.name(before) == name
            && let Some(more) = self.more(before, click, false)
        {
            return self.settled(vec![(pos, more)]);
        }
        if self.map.block(pos).is_none() || !self.table().state(before).is(flags::REPLACEABLE) {
            return Vec::new();
        }
        let Some(state) = self.state(name, click, before) else { return Vec::new() };
        let alone = click.sneaking || !name.ends_with("chest");
        let state = if alone { state } else { self.joined_chest(pos, state) };
        let mut all = vec![(pos, state)];
        // The other half.
        let other = match (self.table().property(state, "half"), self.table().property(state, "part")) {
            (Some("lower"), _) => Some((beside(pos, UP), self.with(state, "half", "upper"))),
            (_, Some("foot")) => {
                let to = self.table().property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(2);
                Some((beside(pos, to), self.with(state, "part", "head")))
            }
            _ => None,
        };
        if let Some((place, state)) = other {
            if !self.map.block(place).is_some_and(|b| self.table().state(b).is(flags::REPLACEABLE)) {
                return Vec::new();
            }
            all.push((place, state));
        }
        self.settled(all)
    }

    /// One more of the same in the same place: the other half of a slab, a layer of snow, a candle.
    fn more(&self, old: u16, click: &Click, from_itself: bool) -> Option<u16> {
        let table = self.table();
        if let Some(half @ ("top" | "bottom")) = table.property(old, "type").filter(|_| self.is(old, "slabs")) {
            let open = if half == "bottom" { UP } else { 0 };
            return (!from_itself || click.face == open).then(|| {
                let whole = self.with(old, "type", "double");
                self.with(whole, "waterlogged", "false")
            });
        }
        let counts = ["layers", "candles", "eggs", "pickles", "flower_amount", "segment_amount"];
        let count = counts.into_iter().find(|c| self.has(old, c))?;
        let now: u32 = table.property(old, count)?.parse().ok()?;
        let new = self.with(old, count, &(now + 1).to_string());
        (new != old).then_some(new)
    }

    fn state(&self, name: &str, click: &Click, before: u16) -> Option<u16> {
        let (table, face) = (self.table(), click.face);
        let (look, sideways) = (way(click.yaw), face > UP);
        // The kind that hangs on walls has `wall_` before one of its last words.
        let on_wall = || {
            let ends = name.rmatch_indices('_').map(|(i, _)| i + 1).chain([0]);
            ends.filter_map(|i| table.find(&format!("{}wall_{}", &name[..i], &name[i..]))).next()
        };
        let hangs = sideways.then(on_wall).flatten();
        let mut state = table.block(hangs.or_else(|| table.find(name))?).usual;
        let mut set = |name: &str, value: &str| state = table.with(state, name, value);
        // Where the player looks to, up and down as well.
        let steep = match click.pitch {
            ..-45.0 => UP,
            45.0.. => 0,
            _ => look,
        };
        let upper = face == 0 || (sideways && click.cursor[1] > 0.5);
        set("axis", ["y", "z", "x"][face / 2]);
        set("type", if upper { "top" } else { "bottom" });
        set("half", if upper { "top" } else { "bottom" });
        set("face", ["ceiling", "floor", "wall", "wall", "wall", "wall"][face]);
        set("hanging", if face == 0 { "true" } else { "false" });
        set("persistent", "true");
        let turn = |yaw: f32| ((yaw / 22.5).round().rem_euclid(16.0) as u32 % 16).to_string();
        // Heads look at the player, signs and banners show their front.
        let skull = ["_skull", "_head"].iter().any(|end| name.ends_with(end));
        set("rotation", &turn(if skull { click.yaw } else { click.yaw + 180.0 }));
        set("shape", if look < 4 { "north_south" } else { "east_west" });
        let ends = |all: &[&str]| all.iter().any(|end| name.ends_with(end));
        let to_face = ["ladder", "end_rod", "lightning_rod", "shulker_box", "amethyst_cluster", "amethyst_bud", "tripwire_hook"];
        let facing = if hangs.is_some() || ends(&to_face) {
            face
        } else if ends(&["_button", "lever", "grindstone", "_trapdoor"]) {
            if sideways {
                face
            } else if ends(&["_trapdoor"]) {
                look ^ 1
            } else {
                look
            }
        } else if name == "hopper" {
            if sideways { face ^ 1 } else { 0 }
        } else if name == "cocoa" {
            face ^ 1
        } else if ends(&["_stairs", "_door", "_fence_gate", "_bed", "campfire", "bell"]) {
            look
        } else if name == "observer" {
            steep
        } else if ends(&["anvil"]) {
            turned(look)
        } else if ends(&["piston", "dispenser", "dropper", "barrel", "command_block", "crafter"]) {
            steep ^ 1
        } else {
            look ^ 1
        };
        set("facing", NAMES[facing]);
        if name == "redstone_wire" {
            state = (2..6).fold(state, |s, side| table.with(s, NAMES[side], "side"));
        }
        if table.property(state, "waterlogged").is_some() {
            let wet = self.name(before) == "water" && table.property(before, "level") == Some("0");
            state = table.with(state, "waterlogged", if wet { "true" } else { "false" });
        }
        Some(state)
    }

    /// The half of a double chest that is at `pos` with a chest beside it, if they fit.
    fn joined_chest(&self, pos: [i32; 3], state: u16) -> u16 {
        let table = self.table();
        let Some(to) = table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)) else { return state };
        let sides = [("left", turned(to)), ("right", turned(to) ^ 1)];
        let free = |side: usize| self.at(beside(pos, side)) == self.with(state, "waterlogged", "false");
        sides.iter().find(|s| free(s.1)).map_or(state, |s| self.with(state, "type", s.0))
    }

    /// Everything that changes when the block is taken away.
    pub fn take(&self, pos: [i32; 3]) -> Vec<([i32; 3], u16)> {
        let table = self.table();
        let empty = |pos: [i32; 3]| {
            let wet = table.property(self.at(pos), "waterlogged") == Some("true");
            (pos, if wet { table.read_state("water").unwrap_or(0) } else { 0 })
        };
        let state = self.at(pos);
        let mut all = vec![empty(pos)];
        let facing = || table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(2);
        let other = match (table.property(state, "half"), table.property(state, "part")) {
            (Some("lower"), _) => Some(UP),
            (Some("upper"), _) => Some(0),
            (_, Some("foot")) => Some(facing()),
            (_, Some("head")) => Some(facing() ^ 1),
            _ => None,
        };
        if self.name(state) == "piston_head" {
            all.push(empty(beside(pos, facing() ^ 1)));
            return self.settled(all);
        }
        if let Some(place) = other.map(|side| beside(pos, side)).filter(|p| self.name(self.at(*p)) == self.name(state)) {
            all.push(empty(place));
        }
        self.settled(all)
    }

    /// What a click on the block itself does, if it does something: opening and switching.
    pub fn used(&self, pos: [i32; 3], yaw: f32) -> Vec<([i32; 3], u16)> {
        let (table, state) = (self.table(), self.at(pos));
        let iron = ["iron_door", "iron_trapdoor"].contains(&self.name(state));
        let opens = ["doors", "trapdoors", "fence_gates"].iter().any(|t| self.is(state, t)) && !iron;
        let toggled = |state: u16, name: &str| {
            let old = table.property(state, name) == Some("true");
            table.with(state, name, if old { "false" } else { "true" })
        };
        if self.name(state) == "lever" {
            return vec![(pos, toggled(state, "powered"))];
        }
        let after = |key: &str, all: &[&str]| {
            let now = all.iter().position(|v| table.property(state, key) == Some(v)).unwrap_or(0);
            vec![(pos, table.with(state, key, all[(now + 1) % all.len()]))]
        };
        match self.name(state) {
            name if name.ends_with("_button") && table.property(state, "powered") == Some("false") => {
                return vec![(pos, toggled(state, "powered"))];
            }
            "repeater" => return after("delay", &["1", "2", "3", "4"]),
            "comparator" => return after("mode", &["compare", "subtract"]),
            "note_block" => {
                let note = table.property(state, "note").and_then(|n| n.parse::<u8>().ok()).unwrap_or(0);
                return vec![(pos, table.with(state, "note", &((note + 1) % 25).to_string()))];
            }
            _ => {}
        }
        if !opens {
            return Vec::new();
        }
        let mut new = toggled(state, "open");
        if self.is(state, "fence_gates") && table.property(new, "open") == Some("true") {
            // Away from the player.
            let look = way(yaw);
            if table.property(state, "facing") == Some(NAMES[look ^ 1]) {
                new = table.with(new, "facing", NAMES[look]);
            }
        }
        let mut all = vec![(pos, new)];
        let other = match table.property(state, "half").filter(|_| self.is(state, "doors")) {
            Some("lower") => Some(beside(pos, UP)),
            Some("upper") => Some(beside(pos, 0)),
            _ => None,
        };
        if let Some(other) = other.filter(|p| self.name(self.at(*p)) == self.name(state)) {
            all.push((other, toggled(self.at(other), "open")));
        }
        all
    }

    /// Fences, walls, panes and stairs follow what is beside them, in the changed places and around them.
    fn settled(&self, mut all: Vec<([i32; 3], u16)>) -> Vec<([i32; 3], u16)> {
        let mut around: Vec<[i32; 3]> = all.iter().map(|c| c.0).collect();
        for place in all.iter().map(|c| c.0) {
            around.extend((0..6).map(|side| beside(place, side)));
        }
        around.sort_unstable();
        around.dedup();
        for pos in around {
            let now = |pos: [i32; 3]| all.iter().find(|c| c.0 == pos).map_or_else(|| self.at(pos), |c| c.1);
            let (old, new) = (now(pos), self.fitted(pos, &now));
            if new != old {
                match all.iter_mut().find(|c| c.0 == pos) {
                    Some(change) => change.1 = new,
                    None => all.push((pos, new)),
                }
            }
        }
        all
    }

    pub fn fitted(&self, pos: [i32; 3], at: &impl Fn([i32; 3]) -> u16) -> u16 {
        let (table, mut state) = (self.table(), at(pos));
        if self.is(state, "stairs") {
            return table.with(state, "shape", self.bend(pos, state, at));
        }
        // Without its fruit a stem stands straight again.
        if let Some(fruit) = self.name(state).strip_prefix("attached_").and_then(|n| n.strip_suffix("_stem")) {
            let to = table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(2);
            let straight = table.read_state(&format!("{fruit}_stem[age=7]")).unwrap_or(state);
            return if self.name(at(beside(pos, to))) == fruit { state } else { straight };
        }
        if self.name(state).ends_with("chest")
            && let Some(half) = table.property(state, "type")
        {
            let to = table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(2);
            let other = |side: usize| {
                let there = at(beside(pos, side));
                let fits =
                    self.name(there) == self.name(state) && table.property(there, "facing") == table.property(state, "facing");
                fits.then(|| table.property(there, "type")).flatten()
            };
            let (left, right) = (other(turned(to)), other(turned(to) ^ 1));
            let half = match half {
                "single" if left == Some("right") => "left",
                "single" if right == Some("left") => "right",
                "left" if left.is_none() || left == Some("left") => "single",
                "right" if right.is_none() || right == Some("right") => "single",
                same => same,
            };
            return table.with(state, "type", half);
        }
        let wall = self.is(state, "walls");
        let pane = table.block(state).name.ends_with("_pane") || self.is(state, "bars");
        if !wall && !pane && !self.is(state, "fences") {
            return state;
        }
        let above = at(beside(pos, UP));
        let covered = table.is_full(above, 0);
        let mut joined = [false; 4];
        for side in 2..6 {
            let there = at(beside(pos, side));
            let name = self.name(there);
            let odd = ["pumpkin", "carved_pumpkin", "jack_o_lantern", "melon", "barrier"].contains(&name)
                || name.ends_with("shulker_box")
                || self.is(there, "leaves");
            let gate = self.is(there, "fence_gates")
                && table
                    .property(there, "facing")
                    .and_then(|f| NAMES.iter().position(|n| *n == f))
                    .is_some_and(|f| f / 2 != side / 2);
            let there_pane = name.ends_with("_pane") || self.is(there, "bars");
            let alike = if wall || pane {
                self.is(there, "walls") || there_pane || (wall && gate)
            } else {
                (self.is(there, "fences") && self.is(there, "wooden_fences") == self.is(state, "wooden_fences")) || gate
            };
            let on = alike || (!odd && table.is_full(there, side ^ 1));
            joined[side - 2] = on;
            let value = match (wall, on) {
                (true, true) if covered => "tall",
                (true, true) => "low",
                (true, false) => "none",
                (false, true) => "true",
                (false, false) => "false",
            };
            state = table.with(state, NAMES[side], value);
        }
        if wall {
            let straight = joined == [true, true, false, false] || joined == [false, false, true, true];
            let post = !straight || self.is(above, "walls") && table.property(above, "up") == Some("true");
            state = table.with(state, "up", if post { "true" } else { "false" });
        }
        state
    }

    /// Stairs that meet others at a right angle go around the corner.
    fn bend(&self, pos: [i32; 3], state: u16, at: &impl Fn([i32; 3]) -> u16) -> &'static str {
        let table = self.table();
        let facing = |state: u16| table.property(state, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(2);
        let alike = |other: u16| self.is(other, "stairs") && table.property(other, "half") == table.property(state, "half");
        let to = facing(state);
        // Whether nothing in that direction already goes on straight.
        let free = |side: usize| {
            let other = at(beside(pos, side));
            !alike(other) || facing(other) != to
        };
        let left = turned(to) ^ 1;
        for (side, names) in [(to, ["outer_left", "outer_right"]), (to ^ 1, ["inner_left", "inner_right"])] {
            let other = at(beside(pos, side));
            let along = facing(other);
            if alike(other) && along / 2 != to / 2 && free(if side == to { along ^ 1 } else { along }) {
                return names[usize::from(along != left)];
            }
        }
        "straight"
    }
}

#[cfg(test)]
mod tests {
    use frost_world::Chunk;

    use super::*;

    /// A few blocks with the properties that matter here, and a floor of stone at height 0.
    fn world() -> (Facts, ChunkMap) {
        let ways = ["north", "south", "west", "east"];
        let mut stairs = Vec::new();
        for facing in ways {
            for shape in ["straight", "inner_left", "inner_right", "outer_left", "outer_right"] {
                stairs.extend(["bottom", "top"].map(|half| format!("facing={facing},half={half},shape={shape}")));
            }
        }
        let fences = (0..16).map(|i| {
            let on = |k: usize| i >> k & 1 == 0;
            format!("east={},north={},south={},west={}", on(3), on(0), on(1), on(2))
        });
        let doors = ways.iter().flat_map(|f| {
            let halves = ["lower", "upper"].iter();
            halves.flat_map(move |h| ["true", "false"].map(|o| format!("facing={f},half={h},open={o}")))
        });
        let slabs = ["top", "bottom", "double"].map(|t| format!("type={t}"));
        let kinds: [(&str, Vec<String>, usize, u16, u8); 7] = [
            ("air", vec![String::new()], 0, 32, 0),
            ("stone", vec![String::new()], 0, 0, 1),
            ("oak_stairs", stairs, 0, 0, 0),
            ("oak_fence", fences.collect(), 15, 0, 0),
            ("oak_door", doors.collect(), 1, 0, 0),
            ("oak_slab", slabs.to_vec(), 1, 0, 0),
            ("wall_torch", ways.map(|f| format!("facing={f}")).to_vec(), 0, 0, 0),
        ];
        let (mut blocks, mut states) = (Vec::new(), Vec::new());
        for (i, (name, all, usual, flags, shape)) in kinds.iter().enumerate() {
            blocks.push(serde_json::json!([name, 0.6, 1, 1, 0, false, "", states.len() + usual]));
            let row = |p: &String| serde_json::json!([i, p, flags, 0, 0, shape, shape, 0, 0, 1, 1, "MODEL", "", 0, []]);
            states.extend(all.iter().map(row));
        }
        let table = serde_json::json!({ "blocks": blocks, "states": states, "shapes": [[], [0, 0, 0, 1, 1, 1]] });
        let tags = [
            ("stairs", "oak_stairs"),
            ("fences", "oak_fence"),
            ("wooden_fences", "oak_fence"),
            ("doors", "oak_door"),
            ("slabs", "oak_slab"),
        ];
        let facts = Facts::only(BlockTable::parse(&table.to_string()).unwrap(), &tags);
        let mut map = ChunkMap::new(0, 1);
        map.insert([0, 0], Chunk { sections: vec![std::sync::Arc::default()], ..Chunk::default() });
        for i in 0..256 {
            map.set_block([i & 15, 0, i >> 4], 1);
        }
        (facts, map)
    }

    /// Puts a block on top of another and gives what it became.
    fn put(facts: &Facts, map: &mut ChunkMap, name: &str, block: [i32; 3], face: usize, yaw: f32) -> String {
        let click = Click { sneaking: false, block, face, cursor: [0.5, 0.2, 0.5], yaw, pitch: 0.0 };
        let changes = Rules { map, facts }.put(name, &click);
        for (pos, state) in &changes {
            map.set_block(*pos, *state);
        }
        changes.first().map_or_else(String::new, |c| facts.table.properties[usize::from(c.1)].clone())
    }

    #[test]
    fn blocks_fit_to_the_click_and_to_each_other() {
        let (facts, mut map) = world();
        let shown = |map: &ChunkMap, pos| facts.table.properties[usize::from(map.block(pos).unwrap())].clone();
        // Looking north.
        assert_eq!(put(&facts, &mut map, "oak_stairs", [5, 0, 5], 1, 180.0), "facing=north,half=bottom,shape=straight");
        // One in front of it that looks west: the first goes around the corner.
        put(&facts, &mut map, "oak_stairs", [5, 0, 4], 1, 90.0);
        assert_eq!(shown(&map, [5, 1, 5]), "facing=north,half=bottom,shape=outer_left");
        put(&facts, &mut map, "oak_fence", [9, 0, 9], 1, 0.0);
        assert_eq!(put(&facts, &mut map, "oak_fence", [10, 0, 9], 1, 0.0), "east=false,north=false,south=false,west=true");
        assert_eq!(shown(&map, [9, 1, 9]), "east=true,north=false,south=false,west=false");
        assert_eq!(put(&facts, &mut map, "torch", [9, 0, 9], 5, 0.0), "", "there is a fence in the way or no such block");
        map.set_block([2, 1, 2], 1);
        assert_eq!(put(&facts, &mut map, "torch", [2, 1, 2], 5, 0.0), "facing=east");
        // Two slabs make a whole one, and a third goes on top.
        assert_eq!(put(&facts, &mut map, "oak_slab", [12, 0, 12], 1, 0.0), "type=bottom");
        assert_eq!(put(&facts, &mut map, "oak_slab", [12, 1, 12], 1, 0.0), "type=double");
        put(&facts, &mut map, "oak_slab", [12, 1, 12], 1, 0.0);
        assert_eq!(shown(&map, [12, 2, 12]), "type=bottom");
    }

    #[test]
    fn both_halves_of_a_door_belong_together() {
        let (facts, mut map) = world();
        put(&facts, &mut map, "oak_door", [3, 0, 3], 1, 0.0);
        let opened = Rules { map: &map, facts: &facts }.used([3, 2, 3], 0.0);
        assert_eq!(opened.len(), 2);
        opened.iter().for_each(|(_, state)| assert_eq!(facts.table.property(*state, "open"), Some("true")));
        let gone = Rules { map: &map, facts: &facts }.take([3, 1, 3]);
        assert_eq!(gone, [([3, 1, 3], 0), ([3, 2, 3], 0)]);
        // No room for the upper half.
        map.set_block([6, 2, 6], 1);
        assert_eq!(put(&facts, &mut map, "oak_door", [6, 0, 6], 1, 0.0), "");
    }
}
