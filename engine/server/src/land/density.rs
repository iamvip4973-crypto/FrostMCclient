//! The functions in Minecraft's files that say where the ground is.
//!
//! They are read into one list of nodes. While land is made, a node remembers what it gave last: those that do not depend on
//! the height once for each column, the others once for each place.

use std::collections::HashMap;

use serde_json::Value;

use super::noise::{Blended, Noise, lerp};
use super::random::Family;
use super::rules::Rules;

pub type Id = usize;

enum Node {
    Constant(f64),
    /// Axis, from and to: coordinate and value.
    Gradient(usize, [f64; 2], [f64; 2]),
    Noise {
        noise: usize,
        scale: [f64; 2],
        shift: Option<[Id; 2]>,
    },
    /// Moves other noises to the side. `true` along z.
    Shift(usize, bool),
    Blended(usize),
    Abs(Id),
    Square(Id),
    Cube(Id),
    Negate(Id),
    Squeeze(Id),
    /// Negative values are divided by this.
    Less(Id, f64),
    Clamp(Id, f64, f64),
    Add(Id, Id),
    Sub(Id, Id),
    Mul(Id, Id),
    Div(Id, Id),
    Min(Id, Id),
    Max(Id, Id),
    Lerp(Id, Id, Id),
    Range {
        input: Id,
        from: f64,
        to: f64,
        inside: Id,
        outside: Id,
    },
    Select {
        input: Id,
        limits: Vec<f64>,
        functions: Vec<Id>,
    },
    /// What it depends on, and the curve.
    Spline(Vec<Id>, Box<Spline>),
    /// Worked out only at the corners of cells of this size, with straight lines between them.
    Cells(Id, [i32; 3]),
    /// Goes down from the upper bound until the density is above zero.
    Top {
        density: Id,
        upper: Id,
        lower: i32,
        step: i32,
    },
    Same(Id),
}

enum Spline {
    Value(f32),
    /// `input` is a place in the list next to it.
    Curve {
        input: usize,
        points: Vec<(f32, Spline, f32)>,
    },
}

pub struct Functions {
    family: Family,
    nodes: Vec<Node>,
    /// Depends on the height.
    tall: Vec<bool>,
    /// Asked for more than once in the same place. Remembering the others takes longer than working them out.
    kept: Vec<bool>,
    named: HashMap<String, Id>,
    pub(super) noises: Vec<Noise>,
    noise_names: HashMap<String, usize>,
    blended: Vec<Blended>,
}

impl Functions {
    pub fn new(family: Family) -> Self {
        Self {
            family,
            nodes: Vec::new(),
            tall: Vec::new(),
            kept: Vec::new(),
            named: HashMap::new(),
            noises: Vec::new(),
            noise_names: HashMap::new(),
            blended: Vec::new(),
        }
    }

    pub fn noise(&mut self, rules: &Rules, name: &str) -> Result<usize, String> {
        if let Some(known) = self.noise_names.get(name) {
            return Ok(*known);
        }
        let form = rules.read("worldgen/noise", name)?;
        self.noises.push(Noise::new(&self.family, name, &form).ok_or_else(|| format!("{name}: not a noise"))?);
        self.noise_names.insert(name.to_owned(), self.noises.len() - 1);
        Ok(self.noises.len() - 1)
    }

    /// A number, the name of a function, or a function.
    pub fn read(&mut self, rules: &Rules, form: &Value) -> Result<Id, String> {
        if let Some(name) = form.as_str() {
            if let Some(known) = self.named.get(name) {
                return Ok(*known);
            }
            let inner = rules.read("worldgen/density_function", name)?;
            let id = self.read(rules, &inner)?;
            self.kept[id] = true;
            self.named.insert(name.to_owned(), id);
            return Ok(id);
        }
        let (node, tall) = self.node(rules, form)?;
        if let Node::Same(inner) = node {
            self.kept[inner] = true;
        }
        self.nodes.push(node);
        self.kept.push(!tall);
        self.tall.push(tall);
        Ok(self.nodes.len() - 1)
    }

