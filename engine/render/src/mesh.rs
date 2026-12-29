//! Turns a section into triangles, on worker threads. Knows nothing about the graphics card.

use std::sync::Arc;

use frost_assets::{Biome, Direction, Models, Pass, Quad};
use frost_world::{AIR, BlockTable, Blocks, ChunkMap, Fluid, Light, Section, State, Tint, flags};
use glam::Vec3;

use crate::shaded::{Corner, Shading};

/// 16 bytes: x and y (16 bits each); z (16), layer (12); u and v (12 each), sky light (8); red, green, blue, block
/// light (8 each). Positions are in 1/2048 of a block and start 8 blocks before the section, texture coordinates in 1/2048.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex(pub [u32; 4]);

impl Vertex {
    pub fn new(position: Vec3, uv: [f32; 2], layer: u16, color: [u8; 3], light: [u8; 2]) -> Self {
        let [x, y, z] = position.to_array().map(|v| ((v + 8.0) * 2048.0).round().clamp(0.0, 65535.0) as u32);
        let [u, v] = uv.map(|v| (v * 2048.0).round().clamp(0.0, 4095.0) as u32);
        let [r, g, b] = color.map(u32::from);
        let [sky, block] = light.map(u32::from);
        Self([x | y << 16, z | u32::from(layer) << 16, u | v << 12 | sky << 24, r | g << 8 | b << 16 | block << 24])
    }
}

/// Groups of quads by the side they face, so that sides turned away from the camera can be skipped. The last group
/// holds slanted quads, which are always drawn.
pub const GROUPS: usize = 7;

#[derive(Debug, Default)]
pub struct Mesh {
    /// Solid groups, then cutout groups, then translucent quads. Four vertices for each quad.
    pub vertices: Vec<Vertex>,
    /// Quads of each solid and cutout group.
    pub groups: [[u32; GROUPS]; 2],
    /// Centres of the translucent quads, for sorting.
    pub translucent: Vec<Vec3>,
    /// Instead of `vertices` for a shader pack: solid, cutout and translucent quads.
    pub shaded: [Vec<Corner>; 3],
    pub openings: Openings,
}

/// Which sides of a section can be seen from which other sides: bit `from * 6 + to`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Openings(pub u64);

impl Openings {
    pub const ALL: Self = Self((1 << 36) - 1);

    pub fn connects(self, from: usize, to: usize) -> bool {
        self.0 >> (from * 6 + to) & 1 != 0
    }
}

/// What the workers share.
pub struct Look {
    pub table: BlockTable,
    pub models: Models,
    /// For a shader pack, which gets other vertices.
    pub shading: Option<Shading>,
}

/// A section with everything around it.
pub struct Job {
    /// x fastest, then z, then y. `None` is above or below the world.
    pub sections: [Option<Arc<Section>>; 27],
    /// Light above the world.
    pub sky_above: Light,
    /// Section coordinates.
    pub position: [i32; 3],
    /// By network id.
    pub biomes: Arc<Vec<Biome>>,
    /// Light comes from below too, as in the Nether.
    pub nether: bool,
}

impl Job {
    /// `None` while a neighbouring chunk is missing, because its blocks decide what is visible.
    pub fn new(map: &ChunkMap, position: [i32; 3], biomes: &Arc<Vec<Biome>>, nether: bool) -> Option<Self> {
        let [x, y, z] = position;
        let complete = (-1..=1).all(|dx| (-1..=1).all(|dz| map.chunk([x + dx, z + dz]).is_some()));
        if !complete {
            return None;
        }
        let around = |i: usize| [x - 1 + (i % 3) as i32, y - 1 + (i / 9) as i32, z - 1 + (i / 3 % 3) as i32];
        Some(Self {
            sections: std::array::from_fn(|i| map.section(around(i)).cloned()),
            sky_above: map.chunk([x, z])?.sky_above.clone(),
            position,
            biomes: Arc::clone(biomes),
            nether,
        })
    }

    fn center(&self) -> &Section {
        self.sections[13].as_deref().unwrap_or(&EMPTY)
    }

    fn section(&self, [x, y, z]: [i32; 3]) -> (Option<&Section>, usize) {
        let index = ((x + 16) >> 4) + ((z + 16) >> 4) * 3 + ((y + 16) >> 4) * 9;
        (self.sections[index as usize].as_deref(), Blocks::index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize))
    }

    fn biome(&self, position: [i32; 3]) -> Biome {
        let (section, index) = self.section(position);
        let id = section.map_or(0, |s| s.biomes.get(index));
        self.biomes.get(usize::from(id)).copied().unwrap_or_default()
    }
}

