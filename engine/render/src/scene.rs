//! Everything that is built anew for each frame: mobs, items, particles, sky and interface.

use std::ops::Range;

use glam::Vec3;

use crate::atlas::{Atlas, Rect};

/// Not darkened by the light around it.
pub const BRIGHT: u8 = 1;
pub const NO_FOG: u8 = 2;
/// Enchanted: a pattern moves over it.
pub const GLINT: u8 = 4;
/// A look into the sky behind an end portal. `uv` is the upper left corner of its picture and `light` the width.
pub const PORTAL: u8 = 8;

/// For shader packs, which draw these differently.
pub const CLOUD: u8 = 16;
pub const WEATHER: u8 = 32;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Point {
    /// In the world: blocks from the camera. In the interface: pixels from the upper left corner, and 0 to 1 for the depth.
    pub position: Vec3,
    /// Pixels of the atlas, or 0 to 1 for a block texture.
    pub uv: [f32; 2],
    pub color: [u8; 4],
    /// Sky and block light, 0 to 255.
    pub light: [u8; 2],
    pub flags: u8,
    /// How red the point is, for something that was hurt.
    pub hurt: u8,
    /// 0 for the atlas, otherwise the layer of the block texture plus one.
    pub layer: u32,
}

/// Quads that are drawn together: four points each, against the clock seen from the front.
#[derive(Clone, Debug, Default)]
pub struct Batch(pub Vec<Point>);

impl Batch {
    pub fn quad(&mut self, points: [Point; 4]) {
        self.0.extend_from_slice(&points);
    }

    /// A rectangle of the interface. `corners` of the texture as [`Rect::corners`] gives them.
    pub fn rect(&mut self, [x, y, width, height]: [f32; 4], depth: f32, texture: Rect, color: [u8; 4]) {
        let places = [[x, y], [x, y + height], [x + width, y + height], [x + width, y]];
        let uv = texture.corners();
        self.quad(std::array::from_fn(|i| Point {
            position: Vec3::new(places[i][0], places[i][1], depth),
            uv: uv[i],
            color,
            flags: BRIGHT | NO_FOG,
            ..Point::default()
        }));
    }

    pub fn fill(&mut self, area: [f32; 4], depth: f32, color: [u8; 4]) {
        self.rect(area, depth, Atlas::WHITE, color);
    }

    /// A line in the world that is `width` thick at a distance of one block.
    pub fn line(&mut self, from: Vec3, to: Vec3, width: f32, color: [u8; 4]) {
        let along = to - from;
        let side = |at: Vec3| along.cross(at).normalize_or_zero() * at.length() * width * 0.5;
        let (a, b) = (side(from), side(to));
        let uv = [Atlas::WHITE.x, Atlas::WHITE.y];
        self.quad([from + a, from - a, to - b, to + b].map(|position| Point {
            position,
            uv,
            color,
            flags: BRIGHT,
            ..Point::default()
        }));
    }
}

/// What one frame shows besides the terrain, in the order of drawing.
#[derive(Debug, Default)]
pub struct Scene {
    /// Behind everything.
    pub sky: Batch,
    /// Adds its light to what is behind.
    pub glow: Batch,
    pub solid: Batch,
    /// Darkens what is behind it: cracks in blocks.
    pub cracks: Batch,
    /// Unseen, but water behind it is not drawn: the inside of boats.
    pub mask: Batch,
    /// Seen through walls.
    pub through: Batch,
    pub translucent: Batch,
    /// Held things, in blocks from the eye: x right, y up, z back.
    pub hand: Batch,
    /// Shows the opposite of the colour behind it.
    pub inverted: Batch,
    /// Hearts, hotbar and the like. The pictures of Java mods lie over them.
    pub hud: Batch,
    pub interface: Batch,
    /// The pattern of enchanted things, a square in the atlas, and how many of its pixels it has moved.
    pub glint: Option<(Rect, [f32; 2])>,
    /// Seconds, for what moves in the shaders.
    pub time: f32,
    /// For shader packs.
    pub moment: crate::Moment,
}

impl Scene {
    fn batches(&self) -> [&Batch; 11] {
        [
            &self.sky,
            &self.glow,
            &self.solid,
            &self.cracks,
            &self.mask,
            &self.through,
            &self.translucent,
            &self.hand,
            &self.inverted,
            &self.hud,
            &self.interface,
        ]
    }