    fn node(&mut self, rules: &Rules, form: &Value) -> Result<(Node, bool), String> {
        if let Some(value) = form.as_f64() {
            return Ok((Node::Constant(value), false));
        }
        let kind = form["type"].as_str().ok_or("a function without a type")?;
        let number = |key: &str| form[key].as_f64().ok_or_else(|| format!("{kind} without {key}"));
        let whole = |key: &str| form[key].as_i64().map(|v| v as i32).ok_or_else(|| format!("{kind} without {key}"));
        let name = |key: &str| form[key].as_str().ok_or_else(|| format!("{kind} without {key}"));
        macro_rules! of {
            ($make:expr, $($key:literal),+) => {{
                let ids = [$(self.read(rules, &form[$key])?),+];
                ($make(ids), ids.iter().any(|i| self.tall[*i]))
            }};
        }
        Ok(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
            "blend_alpha" => (Node::Constant(1.0), false),
            "blend_offset" => (Node::Constant(0.0), false),
            // Room for villages is made later.
            "beardifier" => (Node::Constant(0.0), false),
            "blend_density" | "cache" => of!(|[a]: [Id; 1]| Node::Same(a), "input"),
            "gradient" => {
                let axis = ["x", "y", "z"].iter().position(|a| *a == name("axis").unwrap_or("")).ok_or("no such axis")?;
                let from = [number("from_coordinate")?, number("from_value")?];
                (Node::Gradient(axis, from, [number("to_coordinate")?, number("to_value")?]), axis == 1)
            }
            "noise" => {
                let noise = self.noise(rules, name("noise")?)?;
                let scale = [number("xz_scale")?, number("y_scale")?];
                let shift = match form.get("shift_x") {
                    Some(x) => Some([self.read(rules, x)?, self.read(rules, &form["shift_z"])?]),
                    None => None,
                };
                (Node::Noise { noise, scale, shift }, scale[1] != 0.0)
            }
            "shift_a" => (Node::Shift(self.noise(rules, name("noise")?)?, false), false),
            "shift_b" => (Node::Shift(self.noise(rules, name("noise")?)?, true), false),
            "old_blended_noise" => {
                let mut random = self.family.named("minecraft:terrain");
                self.blended.push(Blended::new(&mut random, form).ok_or("not a blended noise")?);
                (Node::Blended(self.blended.len() - 1), true)
            }
            "abs" => of!(|[a]: [Id; 1]| Node::Abs(a), "input"),
            "square" => of!(|[a]: [Id; 1]| Node::Square(a), "input"),
            "cube" => of!(|[a]: [Id; 1]| Node::Cube(a), "input"),
            "negate" => of!(|[a]: [Id; 1]| Node::Negate(a), "input"),
            "squeeze" => of!(|[a]: [Id; 1]| Node::Squeeze(a), "input"),
            "half_negative" => of!(|[a]: [Id; 1]| Node::Less(a, 0.5), "input"),
            "quarter_negative" => of!(|[a]: [Id; 1]| Node::Less(a, 0.25), "input"),
            "clamp" => {
                let (from, to) = (number("min")?, number("max")?);
                of!(|[a]: [Id; 1]| Node::Clamp(a, from, to), "input")
            }
            "add" => of!(|[a, b]: [Id; 2]| Node::Add(a, b), "left", "right"),
            "sub" => of!(|[a, b]: [Id; 2]| Node::Sub(a, b), "left", "right"),
            "mul" => of!(|[a, b]: [Id; 2]| Node::Mul(a, b), "left", "right"),
            "div" => of!(|[a, b]: [Id; 2]| Node::Div(a, b), "left", "right"),
            "min" => of!(|[a, b]: [Id; 2]| Node::Min(a, b), "left", "right"),
            "max" => of!(|[a, b]: [Id; 2]| Node::Max(a, b), "left", "right"),
            "lerp" => of!(|[t, a, b]: [Id; 3]| Node::Lerp(t, a, b), "alpha", "first", "second"),
            "range_choice" => {
                let (from, to) = (number("min_inclusive")?, number("max_exclusive")?);
                let make = |[input, inside, outside]: [Id; 3]| Node::Range { input, from, to, inside, outside };
                of!(make, "input", "when_in_range", "when_out_of_range")
            }
            "interval_select" => {
                let limits: Vec<f64> = form["thresholds"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
                let functions = form["functions"].as_array().into_iter().flatten();
                let functions = functions.map(|f| self.read(rules, f)).collect::<Result<Vec<_>, _>>()?;
                if functions.len() != limits.len() + 1 {
                    return Err("interval_select with a wrong number of functions".into());
                }
                let input = self.read(rules, &form["input"])?;
                let tall = self.tall[input] || functions.iter().any(|f| self.tall[*f]);
                (Node::Select { input, limits, functions }, tall)
            }
            "spline" => {
                let mut inputs = Vec::new();
                let spline = self.spline(rules, &form["spline"], &mut inputs)?;
                let tall = inputs.iter().any(|i| self.tall[*i]);
                (Node::Spline(inputs, Box::new(spline)), tall)
            }
            "upscale" => {
                let mut size = [1; 3];
                for (size, axis) in size.iter_mut().zip(["x", "y", "z"]) {
                    let cell = &form[axis];
                    if cell["mode"].as_str().is_some_and(|m| m != "interpolate_linear") {
                        return Err(format!("upscale with {}", cell["mode"]));
                    }
                    *size = cell["cell_size"].as_i64().unwrap_or(1).max(1) as i32;
                }
                of!(|[a]: [Id; 1]| Node::Cells(a, size), "input")
            }
            "find_top_surface" => {
                let (lower, step) = (whole("lower_bound")?, whole("cell_height")?.max(1));
                let [density, upper] = [self.read(rules, &form["density"])?, self.read(rules, &form["upper_bound"])?];
                (Node::Top { density, upper, lower, step }, false)
            }
            other => return Err(format!("the function {other} is not known")),
        })
    }