static EMPTY: Section = Section { blocks: Blocks::One(AIR), biomes: Blocks::One(0), sky: Light::Dark, block_light: Light::Dark };

/// The section and one block around it.
const EDGE: usize = 18;
const STEP: [isize; 3] = [1, (EDGE * EDGE) as isize, EDGE as isize];

fn cell([x, y, z]: [i32; 3]) -> usize {
    ((y + 1) as usize * EDGE + (z + 1) as usize) * EDGE + (x + 1) as usize
}

/// How a corner looks.
#[derive(Clone, Copy)]
struct Lit {
    color: [u8; 3],
    /// How open the corner is, for a pack that wants to know it apart from the colour.
    open: u8,
    /// From the sky and from blocks, 0 to 255.
    light: [u8; 2],
}

/// A surface of water or lava.
struct Face {
    corners: [Vec3; 4],
    uv: [[f32; 2]; 4],
    layer: u16,
    side: Direction,
    light: [u8; 2],
    /// Visible from its back too.
    both: bool,
}

/// Buffers that a worker keeps between jobs.
pub struct Mesher {
    look: Arc<Look>,
    states: Box<[u16; EDGE * EDGE * EDGE]>,
    light: Box<[[u8; 2]; EDGE * EDGE * EDGE]>,
    quads: [[Vec<[Vertex; 4]>; GROUPS]; 2],
    translucent: Vec<[Vertex; 4]>,
    shaded: [Vec<[Corner; 4]>; 3],
    /// Of the job.
    nether: bool,
}

impl Mesher {
    pub fn new(look: Arc<Look>) -> Self {
        Self {
            look,
            states: Box::new([0; _]),
            light: Box::new([[0; 2]; _]),
            quads: Default::default(),
            translucent: Vec::new(),
            shaded: Default::default(),
            nether: false,
        }
    }