    pub fn clear(&mut self) {
        let Self { sky, glow, solid, cracks, mask, through, translucent, hand, inverted, hud, interface, .. } = self;
        [sky, glow, solid, cracks, mask, through, translucent, hand, inverted, hud, interface]
            .into_iter()
            .for_each(|b| b.0.clear());
    }
}

/// Place of each batch in the arrays below.
pub const SKY: usize = 0;
pub const GLOW: usize = 1;
pub const SOLID: usize = 2;
pub const CRACKS: usize = 3;
pub const MASK: usize = 4;
pub const THROUGH: usize = 5;
pub const TRANSLUCENT: usize = 6;
pub const HAND: usize = 7;
pub const INVERTED: usize = 8;
pub const HUD: usize = 9;
pub const INTERFACE: usize = 10;

pub struct Painter {
    pipelines: [wgpu::RenderPipeline; 11],
    points: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Quads that fit.
    capacity: usize,
    ranges: [Range<u32>; 11],
}

fn buffers(device: &wgpu::Device, capacity: usize) -> [wgpu::Buffer; 2] {
    let points = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scene"),
        size: (capacity * 4 * size_of::<Point>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let indices = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scene quads"),
        size: (capacity * 24) as u64,
        usage: wgpu::BufferUsages::INDEX,
        mapped_at_creation: true,
    });
    let order: Vec<u32> = (0..capacity as u32).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect();
    if let Ok(mut range) = indices.slice(..).get_mapped_range_mut() {
        range.copy_from_slice(bytemuck::cast_slice(&order));
    }
    indices.unmap();
    [points, indices]
}

impl Painter {
    pub fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        color: wgpu::TextureFormat,
        depth: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("scene.wgsl")).into()),
        });
        let blend = |src_factor, dst_factor| {
            let color = wgpu::BlendComponent { src_factor, dst_factor, operation: wgpu::BlendOperation::Add };
            Some(wgpu::BlendState { color, alpha: wgpu::BlendComponent::OVER })
        };
        use wgpu::BlendFactor as F;
        let normal = Some(wgpu::BlendState::ALPHA_BLENDING);
        // Vertex stage, blending, writes depth, depth bias.
        let kinds = [
            ("world", normal, false, 0),
            ("world", blend(F::SrcAlpha, F::One), false, 0),
            ("world", normal, true, 0),
            ("world", blend(F::Dst, F::Src), false, 16),
            ("world", blend(F::Zero, F::One), true, 0),
            ("world", normal, false, 0),
            ("world", normal, true, 0),
            ("hand", normal, true, 0),
            ("overlay", blend(F::OneMinusDst, F::OneMinusSrc), false, 0),
            ("overlay", normal, true, 0),
            ("overlay", normal, true, 0),
        ];
        let mut which = 0;
        let pipelines = kinds.map(|(vertex, blend, writes, bias)| {
            let far = [SKY, GLOW, THROUGH].contains(&which);
            which += 1;
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Point>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Unorm8x4, 3 => Uint8x4, 4 => Uint32],
                    })],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth,
                    depth_write_enabled: Some(writes),
                    depth_compare: Some(if far { wgpu::CompareFunction::Always } else { wgpu::CompareFunction::GreaterEqual }),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState { constant: bias, slope_scale: bias as f32 / 8.0, clamp: 0.0 },
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("paint"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: color, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        let capacity = 4096;
        let [points, indices] = buffers(device, capacity);
        Self { pipelines, points, indices, capacity, ranges: Default::default() }
    }

    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) {
        let batches = scene.batches();
        let quads = batches.iter().map(|b| b.0.len() / 4).sum::<usize>();
        if quads > self.capacity {
            self.capacity = quads.next_power_of_two();
            [self.points, self.indices] = buffers(device, self.capacity);
        }
        let mut start = 0;
        for (range, batch) in self.ranges.iter_mut().zip(batches) {
            let quads = (batch.0.len() / 4) as u32;
            if quads > 0 {
                queue.write_buffer(
                    &self.points,
                    u64::from(start) * 4 * size_of::<Point>() as u64,
                    bytemuck::cast_slice(&batch.0),
                );
            }
            *range = start * 6..(start + quads) * 6;
            start += quads;
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass, which: usize) {
        if !self.ranges[which].is_empty() {
            pass.set_pipeline(&self.pipelines[which]);
            pass.set_vertex_buffer(0, self.points.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(self.ranges[which].clone(), 0, 0..1);
        }
    }
}