    fn spline(&mut self, rules: &Rules, form: &Value, inputs: &mut Vec<Id>) -> Result<Spline, String> {
        if let Some(value) = form.as_f64() {
            return Ok(Spline::Value(value as f32));
        }
        let input = self.read(rules, &form["coordinate"])?;
        let input = inputs.iter().position(|i| *i == input).unwrap_or_else(|| {
            inputs.push(input);
            inputs.len() - 1
        });
        let mut points = Vec::new();
        for point in form["points"].as_array().ok_or("a spline without points")? {
            let number = |key: &str| point[key].as_f64().map(|v| v as f32).ok_or("a point of a spline lacks a number");
            points.push((number("location")?, self.spline(rules, &point["value"], inputs)?, number("derivative")?));
        }
        if points.is_empty() { Err("a spline without points".into()) } else { Ok(Spline::Curve { input, points }) }
    }
}

/// What the nodes gave last. One for each thread.
pub struct Memory {
    last: Vec<([i32; 3], f64)>,
    /// The corners of cells in the chunk that is made, for each node that has any.
    grids: Vec<Grid>,
    /// Corners further away.
    corners: HashMap<(Id, [i32; 3]), f64>,
    /// What was worked out for many places at once, as long as the same chunk is made.
    known: Vec<(Id, Places, Vec<f32>)>,
    /// Lists that can be used again.
    free: Vec<Vec<f32>>,
    /// Of [`Functions::along`].
    along: Vec<(Id, Places, Vec<f32>)>,
}

/// Columns of blocks, or of every so many blocks. In lists the height goes first, then x, then z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Places {
    pub from: [i32; 3],
    pub count: [i32; 3],
    pub step: [i32; 3],
}

impl Places {
    fn len(&self) -> usize {
        self.count.iter().product::<i32>() as usize
    }

    fn flat(mut self) -> Self {
        (self.from[1], self.count[1], self.step[1]) = (0, 1, 1);
        self
    }

    fn columns(self) -> impl Iterator<Item = [i32; 2]> {
        let Self { from, count, step } = self;
        (0..count[2]).flat_map(move |z| (0..count[0]).map(move |x| [from[0] + x * step[0], from[2] + z * step[2]]))
    }

    fn heights(self) -> impl Iterator<Item = i32> + Clone {
        (0..self.count[1]).map(move |y| self.from[1] + y * self.step[1])
    }
}

#[derive(Default)]
struct Grid {
    from: [i32; 3],
    count: [i32; 3],
    /// Not a number where nothing has been worked out yet.
    values: Vec<f32>,
    /// The part of a column in one cell, by its lowest block, and the values at its lower and upper end.
    edge: ([i32; 3], [f64; 2]),
    /// All corners are known.
    whole: bool,
}

impl Grid {
    fn index(&self, corner: [i32; 3]) -> Option<usize> {
        let at: [i32; 3] = std::array::from_fn(|i| corner[i] - self.from[i]);
        let inside = (0..3).all(|i| at[i] >= 0 && at[i] < self.count[i]);
        inside.then(|| ((at[2] * self.count[0] + at[0]) * self.count[1] + at[1]) as usize)
    }
}

const NOWHERE: [i32; 3] = [i32::MIN; 3];

impl Memory {
    pub fn new(functions: &Functions) -> Self {
        let grids = functions.nodes.iter().map(|_| Grid::default()).collect();
        Self {
            last: vec![(NOWHERE, 0.0); functions.nodes.len()],
            grids,
            corners: HashMap::new(),
            known: Vec::new(),
            free: Vec::new(),
            along: Vec::new(),
        }
    }