    pub fn mesh(&mut self, job: &Job) -> Mesh {
        let center = job.center();
        if let Blocks::One(state) = center.blocks
            && self.look.table.state(state).is(flags::AIR)
        {
            return Mesh { openings: Openings::ALL, ..Mesh::default() };
        }
        self.gather(job);
        self.nether = job.nether;
        let mut mesh = Mesh { openings: self.openings(), ..Mesh::default() };
        let look = Arc::clone(&self.look);
        // One biome around the whole section is the usual case and needs no blending.
        let uniform = {
            let mut biomes = job.sections.iter().flatten().map(|s| if let Blocks::One(b) = s.biomes { Some(b) } else { None });
            let first = biomes.next().flatten();
            first.filter(|_| biomes.all(|b| b == first)).and_then(|b| job.biomes.get(usize::from(b)).copied())
        };
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let position = [x, y, z];
                    let here = cell(position);
                    let id = self.states[here];
                    let state = look.table.state(id);
                    if state.is(flags::AIR) {
                        continue;
                    }
                    let tint = |kind: Tint| match kind {
                        Tint::Color(color) => color,
                        // The patches of swamps have soft borders too.
                        kind => uniform
                            .filter(|b| !b.swamp)
                            .map_or_else(|| blended(job, position, kind), |biome| pick(biome, kind, [0; 2])),
                    };
                    if state.has_model {
                        self.model(&look, job, &mut mesh, position, here, id, &tint);
                    }
                    if state.fluid != Fluid::None {
                        self.fluid(&look, &mut mesh, position, here, state.fluid, &tint);
                    }
                }
            }
        }
        if look.shading.is_some() {
            for quads in &mut self.shaded[..2] {
                // The outer ones first: they hide what is behind them, which saves the pack's work there.
                let outer = |q: &[Corner; 4]| {
                    let [x, y, z, _] = q[0].normal.map(f32::from);
                    Vec3::new(x, y, z).dot(Vec3::from_array(q[0].position) + Vec3::from_array(q[2].position) - 16.0)
                };
                quads.sort_by(|a, b| group(a).cmp(&group(b)).then(outer(b).total_cmp(&outer(a))));
            }
            mesh.shaded = std::array::from_fn(|i| self.shaded[i].drain(..).flatten().collect());
            return mesh;
        }
        let quads = self.quads.iter().flatten().map(Vec::len).sum::<usize>() + self.translucent.len();
        mesh.vertices.reserve_exact(quads * 4);
        for (counts, groups) in mesh.groups.iter_mut().zip(&mut self.quads) {
            for (count, group) in counts.iter_mut().zip(groups) {
                *count = group.len() as u32;
                mesh.vertices.extend(group.drain(..).flatten());
            }
        }
        mesh.vertices.extend(self.translucent.drain(..).flatten());
        mesh
    }

    fn gather(&mut self, job: &Job) {
        for y in -1..=16 {
            for z in -1..=16 {
                let row = cell([-1, y, z]);
                let mut fill = |range: std::ops::Range<i32>| {
                    let (section, index) = job.section([range.start, y, z]);
                    for (i, x) in range.enumerate() {
                        let at = row + (x + 1) as usize;
                        (self.states[at], self.light[at]) = match section {
                            Some(s) => (s.blocks.get(index + i), [s.sky.get(index + i), s.block_light.get(index + i)]),
                            None if y < 0 => (AIR, [0, 0]),
                            // Dark means that the server sent nothing for up there.
                            None => (AIR, [if matches!(job.sky_above, Light::Dark) { 0 } else { 15 }, 0]),
                        };
                    }
                };
                fill(-1..0);
                fill(0..16);
                fill(16..17);
            }
        }
    }

    /// Follows the see-through blocks from side to side.
    fn openings(&self) -> Openings {
        let solid = |at: usize| self.look.table.state(self.states[at]).is(flags::SOLID);
        let mut closed = [false; EDGE * EDGE * EDGE];
        let mut count = 0;
        for y in -1..=16 {
            for z in -1..=16 {
                for x in -1..=16 {
                    let at = cell([x, y, z]);
                    let inside = [x, y, z].iter().all(|v| (0..16).contains(v));
                    closed[at] = !inside || solid(at);
                    count += usize::from(inside && closed[at]);
                }
            }
        }
        if count < 256 {
            // Too few to wall off one side from another.
            return Openings::ALL;
        }
        let mut openings = 0;
        let mut open = Vec::with_capacity(256);
        for start in 0..closed.len() {
            if closed[start] {
                continue;
            }
            closed[start] = true;
            open.push(start);
            let mut sides = 0u64;
            while let Some(at) = open.pop() {
                let (x, z, y) = (at % EDGE, at / EDGE % EDGE, at / (EDGE * EDGE));
                for (side, touches) in [y == 1, y == 16, z == 1, z == 16, x == 1, x == 16].into_iter().enumerate() {
                    sides |= u64::from(touches) << side;
                }
                for step in STEP.into_iter().flat_map(|s| [s, -s]) {
                    let next = at.wrapping_add_signed(step);
                    if !closed[next] {
                        closed[next] = true;
                        open.push(next);
                    }
                }
            }
            for side in 0..6 {
                if sides >> side & 1 != 0 {
                    openings |= sides << (side * 6);
                }
            }
        }
        Openings(openings)
    }

    #[expect(clippy::too_many_arguments, reason = "all of it belongs to one block")]
    fn model(
        &mut self,
        look: &Look,
        job: &Job,
        mesh: &mut Mesh,
        position: [i32; 3],
        here: usize,
        id: u16,
        tint: &impl Fn(Tint) -> [u8; 3],
    ) {
        let state = look.table.state(id);
        let world: [i32; 3] = std::array::from_fn(|i| job.position[i] * 16 + position[i]);
        let random = scatter(world);
        let mut origin = Vec3::from_array(position.map(|v| v as f32));
        if state.is(flags::OFFSET) {
            let random = scatter([world[0], 0, world[2]]);
            origin += Vec3::new((random & 15) as f32 / 30.0 - 0.25, 0.0, (random >> 4 & 15) as f32 / 30.0 - 0.25);
        }
        // Down, up, north, south, west, east, and not yet known.
        let mut hidden = [None; 6];
        for quad in look.models.quads(id, random) {
            if let Some(side) = quad.cull {
                let side = side as usize;
                let neighbor = self.states[here.wrapping_add_signed(step(Direction::ALL[side]))];
                if *hidden[side].get_or_insert_with(|| look.table.hides(neighbor, id, side)) {
                    continue;
                }
            }
            let base = quad.tint.and_then(|t| state.tints.get(usize::from(t))).map_or([255; 3], |&t| tint(t));
            let lit = self.shade(look, quad, here, state.is(flags::SOLID), base, state.light);
            if let Some(shading) = &look.shading {
                let corner = |i: usize| Corner {
                    position: (origin + quad.corners[i]).to_array(),
                    color: [lit[i].color[0], lit[i].color[1], lit[i].color[2], lit[i].open],
                    uv: shading.sheet.place(quad.layer, quad.uv[i]),
                    light: Corner::light(lit[i].light),
                    ..Corner::default()
                };
                let mut corners = std::array::from_fn(corner);
                shading.finish(&mut corners, id, false, position);
                if quad.pass == Pass::Translucent {
                    mesh.translucent.push(origin + quad.corners.iter().sum::<Vec3>() / 4.0);
                }
                self.shaded[quad.pass as usize].push(corners);
                continue;
            }
            let vertex = |i: usize| Vertex::new(origin + quad.corners[i], quad.uv[i], quad.layer, lit[i].color, lit[i].light);
            // The middle line goes where the corners differ less, or a dark corner would spread over the whole quad.
            let bright = |i: usize| lit[i].color.iter().chain(&lit[i].light).map(|&v| u32::from(v)).sum::<u32>();
            let turn = usize::from(bright(0) + bright(2) < bright(1) + bright(3));
            let quad_vertices = std::array::from_fn(|i| vertex((i + turn) % 4));
            let group = if quad.aligned { quad.facing as usize } else { GROUPS - 1 };
            match quad.pass {
                Pass::Solid => self.quads[0][group].push(quad_vertices),
                Pass::Cutout => self.quads[1][group].push(quad_vertices),
                Pass::Translucent => {
                    mesh.translucent.push(origin + quad.corners.iter().sum::<Vec3>() / 4.0);
                    self.translucent.push(quad_vertices);
                }
            }
        }
    }

    /// Colour and light of the four corners.
    fn shade(&self, look: &Look, quad: &Quad, here: usize, full: bool, base: [u8; 3], own_light: u8) -> [Lit; 4] {
        let normal = quad.facing.normal();
        let axis = normal.iter().position(|&v| v != 0).unwrap_or(1);
        let border = if normal[axis] > 0 { 1.0 } else { 0.0 };
        let at_border = full || quad.corners.iter().all(|c| (c[axis] - border).abs() < 1e-3);
        let front = if at_border { here.wrapping_add_signed(step(quad.facing)) } else { here };
        let (brightness, apart) = match &look.shading {
            Some(s) => (if s.old_light { brightness(quad.shade, self.nether) } else { 1.0 }, s.open_apart),
            None => (brightness(quad.shade, self.nether), false),
        };
        let emission = quad.emission.max(own_light);
        let finish = |occlusion: f32, [sky, block]: [f32; 2]| {
            let light = [sky, block.max(f32::from(emission))].map(|v| (v * 17.0).round() as u8);
            let dark = if apart { brightness } else { brightness * occlusion };
            let open = if apart { (occlusion * 255.0).round() as u8 } else { 255 };
            Lit { color: base.map(|c| (f32::from(c) * dark).round() as u8), open, light }
        };
        if !quad.occlusion {
            return [finish(1.0, self.light[front].map(f32::from)); 4];
        }
        let (a, b) = [(1, 2), (0, 2), (0, 1)][axis];
        let sample = |at: usize| {
            let state = look.table.state(self.states[at]);
            (state.shade, self.light[at], state.is(flags::SOLID))
        };
        let center = sample(front);
        // Occlusion, sky and block light where the four corners of the side are.
        let corners = [(-1, -1), (1, -1), (-1, 1), (1, 1)].map(|(da, db)| {
            let (da, db) = (STEP[a] * da, STEP[b] * db);
            let (side_a, side_b) = (sample(front.wrapping_add_signed(da)), sample(front.wrapping_add_signed(db)));
            let corner = if side_a.2 && side_b.2 { side_a } else { sample(front.wrapping_add_signed(da + db)) };
            let mut sum = [0.0; 3];
            for (shade, light, _) in [center, side_a, side_b, corner] {
                // Nothing shines inside a solid block. It must not darken what is next to it.
                let light = if light == [0, 0] { center.1 } else { light };
                sum[0] += shade / 4.0;
                sum[1] += f32::from(light[0]) / 4.0;
                sum[2] += f32::from(light[1]) / 4.0;
            }
            sum
        });
        quad.corners.map(|corner| {
            let (u, v) = (corner[a].clamp(0.0, 1.0), corner[b].clamp(0.0, 1.0));
            let weights = [(1.0 - u) * (1.0 - v), u * (1.0 - v), (1.0 - u) * v, u * v];
            let mix = |i: usize| corners.iter().zip(weights).map(|(c, w)| c[i] * w).sum::<f32>();
            finish(mix(0), [mix(1), mix(2)])
        })
    }

    fn fluid(
        &mut self,
        look: &Look,
        mesh: &mut Mesh,
        position: [i32; 3],
        here: usize,
        kind: Fluid,
        tint: &impl Fn(Tint) -> [u8; 3],
    ) {
        let table = &look.table;
        let own = table.state(self.states[here]);
        // Water and a mod's fluid do not become one.
        let same =
            |s: &State| s.fluid == kind && s.foreign_fluid == own.foreign_fluid && (!own.foreign_fluid || s.block == own.block);
        let state = |dx: i32, dy: i32, dz: i32| {
            let at = here.wrapping_add_signed(dx as isize * STEP[0] + dy as isize * STEP[1] + dz as isize * STEP[2]);
            (table.state(self.states[at]), self.light[at])
        };
        // How full the block next to it is. `None` for something the fluid cannot flow into.
        let level = |dx: i32, dz: i32| {
            let (s, _) = state(dx, 0, dz);
            if !same(s) {
                return if s.is(flags::SOLID) { None } else { Some(0.0) };
            }
            Some(if same(state(dx, 1, dz).0) { 1.0 } else { f32::from(s.fluid_amount) / 9.0 })
        };
        let corner = |dx: i32, dz: i32| {
            let around = [level(0, 0), level(dx, 0), level(0, dz), level(dx, dz)];
            let (mut sum, mut weights) = (0.0, 0.0);
            for level in around.into_iter().flatten() {
                if level >= 1.0 {
                    return 1.0;
                }
                // Full blocks hold the surface up.
                let weight = if level >= 0.8 { 10.0 } else { 1.0 };
                sum += level * weight;
                weights += weight;
            }
            sum / weights
        };
        let covered = same(state(0, 1, 0).0);
        // North west, south west, south east, north east.
        let heights = if covered { [1.0; 4] } else { [corner(-1, -1), corner(-1, 1), corner(1, 1), corner(1, -1)] };
        let (still, flowing) = if kind == Fluid::Water { (0, 1) } else { (2, 3) };
        let [mut still, mut flowing] = [still, flowing].map(|i| look.models.fluids[i]);
        if own.foreign_fluid {
            still = look.models.particles[usize::from(self.states[here])];
            flowing = look.models.flowing.get(&still).copied().unwrap_or(still);
        }
        // Many mods use the gray pictures of water.
        let color = if kind == Fluid::Water && still == look.models.fluids[0] { tint(Tint::Water) } else { [255; 3] };
        let glow = if kind == Fluid::Lava { 15 } else { own.light };
        let origin = Vec3::from_array(position.map(|v| v as f32));

        let mut out: Vec<Face> = Vec::new();
        let here_light = self.light[here];
        let above_light = state(0, 1, 0).1;
        let top_light = [here_light[0].max(above_light[0]), here_light[1].max(above_light[1])];
        let places = [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)];
        if !covered && !(heights == [1.0; 4] && state(0, 1, 0).0.is(flags::SOLID)) {
            let flow = {
                let own = level(0, 0).unwrap_or(0.0);
                let drop = |dx, dz| {
                    level(dx, dz).map_or(0.0, |other| {
                        // An empty neighbour above more of the fluid is the edge of a fall.
                        if other == 0.0 && !same(state(dx, -1, dz).0) { 0.0 } else { own - other }
                    })
                };
                [drop(1, 0) - drop(-1, 0), drop(0, 1) - drop(0, -1)]
            };
            let (layer, uv) = if flow == [0.0, 0.0] {
                (still, places.map(|(x, z)| [x, z]))
            } else {
                // The texture is twice as large, turned so that it runs with the stream.
                let length = flow[0].hypot(flow[1]);
                let [fx, fz] = flow.map(|v| v / length);
                (
                    flowing,
                    places.map(|(x, z)| {
                        let (x, z) = (x - 0.5, z - 0.5);
                        [0.5 + (x * -fz + z * fx) * 0.5, 0.5 + (x * -fx + z * -fz) * -0.5]
                    }),
                )
            };
            let corners = std::array::from_fn(|i| Vec3::new(places[i].0, heights[i] - 0.001, places[i].1));
            out.push(Face { corners, uv, layer, side: Direction::Up, light: top_light, both: true });
        }
        let below = state(0, -1, 0);
        if !same(below.0) && !below.0.is(flags::SOLID) {
            let corners = [(0.0, 1.0), (0.0, 0.0), (1.0, 0.0), (1.0, 1.0)].map(|(x, z)| Vec3::new(x, 0.001, z));
            let uv = places.map(|(x, z)| [x, z]);
            out.push(Face { corners, uv, layer: still, side: Direction::Down, light: below.1, both: false });
        }
        for (side, left, right) in
            [(Direction::North, 3, 0), (Direction::South, 1, 2), (Direction::West, 0, 1), (Direction::East, 2, 3)]
        {
            let [dx, _, dz] = side.normal();
            let (neighbor, light) = state(dx, 0, dz);
            if same(neighbor) || neighbor.is(flags::SOLID) {
                continue;
            }
            let inset = Vec3::new(dx as f32, 0.0, dz as f32) * -0.001;
            let place = |i: usize, y: f32| Vec3::new(places[i].0, y, places[i].1) + inset;
            let corners = [place(left, heights[left]), place(left, 0.0), place(right, 0.0), place(right, heights[right])];
            let uv = [[0.0, (1.0 - heights[left]) / 2.0], [0.0, 0.5], [0.5, 0.5], [0.5, (1.0 - heights[right]) / 2.0]];
            let light = [light[0].max(here_light[0]), light[1].max(here_light[1])];
            out.push(Face { corners, uv, layer: flowing, side, light, both: true });
        }
        for Face { corners, uv, layer, side, light, both } in out {
            let light = [light[0], light[1].max(glow)].map(|v| v * 17);
            if let Some(shading) = &look.shading {
                let mut quad = std::array::from_fn(|i| Corner {
                    position: (origin + corners[i]).to_array(),
                    color: [color[0], color[1], color[2], 255],
                    uv: shading.sheet.place(layer, uv[i]),
                    light: Corner::light(light),
                    ..Corner::default()
                });
                shading.finish(&mut quad, self.states[here], true, position);
                if kind == Fluid::Lava {
                    self.shaded[0].push(quad);
                } else {
                    // Its back is drawn as well, so it is there only once.
                    mesh.translucent.push(origin + corners.iter().sum::<Vec3>() / 4.0);
                    self.shaded[2].push(quad);
                }
                continue;
            }
            let color = color.map(|c| (f32::from(c) * brightness(side, self.nether)).round() as u8);
            let quad: [Vertex; 4] = std::array::from_fn(|i| Vertex::new(origin + corners[i], uv[i], layer, color, light));
            let back = [quad[3], quad[2], quad[1], quad[0]];
            if kind == Fluid::Lava {
                self.quads[0][side as usize].push(quad);
                continue;
            }
            // Water is also seen from below and from within.
            for quad in [Some(quad), both.then_some(back)].into_iter().flatten() {
                mesh.translucent.push(origin + corners.iter().sum::<Vec3>() / 4.0);
                self.translucent.push(quad);
            }
        }
    }
}

