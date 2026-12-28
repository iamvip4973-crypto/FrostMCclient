//! The world on the graphics card: which sections are drawn, and the buffers they live in.

use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use frost_assets::Biome;
use frost_world::{AIR, Blocks, ChunkMap};
use glam::{DVec3, IVec3, Mat4, Vec3, Vec4};

use crate::arena::Arena;
use crate::mesh::{GROUPS, Job, Look, Mesh, Mesher, Openings, Vertex};

/// Vertex memory grows in steps of this size.
const PAGE_BYTES: u64 = 16 << 20;
const QUAD_BYTES: u64 = 4 * size_of::<Vertex>() as u64;
/// One draw takes at most this many quads. The start of the index buffer has plain indices for them.
const PLAIN_QUADS: u32 = 1 << 15;
/// Room for sorted indices of translucent quads.
const SORTED_QUADS: u32 = 1 << 18;
/// How much is sent to the graphics card in one frame, so that loading does not make it stutter.
const UPLOAD_BYTES: usize = 3 << 20;
const SORTS_PER_FRAME: usize = 24;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Draw {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}

#[derive(Debug)]
struct Uploaded {
    page: usize,
    /// In quads.
    start: u32,
    len: u32,
    groups: [[u32; GROUPS]; 2],
    translucent: u32,
    sorted: Option<Sorted>,
}

/// Translucent quads that have to be drawn from far to near.
#[derive(Debug)]
struct Sorted {
    /// Place in the index buffer, in quads.
    start: u32,
    centers: Vec<Vec3>,
    /// Where the camera was, relative to the section.
    from: Vec3,
}

#[derive(Debug, Default)]
struct Slot {
    position: [i32; 3],
    /// The chunk is loaded.
    present: bool,
    /// Has to be meshed again.
    dirty: bool,
    pending: bool,
    openings: Option<Openings>,
    uploaded: Option<Uploaded>,
    /// Sides through which the search reached it, and in which search.
    entered: u8,
    search: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub sections: usize,
    pub visible: usize,
    pub drawn: usize,
    pub quads: u64,
    pub waiting: usize,
    pub memory: u64,
}

/// A section that a shader pack has to draw differently from now on. Without a mesh there is nothing to draw.
pub struct News {
    pub slot: u32,
    pub position: [i32; 3],
    pub mesh: Option<Mesh>,
}

pub struct Terrain {
    device: wgpu::Device,
    queue: wgpu::Queue,
    jobs: Sender<Job>,
    results: Receiver<([i32; 3], Mesh)>,
    /// Sections that can be seen and could be built, but had to wait.
    behind: bool,
    in_flight: usize,
    max_in_flight: usize,
    slots: Vec<Slot>,
    /// Edge of the square of chunks that the slots cover, and the distance that is drawn.
    width: i32,
    distance: i32,
    min_section: i32,
    height: i32,
    /// Near to far, as found by the last search.
    visible: Vec<u32>,
    levels: Vec<Vec<u32>>,
    search: u32,
    searched_from: Option<IVec3>,
    stale: bool,
    biomes: Arc<Vec<Biome>>,
    /// Light comes from below too. For the next `reset`.
    pub nether: bool,

    pages: Vec<(wgpu::Buffer, Arena)>,
    indices: wgpu::Buffer,
    index_arena: Arena,
    sections: wgpu::Buffer,
    draws: wgpu::Buffer,
    draw_list: Vec<Draw>,
    /// Page and number of draws, for the solid, cutout and translucent pass.
    batches: [Vec<(usize, u32)>; 3],
    page_draws: Vec<Vec<Draw>>,
    scratch: Vec<u32>,
    /// Edges of the picture, and where it was taken.
    planes: [Vec4; 4],
    camera: DVec3,
    multi_draw: bool,
    pub stats: Stats,
    /// A shader pack draws the sections, not this.
    pub shaded: bool,
    pub news: Vec<News>,
    /// All sections are gone. Counts before the news.
    pub forget: bool,
    /// There is a world to be seen, even if it is only its sky.
    pub there: bool,
    /// Sections in the picture, near to far.
    pub in_view: Vec<u32>,
    /// How far away something may be, in blocks, and still throw a shadow into the picture.
    pub shadows: f32,
    /// Sections that are not seen but may throw a shadow.
    unseen: Vec<u32>,
}