    /// Before the land of a chunk is made: makes room for its corners. `heights` as in [`super::maker::Maker`].
    pub fn turn_to(&mut self, functions: &Functions, [cx, cz]: [i32; 2], [bottom, top]: [i32; 2]) {
        self.corners.clear();
        self.free.extend(self.known.drain(..).chain(self.along.drain(..)).map(|k| k.2));
        for (id, (node, grid)) in functions.nodes.iter().zip(&mut self.grids).enumerate() {
            let Node::Cells(_, size) = node else { continue };
            let from = [cx * 16, bottom, cz * 16];
            let to = [cx * 16 + 15, top - 1, cz * 16 + 15];
            grid.from = std::array::from_fn(|i| from[i].div_euclid(size[i]));
            grid.count = std::array::from_fn(|i| to[i].div_euclid(size[i]) + 2 - grid.from[i]);
            if !functions.tall[id] {
                (grid.from[1], grid.count[1]) = (0, 1);
            }
            grid.edge.0 = NOWHERE;
            grid.values.clear();
            grid.values.resize(grid.count.iter().product::<i32>() as usize, f32::NAN);
            grid.whole = false;
        }
    }
}

/// `change` gets the value of the first list and changes it with that of the second.
fn with(out: &mut [f32], other: &[f32], change: impl Fn(f32, f32) -> f32) {
    out.iter_mut().zip(other).for_each(|(a, b)| *a = change(*a, *b));
}

impl Memory {
    fn list(&mut self, len: usize) -> Vec<f32> {
        let mut list = self.free.pop().unwrap_or_default();
        list.resize(len, 0.0);
        list
    }
}

/// Many places at once, which takes much less time for each than [`Functions::at`].
impl Functions {
    pub fn fill(&self, id: Id, places: Places, out: &mut [f32], memory: &mut Memory) {
        match &self.nodes[id] {
            Node::Constant(value) => return out.fill(*value as f32),
            Node::Same(inner) => return self.fill(*inner, places, out, memory),
            _ => {}
        }
        if !self.tall[id] && places.count[1] != 1 {
            let mut flat = memory.list(places.flat().len());
            self.fill(id, places.flat(), &mut flat, memory);
            out.chunks_exact_mut(places.count[1] as usize).zip(&flat).for_each(|(out, v)| out.fill(*v));
            return memory.free.push(flat);
        }
        if !self.kept[id] {
            return self.fill_new(id, places, out, memory);
        }
        let places = if self.tall[id] { places } else { places.flat() };
        // Also part of the heights of what is known.
        let part = |known: &Places| {
            let above = places.from[1] - known.from[1];
            let first = above / known.step[1];
            let same = Places { from: [known.from[0], places.from[1], known.from[2]], count: places.count, ..*known } == places;
            let same = same && known.count[0] == places.count[0] && known.count[2] == places.count[2];
            (same && above >= 0 && above % known.step[1] == 0 && first + places.count[1] <= known.count[1])
                .then_some(first as usize)
        };
        for (node, known, values) in &memory.known {
            if *node == id
                && let Some(first) = part(known)
            {
                let columns = values.chunks_exact(known.count[1] as usize);
                let tall = places.count[1] as usize;
                out.chunks_exact_mut(tall).zip(columns).for_each(|(out, v)| out.copy_from_slice(&v[first..first + tall]));
                return;
            }
        }
        self.fill_new(id, places, out, memory);
        let mut values = memory.list(0);
        values.clear();
        values.extend_from_slice(out);
        memory.known.push((id, places, values));
    }

    /// As [`Functions::at`], for whoever goes down one column of the chunk after the other.
    pub fn along(&self, id: Id, [x, y, z]: [i32; 3], bottom: i32, memory: &mut Memory) -> f32 {
        let known = memory.along.iter().position(|a| a.0 == id).unwrap_or_else(|| {
            memory.along.push((id, Places { from: [0; 3], count: [0; 3], step: [1; 3] }, Vec::new()));
            memory.along.len() - 1
        });
        let there = memory.along[known].1;
        let [dx, dy] = [x - there.from[0], y - bottom];
        if z != there.from[2] || dx < 0 || dx >= there.count[0] || dy >= there.count[1] {
            // The next columns begin at about the same height.
            let places = Places { from: [x & !3, bottom, z], count: [4, dy + 17, 1], step: [1; 3] };
            let mut values = std::mem::take(&mut memory.along[known].2);
            values.resize(places.len(), 0.0);
            self.fill(id, places, &mut values, memory);
            memory.along[known] = (id, places, values);
        }
        let (_, places, values) = &memory.along[known];
        values[((x - places.from[0]) * places.count[1] + dy) as usize]
    }