/// Quads that face the same way have the same number.
fn group(quad: &[Corner; 4]) -> usize {
    let [x, y, z, _] = quad[0].normal;
    Direction::ALL.iter().position(|d| d.normal().map(|v| v * 127) == [x, y, z].map(i32::from)).unwrap_or(GROUPS - 1)
}

fn step(side: Direction) -> isize {
    side.normal().iter().zip(STEP).map(|(&v, step)| v as isize * step).sum()
}

/// How bright a side is in daylight, by direction.
fn brightness(side: Direction, nether: bool) -> f32 {
    match side {
        Direction::Down | Direction::Up if nether => 0.9,
        Direction::Down => 0.5,
        Direction::Up => 1.0,
        Direction::North | Direction::South => 0.8,
        Direction::West | Direction::East => 0.6,
    }
}

/// `place` is x and z in the world.
fn pick(biome: Biome, kind: Tint, place: [i32; 2]) -> [u8; 3] {
    match kind {
        Tint::Color(color) => color,
        Tint::Grass => biome.grass_at(place[0], place[1]),
        Tint::Foliage => biome.foliage,
        Tint::DryFoliage => biome.dry_foliage,
        Tint::Water => biome.water,
    }
}

/// The mean over 5x5 blocks, so that biomes have no hard borders.
fn blended(job: &Job, [x, y, z]: [i32; 3], kind: Tint) -> [u8; 3] {
    let mut sum = [0; 3];
    for dz in -2..=2 {
        for dx in -2..=2 {
            let place = [job.position[0] * 16 + x + dx, job.position[2] * 16 + z + dz];
            let color = pick(job.biome([x + dx, y, z + dz]), kind, place);
            (0..3).for_each(|i| sum[i] += u32::from(color[i]));
        }
    }
    sum.map(|v| (v / 25) as u8)
}