fn quad_indices(quad: u32) -> [u32; 6] {
    [0, 1, 2, 2, 3, 0].map(|i| quad * 4 + i)
}

impl Terrain {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, look: &Arc<Look>, workers: usize) -> Self {
        let (jobs, job_queue) = channel::<Job>();
        let (sender, results) = channel();
        let job_queue = Arc::new(Mutex::new(job_queue));
        for _ in 0..workers {
            let (job_queue, sender, look) = (Arc::clone(&job_queue), sender.clone(), Arc::clone(look));
            std::thread::spawn(move || {
                let mut mesher = Mesher::new(look);
                loop {
                    let job = job_queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
                    let Ok(job) = job else { return };
                    if sender.send((job.position, mesher.mesh(&job))).is_err() {
                        return;
                    }
                }
            });
        }
        let indices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("indices"),
            size: u64::from(PLAIN_QUADS + SORTED_QUADS) * 24,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let plain: Vec<u32> = (0..PLAIN_QUADS).flat_map(quad_indices).collect();
        queue.write_buffer(&indices, 0, bytemuck::cast_slice(&plain));
        Self {
            jobs,
            results,
            behind: false,
            in_flight: 0,
            max_in_flight: workers * 6,
            slots: Vec::new(),
            width: 0,
            distance: 0,
            min_section: 0,
            height: 0,
            visible: Vec::new(),
            levels: Vec::new(),
            search: 0,
            searched_from: None,
            stale: true,
            biomes: Arc::default(),
            nether: false,
            pages: Vec::new(),
            indices,
            index_arena: Arena::new(PLAIN_QUADS..PLAIN_QUADS + SORTED_QUADS),
            sections: device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 16,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            }),
            draws: draw_buffer(device, 4096),
            draw_list: Vec::new(),
            batches: Default::default(),
            page_draws: Vec::new(),
            scratch: Vec::new(),
            planes: [Vec4::ZERO; 4],
            camera: DVec3::ZERO,
            multi_draw: device.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE),
            stats: Stats::default(),
            shaded: look.shading.is_some(),
            news: Vec::new(),
            forget: true,
            there: false,
            in_view: Vec::new(),
            shadows: 0.0,
            unseen: Vec::new(),
            device: device.clone(),
            queue: queue.clone(),
        }
    }

    /// Forgets everything, for a new world or another view distance.
    pub fn reset(&mut self, distance: i32, min_section: i32, height: usize, biomes: Vec<Biome>) {
        for slot in std::mem::take(&mut self.slots) {
            self.release(slot.uploaded);
        }
        self.news.clear();
        self.forget = true;
        // Results of jobs from the old world must not appear in the new one.
        while self.in_flight > 0 && self.results.recv().is_ok() {
            self.in_flight -= 1;
        }
        self.distance = distance;
        self.width = distance * 2 + 3;
        self.min_section = min_section;
        self.height = height as i32;
        let count = (self.width * self.width * self.height) as usize;
        self.slots.resize_with(count, Slot::default);
        self.levels.resize_with((self.width * 2 + self.height * 2) as usize, Vec::new);
        self.sections = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("section positions"),
            size: count as u64 * 16,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.visible.clear();
        self.biomes = Arc::new(biomes);
        self.stale = true;
    }

    /// Draws nothing until it is prepared again.
    pub fn hide(&mut self) {
        self.there = false;
        self.batches.iter_mut().for_each(Vec::clear);
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> Option<usize> {
        let y = y - self.min_section;
        (0..self.height)
            .contains(&y)
            .then(|| ((y * self.width + z.rem_euclid(self.width)) * self.width + x.rem_euclid(self.width)) as usize)
    }

    pub fn chunk_loaded(&mut self, [x, z]: [i32; 2]) {
        for y in self.min_section..self.min_section + self.height {
            let Some(index) = self.index([x, y, z]) else {
                continue;
            };
            if self.slots[index].present && self.slots[index].position != [x, y, z] {
                self.clear(index);
            }
            let slot = &mut self.slots[index];
            (slot.position, slot.present, slot.dirty) = ([x, y, z], true, true);
        }
        // What the neighbours show at their borders depends on this chunk.
        for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
            (self.min_section..self.min_section + self.height).for_each(|y| self.section_changed([x + dx, y, z + dz]));
        }
        self.stale = true;
    }

    pub fn chunk_unloaded(&mut self, [x, z]: [i32; 2]) {
        for y in self.min_section..self.min_section + self.height {
            if let Some(index) = self.index([x, y, z]).filter(|&i| self.slots[i].position == [x, y, z]) {
                self.clear(index);
            }
        }
        self.stale = true;
    }

    fn clear(&mut self, index: usize) {
        let slot = std::mem::take(&mut self.slots[index]);
        if self.shaded && slot.present {
            self.news.push(News { slot: index as u32, position: slot.position, mesh: None });
        }
        self.release(slot.uploaded);
    }

    pub fn section_changed(&mut self, position: [i32; 3]) {
        if let Some(index) = self.index(position)
            && self.slots[index].present
            && self.slots[index].position == position
        {
            self.slots[index].dirty = true;
        }
    }

    /// A block, and with it the corners of its neighbours.
    pub fn block_changed(&mut self, position: [i32; 3]) {
        let around: BTreeSet<_> = (0..27)
            .map(|i| [position[0] + i % 3 - 1, position[1] + i / 9 - 1, position[2] + i / 3 % 3 - 1].map(|v| v >> 4))
            .collect();
        around.into_iter().for_each(|section| self.section_changed(section));
    }

    fn release(&mut self, uploaded: Option<Uploaded>) {
        if let Some(old) = uploaded {
            self.pages[old.page].1.free(old.start, old.len);
            if let Some(sorted) = old.sorted {
                self.index_arena.free(sorted.start, old.translucent);
            }
            // The first pages are filled first, so those at the end become empty when there is less to show.
            while self.pages.len() > 1 && self.pages[self.pages.len() - 1].1.is_whole((PAGE_BYTES / QUAD_BYTES) as u32) {
                self.pages.pop();
            }
        }
    }

    /// Takes finished meshes, starts new ones and decides what this frame draws.
    pub fn prepare(&mut self, map: &ChunkMap, camera: DVec3, view_projection: &Mat4) {
        if self.slots.is_empty() {
            return;
        }
        let section = (camera / 16.0).floor().as_ivec3();
        self.there = true;
        self.receive(camera);
        if self.stale || self.searched_from != Some(section) {
            self.stale = false;
            self.searched_from = Some(section);
            self.find_visible(section);
        }
        self.start_jobs(map);
        self.build_draws(section, camera, view_projection);
    }

    fn receive(&mut self, camera: DVec3) {
        let mut bytes = 0;
        while bytes < UPLOAD_BYTES
            && let Ok((position, mesh)) = self.results.try_recv()
        {
            self.in_flight -= 1;
            let Some(index) = self.index(position).filter(|&i| self.slots[i].position == position && self.slots[i].present)
            else {
                continue;
            };
            bytes += size_of_val(&mesh.vertices[..]) + mesh.shaded.iter().map(|s| size_of_val(&s[..])).sum::<usize>();
            self.slots[index].pending = false;
            if self.slots[index].openings != Some(mesh.openings) {
                self.slots[index].openings = Some(mesh.openings);
                self.stale = true;
            }
            if self.shaded {
                self.news.push(News { slot: index as u32, position, mesh: Some(mesh) });
                continue;
            }
            let old = self.slots[index].uploaded.take();
            self.release(old);
            self.slots[index].uploaded = self.upload(index, &mesh, camera);
        }
    }

    fn upload(&mut self, index: usize, mesh: &Mesh, camera: DVec3) -> Option<Uploaded> {
        let len = (mesh.vertices.len() / 4) as u32;
        if len == 0 || u64::from(len) * QUAD_BYTES > PAGE_BYTES {
            return None;
        }
        let found = self.pages.iter_mut().enumerate().find_map(|(i, page)| page.1.alloc(len).map(|start| (i, start)));
        let (page, start) = found.or_else(|| {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("terrain"),
                size: PAGE_BYTES,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut arena = Arena::new(0..(PAGE_BYTES / QUAD_BYTES) as u32);
            let start = arena.alloc(len)?;
            self.pages.push((buffer, arena));
            Some((self.pages.len() - 1, start))
        })?;
        self.queue.write_buffer(&self.pages[page].0, u64::from(start) * QUAD_BYTES, bytemuck::cast_slice(&mesh.vertices));
        let [x, y, z] = self.slots[index].position;
        self.queue.write_buffer(&self.sections, index as u64 * 16, bytemuck::cast_slice(&[x, y, z, 0]));
        let translucent = mesh.translucent.len() as u32;
        let mut uploaded = Uploaded { page, start, len, groups: mesh.groups, translucent, sorted: None };
        // Quads in one plane never cover each other. That is most water.
        let flat = (0..3).any(|axis| mesh.translucent.iter().all(|c| (c[axis] - mesh.translucent[0][axis]).abs() < 0.01));
        if !flat && let Some(start) = self.index_arena.alloc(translucent) {
            let mut sorted = Sorted { start, centers: mesh.translucent.clone(), from: Vec3::ZERO };
            self.sort(&mut sorted, relative(camera, [x, y, z]));
            uploaded.sorted = Some(sorted);
        }
        Some(uploaded)
    }

    fn sort(&mut self, sorted: &mut Sorted, camera: Vec3) {
        sorted.from = camera;
        let mut order: Vec<(f32, u32)> =
            sorted.centers.iter().enumerate().map(|(i, c)| (c.distance_squared(camera), i as u32)).collect();
        order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        self.scratch.clear();
        self.scratch.extend(order.iter().flat_map(|&(_, quad)| quad_indices(quad)));
        self.queue.write_buffer(&self.indices, u64::from(sorted.start) * 24, bytemuck::cast_slice(&self.scratch));
    }

    /// Walks from the camera's section outwards through the openings of each section. Sections behind walls are never
    /// reached. Follows the published idea of "cave culling": a path never turns back towards the camera.
    fn find_visible(&mut self, camera: IVec3) {
        self.search = self.search.wrapping_add(1);
        self.visible.clear();
        let (bottom, top) = (self.min_section, self.min_section + self.height - 1);
        let level = |p: [i32; 3]| {
            ((p[0] - camera.x).abs() + (p[1] - camera.y.clamp(bottom, top)).abs() + (p[2] - camera.z).abs()) as usize
        };
        let near = |p: [i32; 3], distance: i32| {
            let (dx, dz) = ((p[0] - camera.x).abs(), (p[2] - camera.z).abs());
            dx <= distance && dz <= distance && dx * dx + dz * dz <= (distance + 1) * (distance + 1)
        };
        if (bottom..=top).contains(&camera.y) {
            self.enter(camera.to_array(), 0x3F, 0);
        } else {
            // From above or below the world, everything on that side can be seen.
            let (y, side) = if camera.y > top { (top, 1) } else { (bottom, 0) };
            let square = -self.distance..=self.distance;
            for (dx, dz) in square.clone().flat_map(|dx| square.clone().map(move |dz| (dx, dz))) {
                let position = [camera.x + dx, y, camera.z + dz];
                if near(position, self.distance) {
                    self.enter(position, 1 << side, level(position));
                }
            }
        }
        for depth in 0..self.levels.len() {
            let mut here = std::mem::take(&mut self.levels[depth]);
            for &index in &here {
                let slot = &self.slots[index as usize];
                let position = slot.position;
                let openings = slot.openings.unwrap_or(Openings::ALL);
                let entered = slot.entered;
                self.visible.push(index);
                let away = [
                    position[1] <= camera.y,
                    position[1] >= camera.y,
                    position[2] <= camera.z,
                    position[2] >= camera.z,
                    position[0] <= camera.x,
                    position[0] >= camera.x,
                ];
                for (side, away) in away.into_iter().enumerate() {
                    let open = away
                        && (depth == 0 && entered == 0x3F
                            || (0..6).any(|from| entered >> from & 1 != 0 && openings.connects(from, side)));
                    if !open {
                        continue;
                    }
                    let mut next = position;
                    next[[1, 1, 2, 2, 0, 0][side]] += if side % 2 == 0 { -1 } else { 1 };
                    if near(next, self.distance) && depth + 1 < self.levels.len() {
                        self.enter(next, 1 << (side ^ 1), depth + 1);
                    }
                }
            }
            here.clear();
            self.levels[depth] = here;
        }
        self.unseen.clear();
        if self.shaded && self.shadows > 0.0 {
            let reach = (self.shadows / 16.0).ceil() as i32 + 1;
            let away = |p: [i32; 3]| (IVec3::from_array(p) - camera).length_squared();
            let unseen = self
                .slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.present && s.search != self.search && away(s.position) <= reach * reach);
            self.unseen.extend(unseen.map(|(i, _)| i as u32));
            self.unseen.sort_by_cached_key(|&i| away(self.slots[i as usize].position));
        }
    }

    fn enter(&mut self, position: [i32; 3], sides: u8, level: usize) {
        let Some(index) = self.index(position) else {
            return;
        };
        let slot = &mut self.slots[index];
        if !slot.present || slot.position != position {
            return;
        }
        if slot.search == self.search {
            slot.entered |= sides;
            return;
        }
        (slot.search, slot.entered) = (self.search, sides);
        self.levels[level].push(index as u32);
    }

    /// Whether something that can be seen waits for a worker, which is what Minecraft's client can say as well.
    pub fn is_busy(&self) -> bool {
        self.behind || self.in_flight > self.max_in_flight / 6
    }

    /// Whether a box in the world is in the picture that was prepared, and whether it is not wholly behind walls.
    pub fn sees(&self, low: DVec3, high: DVec3) -> [bool; 2] {
        let [from, to] = [low, high].map(|v| (v / 16.0).floor().as_ivec3());
        let mut sections =
            (from.x..=to.x).flat_map(|x| (from.y..=to.y).flat_map(move |y| (from.z..=to.z).map(move |z| [x, y, z])));
        let open = sections.any(|at| {
            let slot = self.index(at).map(|i| &self.slots[i]).filter(|s| s.present && s.position == at);
            slot.is_none_or(|s| s.search == self.search)
        });
        [inside(&self.planes, (low - self.camera).as_vec3(), (high - self.camera).as_vec3()), open]
    }

    fn start_jobs(&mut self, map: &ChunkMap) {
        let mut waiting = 0;
        let mut emptied = Vec::new();
        self.behind = false;
        for (&index, seen) in self.visible.iter().map(|i| (i, true)).chain(self.unseen.iter().map(|i| (i, false))) {
            let slot = &mut self.slots[index as usize];
            if !slot.dirty || slot.pending {
                continue;
            }
            // Air has nothing to draw, whatever happens around it.
            if map.section(slot.position).is_some_and(|s| matches!(s.blocks, Blocks::One(AIR))) {
                slot.dirty = false;
                if slot.openings.replace(Openings::ALL) != Some(Openings::ALL) {
                    self.stale = true;
                }
                emptied.extend(slot.uploaded.take());
                if self.shaded {
                    self.news.push(News { slot: index, position: slot.position, mesh: None });
                }
                continue;
            }
            // What only changes behind the player, such as flowing water, can wait until it is looked at.
            let low = (IVec3::from_array(slot.position).as_dvec3() * 16.0 - self.camera).as_vec3();
            if seen && !self.shaded && slot.openings.is_some() && !inside(&self.planes, low, low + 16.0) {
                continue;
            }
            waiting += 1;
            if self.in_flight >= self.max_in_flight {
                self.behind = true;
                continue;
            }
            if let Some(job) = Job::new(map, slot.position, &self.biomes, self.nether)
                && self.jobs.send(job).is_ok()
            {
                (slot.dirty, slot.pending) = (false, true);
                self.in_flight += 1;
            }
        }
        self.stats.waiting = waiting;
        emptied.into_iter().for_each(|old| self.release(Some(old)));
    }

    fn build_draws(&mut self, camera_section: IVec3, camera: DVec3, view_projection: &Mat4) {
        let rows = [view_projection.row(0), view_projection.row(1), view_projection.row(3)];
        self.planes = [rows[2] + rows[0], rows[2] - rows[0], rows[2] + rows[1], rows[2] - rows[1]];
        self.camera = camera;
        let offset = (camera - camera_section.as_dvec3() * 16.0).as_vec3();
        self.draw_list.clear();
        self.batches.iter_mut().for_each(Vec::clear);
        self.stats = Stats {
            sections: self.slots.iter().filter(|s| s.uploaded.is_some()).count(),
            visible: self.visible.len(),
            waiting: self.stats.waiting,
            memory: self.pages.len() as u64 * PAGE_BYTES,
            ..Stats::default()
        };
        self.page_draws.resize_with(self.pages.len(), Vec::new);
        let mut drawn = std::mem::take(&mut self.scratch);
        drawn.clear();
        for &index in &self.visible {
            let slot = &self.slots[index as usize];
            if slot.uploaded.is_some() {
                let min = ((IVec3::from_array(slot.position) - camera_section) * 16).as_vec3() - offset;
                if inside(&self.planes, min, min + 16.0) {
                    drawn.push(index);
                }
            }
        }
        self.stats.drawn = drawn.len();
        if self.shaded {
            self.in_view.clear();
            self.in_view.extend(self.visible.iter().filter(|&&index| {
                let min = ((IVec3::from_array(self.slots[index as usize].position) - camera_section) * 16).as_vec3() - offset;
                inside(&self.planes, min, min + 16.0)
            }));
            self.stats.drawn = self.in_view.len();
        }
        for pass in 0..2 {
            for &index in &drawn {
                let slot = &self.slots[index as usize];
                let Some(uploaded) = &slot.uploaded else {
                    continue;
                };
                let min = ((IVec3::from_array(slot.position) - camera_section) * 16).as_vec3() - offset;
                let (low, high) = (min.cmplt(Vec3::ZERO), (min + 16.0).cmpgt(Vec3::ZERO));
                // Quads that face up are visible from above the bottom of the section, and so on.
                let faces = [high.y, low.y, high.z, low.z, high.x, low.x, true];
                let mut start = uploaded.start + if pass == 1 { uploaded.groups[0].iter().sum() } else { 0 };
                let mut run = (start, 0);
                for (visible, len) in faces.into_iter().zip(uploaded.groups[pass]).chain([(false, 0)]) {
                    if visible {
                        run.1 += len;
                    } else {
                        if run.1 > 0 {
                            push(&mut self.page_draws[uploaded.page], 0, run.0, run.1, index);
                            self.stats.quads += u64::from(run.1);
                        }
                        run = (start + len, 0);
                    }
                    start += len;
                }
            }
            for (page, draws) in self.page_draws.iter_mut().enumerate().filter(|(_, d)| !d.is_empty()) {
                self.batches[pass].push((page, draws.len() as u32));
                self.draw_list.append(draws);
            }
        }
        let mut sorts = 0;
        for &index in drawn.iter().rev() {
            let Some(uploaded) = self.slots[index as usize].uploaded.as_ref().filter(|u| u.translucent > 0) else {
                continue;
            };
            let (page, translucent) = (uploaded.page, uploaded.translucent);
            let start = uploaded.start + uploaded.len - translucent;
            let first = uploaded.sorted.as_ref().map_or(0, |s| s.start);
            let before = self.draw_list.len();
            if first == 0 {
                push(&mut self.draw_list, 0, start, translucent, index);
            } else {
                self.draw_list.push(Draw {
                    index_count: translucent * 6,
                    instance_count: 1,
                    first_index: first * 6,
                    base_vertex: (start * 4) as i32,
                    first_instance: index,
                });
            }
            let added = (self.draw_list.len() - before) as u32;
            self.stats.quads += u64::from(translucent);
            match self.batches[2].last_mut() {
                Some((last, count)) if *last == page => *count += added,
                _ => self.batches[2].push((page, added)),
            }
        }
        for &index in &drawn {
            let slot = &mut self.slots[index as usize];
            let from = relative(camera, slot.position);
            let Some(sorted) = slot.uploaded.as_mut().and_then(|u| u.sorted.as_mut()) else {
                continue;
            };
            // The further away, the less a step changes the order.
            let moved = sorted.from.distance(from);
            if moved > 0.5 && moved > from.distance(Vec3::splat(8.0)) / 16.0 && sorts < SORTS_PER_FRAME {
                sorts += 1;
                let mut sorted = Sorted { start: sorted.start, centers: std::mem::take(&mut sorted.centers), from };
                self.scratch = Vec::new();
                self.sort(&mut sorted, from);
                if let Some(uploaded) = &mut self.slots[index as usize].uploaded {
                    uploaded.sorted = Some(sorted);
                }
            }
        }
        self.scratch = drawn;
        if self.draw_list.len() as u64 * size_of::<Draw>() as u64 > self.draws.size() {
            self.draws = draw_buffer(&self.device, self.draw_list.len().next_power_of_two() as u64);
        }
        self.queue.write_buffer(&self.draws, 0, bytemuck::cast_slice(&self.draw_list));
    }

    /// 0 is solid, 1 cutout, 2 translucent. The pipeline has to be set.
    pub fn draw(&self, pass: &mut wgpu::RenderPass, which: usize) {
        let mut first: u32 = self.batches[..which].iter().flatten().map(|b| b.1).sum();
        if self.batches[which].is_empty() {
            return;
        }
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_vertex_buffer(1, self.sections.slice(..));
        for &(page, count) in &self.batches[which] {
            pass.set_vertex_buffer(0, self.pages[page].0.slice(..));
            if self.multi_draw {
                pass.multi_draw_indexed_indirect(&self.draws, u64::from(first) * size_of::<Draw>() as u64, count);
            } else {
                for d in &self.draw_list[first as usize..(first + count) as usize] {
                    let indices = d.first_index..d.first_index + d.index_count;
                    pass.draw_indexed(indices, d.base_vertex, d.first_instance..d.first_instance + 1);
                }
            }
            first += count;
        }
    }
}