    fn fill_new(&self, id: Id, places: Places, out: &mut [f32], memory: &mut Memory) {
        macro_rules! each {
            ($a:expr, $change:expr) => {{
                self.fill(*$a, places, out, memory);
                let change = $change;
                out.iter_mut().for_each(|v| *v = change(*v));
            }};
        }
        macro_rules! both {
            ($a:expr, $b:expr, $change:expr) => {{
                self.fill(*$a, places, out, memory);
                if let Node::Constant(b) = &self.nodes[*$b] {
                    let (b, change) = (*b as f32, $change);
                    return out.iter_mut().for_each(|v| *v = change(*v, b));
                }
                let mut other = memory.list(out.len());
                self.fill(*$b, places, &mut other, memory);
                with(out, &other, $change);
                memory.free.push(other);
            }};
        }
        match &self.nodes[id] {
            Node::Constant(_) | Node::Same(_) => self.fill(id, places, out, memory),
            Node::Noise { noise, scale: [flat, up], shift } => {
                let mut ground: Vec<[f64; 2]> = places.columns().map(|p| p.map(|v| f64::from(v) * flat)).collect();
                if let Some(shift) = shift {
                    let mut moved = memory.list(ground.len());
                    for (axis, id) in shift.iter().enumerate() {
                        self.fill(*id, places.flat(), &mut moved, memory);
                        ground.iter_mut().zip(&moved).for_each(|(g, m)| g[axis] += f64::from(*m));
                    }
                    memory.free.push(moved);
                }
                self.noises[*noise].columns(&ground, places.heights().map(|y| f64::from(y) * up), out);
            }
            Node::Blended(noise) => {
                let ground: Vec<[f64; 2]> = places.columns().map(|p| p.map(f64::from)).collect();
                let heights: Vec<f64> = places.heights().map(f64::from).collect();
                self.blended[*noise].columns(&ground, &heights, out);
            }
            Node::Abs(a) => each!(a, |v: f32| v.abs()),
            Node::Square(a) => each!(a, |v: f32| v * v),
            Node::Cube(a) => each!(a, |v: f32| v * v * v),
            Node::Negate(a) => each!(a, |v: f32| -v),
            Node::Squeeze(a) => each!(a, |v: f32| {
                let v = v.clamp(-1.0, 1.0);
                v / 2.0 - v * v * v / 24.0
            }),
            Node::Less(a, part) => {
                let part = *part as f32;
                each!(a, |v: f32| if v > 0.0 { v } else { v * part });
            }
            Node::Clamp(a, from, to) => {
                let (from, to) = (*from as f32, *to as f32);
                each!(a, |v: f32| v.clamp(from, to));
            }
            Node::Add(a, b) => both!(a, b, |a: f32, b: f32| a + b),
            Node::Sub(a, b) => both!(a, b, |a: f32, b: f32| a - b),
            Node::Mul(a, b) => both!(a, b, |a: f32, b: f32| a * b),
            Node::Div(a, b) => both!(a, b, |a: f32, b: f32| a / b),
            Node::Min(a, b) => both!(a, b, |a: f32, b: f32| if a < b { a } else { b }),
            Node::Max(a, b) => both!(a, b, |a: f32, b: f32| if a > b { a } else { b }),
            Node::Lerp(t, a, b) => {
                let mut way = memory.list(out.len());
                self.fill(*t, places, &mut way, memory);
                if way.iter().all(|t| *t == 1.0) {
                    self.fill(*b, places, out, memory);
                } else {
                    self.fill(*a, places, out, memory);
                    if way.iter().any(|t| *t != 0.0) {
                        let mut other = memory.list(out.len());
                        self.fill(*b, places, &mut other, memory);
                        with(&mut other, &way, |b, t| b * t);
                        with(&mut way, out, |t, a| a - a * t);
                        out.iter_mut().zip(way.iter().zip(&other)).for_each(|(out, (a, b))| *out = a + b);
                        memory.free.push(other);
                    }
                }
                memory.free.push(way);
            }
            Node::Range { input, from, to, inside, outside } => {
                let (from, to) = (*from as f32, *to as f32);
                self.fill(*input, places, out, memory);
                out.iter_mut().for_each(|v| *v = f32::from(u8::from(*v >= from && *v < to)));
                self.choose(&[*outside, *inside], places, out, memory);
            }
            Node::Select { input, limits, functions } => {
                self.fill(*input, places, out, memory);
                out.iter_mut().for_each(|v| *v = limits.iter().take_while(|l| f64::from(*v) >= **l).count() as f32);
                self.choose(functions, places, out, memory);
            }
            Node::Spline(inputs, spline) => {
                let lists: Vec<Vec<f32>> = inputs
                    .iter()
                    .map(|id| {
                        let mut list = memory.list(out.len());
                        self.fill(*id, places, &mut list, memory);
                        list
                    })
                    .collect();
                for (at, out) in out.iter_mut().enumerate() {
                    *out = curve(spline, &mut |i| lists[i][at]);
                }
                memory.free.extend(lists);
            }
            Node::Cells(inner, size) => self.fill_cells(id, *inner, *size, places, out, memory),
            // The same in all columns.
            Node::Gradient(1, ..) => {
                let (first, others) = out.split_at_mut(places.count[1] as usize);
                for (y, out) in places.heights().zip(first.iter_mut()) {
                    *out = self.at(id, [places.from[0], y, places.from[2]], memory) as f32;
                }
                others.chunks_exact_mut(first.len()).for_each(|out| out.copy_from_slice(first));
            }
            Node::Gradient(..) | Node::Shift(..) | Node::Top { .. } => {
                let mut out = out.iter_mut();
                for [x, z] in places.columns() {
                    for y in places.heights() {
                        *out.next().expect("room for all places") = self.at(id, [x, y, z], memory) as f32;
                    }
                }
            }
        }
    }