/// A number that looks random but is always the same for a position.
fn scatter([x, y, z]: [i32; 3]) -> u32 {
    let mut v =
        (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ (z as u32).wrapping_mul(0xC2B2_AE3D);
    v = (v ^ v >> 15).wrapping_mul(0x2C1B_3C6D);
    v = (v ^ v >> 12).wrapping_mul(0x297A_2D39);
    v ^ v >> 15
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesher() -> Mesher {
        // Air and stone.
        let table = r#"{"blocks":[["air",0.6,1,1,0,false,""],["stone",0.6,1,1,0,false,""]],"shapes":[[],[0,0,0,1,1,1]],"states":[
            [0,"",1,0,0,0,0,0,0,1,0,"INVISIBLE","",0,[]],[1,"",6,0,15,1,1,1,0,0.2,1.5,"MODEL","",0,[]]]}"#;
        let table = BlockTable::parse(table).unwrap();
        Mesher::new(Arc::new(Look { table, models: Models::default(), shading: None }))
    }

    #[test]
    fn water_and_a_fluid_of_a_mod_do_not_become_one() {
        let state = |block: u8, fluid: &str| format!(r#"[{block},"",0,0,1,0,0,0,0,1,100,"MODEL","{fluid}",8,[]]"#);
        let states = [state(0, ""), state(1, "water"), state(2, "mod:slush")].join(",");
        let blocks = ["air", "water", "mod:slush"].map(|name| format!(r#"["{name}",0.6,1,1,0,false,""]"#)).join(",");
        let table = BlockTable::parse(&format!(r#"{{"blocks":[{blocks}],"shapes":[[]],"states":[{states}]}}"#)).unwrap();
        let mut models = Models::default();
        models.particles = vec![0, 0, 5];
        let mut mesher = Mesher::new(Arc::new(Look { table, models, shading: None }));
        let mut faces = |next: u16| {
            let mut blocks = Blocks::One(0);
            blocks.set(Blocks::index(5, 5, 5), 1);
            blocks.set(Blocks::index(6, 5, 5), next);
            let sections =
                std::array::from_fn(|i| (i == 13).then(|| Arc::new(Section { blocks: blocks.clone(), ..EMPTY.clone() })));
            let job = Job { sections, sky_above: Light::Full, position: [0; 3], biomes: Arc::default(), nether: false };
            mesher.mesh(&job).translucent.len()
        };
        // The two sides that touch, each seen from both sides.
        assert_eq!(faces(2), faces(1) + 4);
    }

    #[test]
    fn a_wall_separates_two_sides() {
        let mut blocks = Blocks::One(0);
        for y in 0..16 {
            for z in 0..16 {
                blocks.set(Blocks::index(8, y, z), 1);
            }
        }
        let job = |blocks: Blocks| Job {
            sections: std::array::from_fn(|i| (i == 13).then(|| Arc::new(Section { blocks: blocks.clone(), ..EMPTY.clone() }))),
            sky_above: Light::Full,
            position: [0; 3],
            biomes: Arc::default(),
            nether: false,
        };
        let [west, east, up] = [Direction::West, Direction::East, Direction::Up].map(|d| d as usize);
        let wall = mesher().mesh(&job(blocks.clone())).openings;
        assert!(!wall.connects(west, east) && wall.connects(west, up) && wall.connects(up, east));
        blocks.set(Blocks::index(8, 3, 3), 0);
        assert!(mesher().mesh(&job(blocks)).openings.connects(west, east), "one hole is enough");
        assert_eq!(mesher().mesh(&job(Blocks::One(1))).openings, Openings(0));
    }
}