/// Splits what is too long for the plain indices.
fn push(draws: &mut Vec<Draw>, first_index: u32, mut start: u32, mut quads: u32, section: u32) {
    while quads > 0 {
        let len = quads.min(PLAIN_QUADS);
        draws.push(Draw {
            index_count: len * 6,
            instance_count: 1,
            first_index,
            base_vertex: (start * 4) as i32,
            first_instance: section,
        });
        (start, quads) = (start + len, quads - len);
    }
}

/// Whether some of a box may be between the edges of the picture.
fn inside(planes: &[Vec4; 4], low: Vec3, high: Vec3) -> bool {
    planes.iter().all(|p| {
        let normal = p.truncate();
        // The corner that lies furthest in the direction of the plane.
        normal.dot(Vec3::select(normal.cmpgt(Vec3::ZERO), high, low)) + p.w > 0.0
    })
}

fn relative(camera: DVec3, section: [i32; 3]) -> Vec3 {
    (camera - IVec3::from_array(section).as_dvec3() * 16.0).as_vec3()
}

fn draw_buffer(device: &wgpu::Device, draws: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("draws"),
        size: draws * size_of::<Draw>() as u64,
        usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_beside_the_picture_are_left_out() {
        let m = glam::camera::rh::proj::directx::perspective_infinite_reverse(1.2, 1.0, 0.05);
        let rows = [m.row(0), m.row(1), m.row(3)];
        let planes = [rows[2] + rows[0], rows[2] - rows[0], rows[2] + rows[1], rows[2] - rows[1]];
        let seen = |at: Vec3| inside(&planes, at - 1.0, at + 1.0);
        assert!(seen(Vec3::NEG_Z * 20.0) && seen(Vec3::ZERO), "ahead, and around the eyes");
        assert!(seen(Vec3::new(14.0, 0.0, -20.0)), "at the edge");
        assert!(!seen(Vec3::Z * 20.0) && !seen(Vec3::new(20.0, 0.0, -20.0)), "behind and beside");
    }
}