    /// `out` says which of the functions counts at each place. Each is only asked for heights at which it is needed.
    fn choose(&self, functions: &[Id], places: Places, out: &mut [f32], memory: &mut Memory) {
        let tall = places.count[1] as usize;
        let mut choice = memory.list(out.len());
        choice.copy_from_slice(out);
        for (number, function) in functions.iter().enumerate() {
            let number = number as f32;
            let (mut low, mut high) = (tall, 0);
            for column in choice.chunks_exact(tall) {
                if let Some(first) = column.iter().position(|c| *c == number) {
                    low = low.min(first);
                    high = high.max(column.iter().rposition(|c| *c == number).unwrap_or(first) + 1);
                }
            }
            if low >= high {
                continue;
            }
            let mut part = places;
            part.from[1] += low as i32 * places.step[1];
            part.count[1] = (high - low) as i32;
            let mut values = memory.list(part.len());
            self.fill(*function, part, &mut values, memory);
            for ((out, choice), values) in
                out.chunks_exact_mut(tall).zip(choice.chunks_exact(tall)).zip(values.chunks_exact(high - low))
            {
                for ((out, choice), value) in out[low..high].iter_mut().zip(&choice[low..high]).zip(values) {
                    *out = if *choice == number { *value } else { *out };
                }
            }
            memory.free.push(values);
        }
        memory.free.push(choice);
    }

    /// Only for blocks of the chunk that is made. Others are asked one by one.
    fn fill_cells(&self, id: Id, inner: Id, size: [i32; 3], places: Places, out: &mut [f32], memory: &mut Memory) {
        let grid = &memory.grids[id];
        let first: [i32; 3] = std::array::from_fn(|i| places.from[i].div_euclid(size[i]));
        let last: [i32; 3] =
            std::array::from_fn(|i| (places.from[i] + (places.count[i] - 1) * places.step[i]).div_euclid(size[i]) + 1);
        if grid.index(first).is_none() || grid.index(last).is_none() || places.step[1] != 1 {
            let mut out = out.iter_mut();
            for [x, z] in places.columns() {
                for y in places.heights() {
                    *out.next().expect("room for all places") = self.at(id, [x, y, z], memory) as f32;
                }
            }
            return;
        }
        if !grid.whole {
            let corners = Places { from: std::array::from_fn(|i| grid.from[i] * size[i]), count: grid.count, step: size };
            let mut values = std::mem::take(&mut memory.grids[id].values);
            self.fill(inner, corners, &mut values, memory);
            memory.grids[id].values = values;
            memory.grids[id].whole = true;
        }
        let grid = &memory.grids[id];
        let tall = places.count[1] as usize;
        let (right, back) = (grid.count[1] as usize, (grid.count[0] * grid.count[1]) as usize);
        let cells = (last[1] - first[1] + 1) as usize;
        let mut ends = [0.0f32; 512];
        for ([x, z], out) in places.columns().zip(out.chunks_exact_mut(tall)) {
            let cell = [x.div_euclid(size[0]), first[1], z.div_euclid(size[2])];
            let [u, w] = [(x, 0), (z, 2)].map(|(v, i)| (v - cell[i] * size[i]) as f32 / size[i] as f32);
            let at = grid.index(cell).expect("it was looked at above");
            let line = |from: usize| &grid.values[from..from + cells];
            let mix = |t: f32, a: f32, b: f32| a + t * (b - a);
            let lines = line(at).iter().zip(line(at + right)).zip(line(at + back)).zip(line(at + back + right));
            for (end, (((a, b), c), d)) in ends.iter_mut().zip(lines) {
                *end = mix(w, mix(u, *a, *b), mix(u, *c, *d));
            }
            let mut start = 0;
            let mut up = places.from[1].rem_euclid(size[1]);
            for pair in ends[..cells].windows(2) {
                let count = ((size[1] - up) as usize).min(tall - start);
                let slope = (pair[1] - pair[0]) / size[1] as f32;
                for (i, out) in out[start..start + count].iter_mut().enumerate() {
                    *out = pair[0] + (up + i as i32) as f32 * slope;
                }
                (start, up) = (start + count, 0);
            }
        }
    }
}

impl Functions {
    pub fn at(&self, id: Id, place: [i32; 3], memory: &mut Memory) -> f64 {
        let node = &self.nodes[id];
        match node {
            Node::Constant(value) => return *value,
            Node::Same(inner) => return self.at(*inner, place, memory),
            _ => {}
        }
        if !self.kept[id] {
            return self.work_out(id, node, place, memory);
        }
        let key = if self.tall[id] { place } else { [place[0], 0, place[2]] };
        if memory.last[id].0 == key {
            return memory.last[id].1;
        }
        let value = self.work_out(id, node, place, memory);
        memory.last[id] = (key, value);
        value
    }

    fn work_out(&self, id: Id, node: &Node, place: [i32; 3], memory: &mut Memory) -> f64 {
        let [x, y, z] = place.map(f64::from);
        let mut get = |id: Id| self.at(id, place, memory);
        match node {
            Node::Constant(value) => *value,
            Node::Same(inner) => get(*inner),
            Node::Gradient(axis, [from, a], [to, b]) => {
                let t = ([x, y, z][*axis] - from) / (to - from);
                if t < 0.0 {
                    *a
                } else if t > 1.0 {
                    *b
                } else {
                    lerp(t, *a, *b)
                }
            }
            Node::Noise { noise, scale: [flat, up], shift } => {
                let [a, b] = shift.map_or([0.0; 2], |s| s.map(&mut get));
                self.noises[*noise].at([x * flat + a, y * up, z * flat + b])
            }
            Node::Shift(noise, false) => self.noises[*noise].at([x * 0.25, 0.0, z * 0.25]) * 4.0,
            Node::Shift(noise, true) => self.noises[*noise].at([z * 0.25, x * 0.25, 0.0]) * 4.0,
            Node::Blended(noise) => self.blended[*noise].at([x, y, z]),
            Node::Abs(a) => get(*a).abs(),
            Node::Square(a) => get(*a).powi(2),
            Node::Cube(a) => {
                let v = get(*a);
                v * v * v
            }
            Node::Negate(a) => -get(*a),
            Node::Squeeze(a) => {
                let v = get(*a).clamp(-1.0, 1.0);
                v / 2.0 - v * v * v / 24.0
            }
            Node::Less(a, part) => {
                let v = get(*a);
                if v > 0.0 { v } else { v * part }
            }
            Node::Clamp(a, from, to) => get(*a).clamp(*from, *to),
            Node::Add(a, b) => get(*a) + get(*b),
            Node::Sub(a, b) => get(*a) - get(*b),
            Node::Mul(a, b) => {
                let a = get(*a);
                if a == 0.0 { 0.0 } else { a * get(*b) }
            }
            Node::Div(a, b) => get(*a) / get(*b),
            Node::Min(a, b) => get(*a).min(get(*b)),
            Node::Max(a, b) => get(*a).max(get(*b)),
            Node::Lerp(t, a, b) => match get(*t) {
                0.0 => get(*a),
                1.0 => get(*b),
                t => lerp(t, get(*a), get(*b)),
            },
            Node::Range { input, from, to, inside, outside } => {
                let v = get(*input);
                get(if v >= *from && v < *to { *inside } else { *outside })
            }
            Node::Select { input, limits, functions } => {
                let v = get(*input);
                get(functions[limits.iter().take_while(|l| v >= **l).count()])
            }
            Node::Spline(inputs, spline) => curve(spline, &mut |i| get(inputs[i]) as f32).into(),
            Node::Top { density, upper, lower, step } => {
                let mut y = (get(*upper) / f64::from(*step)).floor() as i32 * step;
                while y > *lower && self.at(*density, [place[0], y, place[2]], memory) <= 0.0 {
                    y -= step;
                }
                y.max(*lower).into()
            }
            Node::Cells(inner, size) => {
                let place = if self.tall[id] { place } else { [place[0], 0, place[2]] };
                let ([x, y, z], [low, high]) = memory.grids[id].edge;
                let up = place[1].wrapping_sub(y);
                // The upper end is not known where only the lower one was needed.
                if x == place[0] && z == place[2] && up >= 0 && up < size[1] && (up == 0 || !high.is_nan()) {
                    return if up == 0 { low } else { lerp(f64::from(up) / f64::from(size[1]), low, high) };
                }
                let up = place[1].rem_euclid(size[1]);
                let [low, high] = self.edge(id, *inner, *size, place, memory);
                if up == 0 { low } else { lerp(f64::from(up) / f64::from(size[1]), low, high) }
            }
        }
    }

    /// The values at the lower and the upper end of the part of a column that lies in one cell.
    #[inline(never)]
    fn edge(&self, id: Id, inner: Id, size: [i32; 3], place: [i32; 3], memory: &mut Memory) -> [f64; 2] {
        let from: [i32; 3] = std::array::from_fn(|i| place[i].div_euclid(size[i]));
        let part: [f64; 3] = std::array::from_fn(|i| f64::from(place[i] - from[i] * size[i]) / f64::from(size[i]));
        // Mostly all eight are known already, and then lie next to each other.
        let grid = &mut memory.grids[id];
        if let (Some(first), Some(_)) = (grid.index(from), grid.index(from.map(|v| v + 1))) {
            let (x, z) = (grid.count[1] as usize, (grid.count[0] * grid.count[1]) as usize);
            let pair = |i: usize| [grid.values[i], grid.values[i + 1]].map(f64::from);
            let [a, b, c, d] = [pair(first), pair(first + x), pair(first + z), pair(first + z + x)];
            let ends = [0, 1].map(|y| lerp(part[2], lerp(part[0], a[y], b[y]), lerp(part[0], c[y], d[y])));
            if !ends[0].is_nan() && !ends[1].is_nan() {
                grid.edge = ([place[0], from[1] * size[1], place[2]], ends);
                return ends;
            }
        }
        let mut corner = |dx: i32, dy: i32, dz: i32| {
            let far = [dx, dy, dz];
            // What is at the far side does not matter exactly on the near one.
            if (0..3).any(|i| far[i] == 1 && part[i] == 0.0) {
                return 0.0;
            }
            let corner: [i32; 3] = std::array::from_fn(|i| from[i] + far[i]);
            let index = memory.grids[id].index(corner);
            let known = index.map(|i| f64::from(memory.grids[id].values[i])).filter(|v| !v.is_nan());
            if let Some(known) = known.or_else(|| memory.corners.get(&(id, corner)).copied()) {
                return known;
            }
            let value = self.at(inner, std::array::from_fn(|i| corner[i] * size[i]), memory);
            match index {
                Some(i) => memory.grids[id].values[i] = value as f32,
                None => drop(memory.corners.insert((id, corner), value)),
            }
            value
        };
        let mut end = |dy: i32| {
            let near = lerp(part[0], corner(0, dy, 0), corner(1, dy, 0));
            lerp(part[2], near, lerp(part[0], corner(0, dy, 1), corner(1, dy, 1)))
        };
        let low = end(0);
        let high = if part[1] == 0.0 { f64::NAN } else { end(1) };
        memory.grids[id].edge = ([place[0], from[1] * size[1], place[2]], [low, high]);
        [low, high]
    }
}

fn curve(spline: &Spline, input_of: &mut impl FnMut(usize) -> f32) -> f32 {
    let (input, points) = match spline {
        Spline::Value(value) => return *value,
        Spline::Curve { input, points } => (*input, points),
    };
    let at = input_of(input);
    let after = points.partition_point(|p| p.0 <= at);
    if after == 0 || after == points.len() {
        // It goes straight on at both ends.
        let (location, value, slope) = &points[after.saturating_sub(1)];
        return curve(value, input_of) + slope * (at - location);
    }
    let [(x0, v0, d0), (x1, v1, d1)] = [&points[after - 1], &points[after]];
    let (wide, t) = (x1 - x0, (at - x0) / (x1 - x0));
    let (v0, v1) = (curve(v0, input_of), curve(v1, input_of));
    let mix = |t: f32, a: f32, b: f32| a + t * (b - a);
    let (a, b) = (d0 * wide - (v1 - v0), -d1 * wide + (v1 - v0));
    mix(t, v0, v1) + t * (1.0 - t) * mix(t, a, b)
}
