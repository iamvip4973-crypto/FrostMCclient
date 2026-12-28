//! The graphics card, the picture and the order of drawing.

use std::sync::Arc;
use std::time::{Duration, Instant};

use frost_assets::{Image, Pass, Sprites};
use frost_shaders::ShaderPack;
use glam::camera::rh::proj::directx::perspective_infinite_reverse;
use glam::{DVec3, Mat4, Vec3};

use crate::atlas::Atlas;
use crate::mesh::{Look, Vertex};
use crate::overlay::Overlay;
use crate::scene::{self, Painter, Scene};
use crate::shaded::Shaded;
use crate::terrain::Terrain;
use crate::timer::Timer;

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Minecraft multiplies its colours as they are stored, without converting them to light. Frost must too, to look the same.
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub position: DVec3,
    /// In degrees, like Minecraft: 0 looks south, 90 west. Positive pitch looks down.
    pub yaw: f32,
    pub pitch: f32,
    /// Vertical, in degrees.
    pub fov: f32,
    /// How the head is tilted and shaken, on top of where it looks.
    pub tilt: Mat4,
}

impl View {
    pub fn matrix(&self, aspect: f32) -> Mat4 {
        perspective_infinite_reverse(self.fov.to_radians(), aspect, 0.05)
            * self.tilt
            * Mat4::from_rotation_x(self.pitch.to_radians())
            * Mat4::from_rotation_y((self.yaw + 180.0).to_radians())
    }

    pub fn direction(&self) -> Vec3 {
        let (yaw, pitch) = (self.yaw.to_radians(), self.pitch.to_radians());
        Vec3::new(-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub color: Vec3,
    pub fog: Vec3,
    pub fog_start: f32,
    pub fog_end: f32,
    /// Where the haze of the air begins, and where nothing is seen through it.
    pub haze: [f32; 2],
    /// 0 to 1.
    pub daylight: f32,
    pub tint: Vec3,
    pub ambient: Vec3,
}

impl Default for Sky {
    /// Nothing but black.
    fn default() -> Self {
        let none = Vec3::ZERO;
        Self {
            color: none,
            fog: none,
            fog_start: 0.0,
            fog_end: 1.0,
            haze: [0.0, f32::MAX],
            daylight: 0.0,
            tint: none,
            ambient: none,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Frame {
    view_projection: Mat4,
    camera_section: [i32; 3],
    fog_start: f32,
    camera_offset: Vec3,
    fog_end: f32,
    fog_color: Vec3,
    daylight: f32,
    sky_tint: Vec3,
    screen_width: f32,
    ambient: Vec3,
    screen_height: f32,
    hand_projection: Mat4,
    glint: [f32; 4],
    glint_moved: [f32; 2],
    haze: [f32; 2],
    time: f32,
    unused: [f32; 3],
}

pub struct Renderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    target: Target,
    size: [u32; 2],
    depth: wgpu::TextureView,
    frame: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    bindings: wgpu::BindGroup,
    pipelines: [wgpu::RenderPipeline; 3],
    sprites: wgpu::Texture,
    animations: Vec<frost_assets::Animation>,
    tick: u64,
    pub terrain: Terrain,
    pub atlas: Atlas,
    painter: Painter,
    /// What somebody else has drawn.
    /// One for each of those who may draw, the last one in front.
    pub overlays: [Overlay; 4],
    /// The next picture is kept in `shot`.
    pub shoot: bool,
    /// How long the last frame waited for the graphics card or the screen.
    pub waited: Duration,
    /// How many frames were drawn. One without a picture to draw into is none.
    pub frames: u64,
    pub shot: Option<Image>,
    pub timer: Timer,
    /// How many of the screen's pixels a shader pack draws in each direction, up to 1.
    pub shader_resolution: f32,
    /// Draws the world instead, if the player has a shader pack on, and where its picture arrives.
    shaded: Option<(Shaded, Overlay)>,
    /// The work of the last frame.
    last: Option<wgpu::SubmissionIndex>,
}

fn present_mode(can: &wgpu::SurfaceCapabilities, vsync: bool) -> wgpu::PresentMode {
    let fast = [wgpu::PresentMode::Immediate, wgpu::PresentMode::Mailbox];
    fast.into_iter().find(|m| !vsync && can.present_modes.contains(m)).unwrap_or(wgpu::PresentMode::Fifo)
}

enum Target {
    Window {
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
    },
    /// For tests and pictures.
    Texture(wgpu::Texture),
}

/// Threads that build meshes. The window, the network and the game need a core too.
fn workers() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1)).max(1)
}

/// What depends on the blocks and items: their pictures, and all pictures of the interface that were loaded so far.
fn wear(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    frame: &wgpu::Buffer,
    (size, layers): (usize, Vec<(Image, Pass)>),
) -> Result<(wgpu::Texture, Atlas, wgpu::BindGroup), String> {
    let count = layers.len() as u32;
    let most = device.limits().max_texture_array_layers;
    if count > most {
        return Err(format!("There are {count} textures of blocks, and this graphics card takes {most}."));
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sprites"),
        size: wgpu::Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: count },
        mip_level_count: size.ilog2() + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (layer, (image, pass)) in layers.into_iter().enumerate() {
        write_sprite(queue, &texture, layer as u32, &image.mips(pass));
    }
    let sampler =
        device.create_sampler(&wgpu::SamplerDescriptor { mipmap_filter: wgpu::MipmapFilterMode::Linear, ..Default::default() });
    let view = texture
        .create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
    let atlas = Atlas::new(device, queue);
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: frame.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&atlas.texture.create_view(&Default::default())),
            },
        ],
    });
    Ok((texture, atlas, bindings))
}

impl Renderer {
    /// Without a window it draws into a picture, see [`Self::picture`].
    pub fn new(
        window: Option<impl Into<wgpu::SurfaceTarget<'static>>>,
        size: [u32; 2],
        vsync: bool,
        look: &Arc<Look>,
        sprites: Sprites,
    ) -> Result<Self, String> {
        let mut description = wgpu::InstanceDescriptor::new_without_display_handle();
        description.backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12;
        if !cfg!(debug_assertions) {
            // We build the draw lists ourselves. Checking them again costs a compute pass for each.
            description.flags = wgpu::InstanceFlags::empty();
        }
        let instance = wgpu::Instance::new(description);
        let surface = window.map(|w| instance.create_surface(w)).transpose().map_err(|e| e.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface.as_ref(),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let most_layers = adapter.limits().max_texture_array_layers;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: adapter.features() & (wgpu::Features::INDIRECT_FIRST_INSTANCE | wgpu::Features::TIMESTAMP_QUERY),
            required_limits: wgpu::Limits { max_texture_array_layers: most_layers, ..wgpu::Limits::default() },
            // The default keeps blocks of up to 256 MB in reserve.
            // Pages of terrain are larger and get exactly what they need. In larger blocks half of the memory stays unused.
            memory_hints: wgpu::MemoryHints::Manual { suballocated_device_memory_block_size: 8 << 20..8 << 20 },
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;

        let target = match surface {
            Some(surface) => {
                let mut config = surface
                    .get_default_config(&adapter, size[0].max(1), size[1].max(1))
                    .ok_or("the window cannot be drawn to")?;
                config.format = COLOR;
                // For screenshots.
                config.usage |= surface.get_capabilities(&adapter).usages & wgpu::TextureUsages::COPY_SRC;
                config.present_mode = present_mode(&surface.get_capabilities(&adapter), vsync);
                config.view_formats.clear();
                surface.configure(&device, &config);
                Target::Window { surface, config }
            }
            None => Target::Texture(device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: extent(size),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOR,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })),
        };

        let frame = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: size_of::<Frame>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terrain"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("terrain.wgsl")).into()),
        });
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(
                    0,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(2, wgpu::ShaderStages::FRAGMENT, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(
                    3,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = ["solid", "cutout", "translucent"].map(|entry| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout {
                            array_stride: size_of::<Vertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &wgpu::vertex_attr_array![0 => Uint32x4],
                        }),
                        Some(wgpu::VertexBufferLayout {
                            array_stride: 16,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &wgpu::vertex_attr_array![1 => Sint32x4],
                        }),
                    ],
                },
                primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: (entry == "translucent").then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        let (texture, atlas, bindings) = wear(&device, &queue, &layout, &frame, (sprites.size, sprites.layers))?;
        Ok(Self {
            painter: Painter::new(&device, &pipeline_layout, COLOR, DEPTH),
            atlas,
            terrain: Terrain::new(&device, &queue, look, workers()),
            overlays: std::array::from_fn({
                let empty = Overlay::new(&device, &queue, COLOR, DEPTH);
                move |_| empty.clone()
            }),
            shoot: false,
            waited: Duration::ZERO,
            frames: 0,
            shot: None,
            timer: Timer::new(&device, &queue),
            shader_resolution: 1.0,
            shaded: None,
            last: None,
            depth: depth_buffer(&device, size),
            instance,
            adapter,
            target,
            size,
            frame,
            layout,
            bindings,
            pipelines,
            sprites: texture,
            animations: sprites.animations,
            tick: 0,
            device,
            queue,
        })
    }

    /// Takes other blocks and items, for a world with mods or without. With a shader pack, `look` must have its shading.
    pub fn dress(&mut self, look: &Arc<Look>, sprites: Sprites, pack: Option<ShaderPack>) -> Result<(), String> {
        // The old one goes first, because both need much memory.
        self.shaded = None;
        let shaded = pack.zip(look.shading.as_ref()).map(|(pack, shading)| {
            let edge = crate::atlas::SIZE as usize;
            Shaded::new(pack, "minecraft:overworld", self.size, shading.sheet, &sprites.layers, edge)
        });
        let mut shaded = shaded.transpose()?.map(|s| (s, self.overlays[0].clone()));
        if let Some((_, picture)) = &mut shaded {
            picture.clear();
            (picture.shown, picture.in_front) = (true, false);
        }
        let worn = wear(&self.device, &self.queue, &self.layout, &self.frame, (sprites.size, sprites.layers))?;
        (self.sprites, self.atlas, self.bindings) = worn;
        self.animations = sprites.animations;
        self.terrain = Terrain::new(&self.device, &self.queue, look, workers());
        if shaded.is_some() {
            // What is on it already came before anybody listened.
            self.atlas.listen();
        }
        self.shaded = shaded;
        Ok(())
    }

    /// Whether the graphics driver has given the shader pack up. The picture stands still until it is made anew.
    pub fn lost_pack(&self) -> bool {
        self.shaded.as_ref().is_some_and(|s| s.0.lost)
    }

    /// What the shader pack has wrong, if there is one.
    pub fn problems(&mut self) -> Vec<String> {
        self.shaded.as_mut().map_or_else(Vec::new, |s| std::mem::take(&mut s.0.problems))
    }

    pub fn description(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({}, {})", info.name, info.backend, info.driver_info)
    }

    /// Bytes of the graphics card's memory that Frost has taken, used or in reserve.
    pub fn memory(&self) -> Option<u64> {
        self.device.generate_allocator_report().map(|r| r.total_reserved_bytes)
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn aspect(&self) -> f32 {
        self.size[0] as f32 / self.size[1].max(1) as f32
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        let Target::Window { surface, config } = &mut self.target else { return };
        let mode = present_mode(&surface.get_capabilities(&self.adapter), vsync);
        if config.present_mode != mode {
            config.present_mode = mode;
            surface.configure(&self.device, config);
        }
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        if size == self.size || size.contains(&0) {
            return;
        }
        self.size = size;
        if let Target::Window { surface, config } = &mut self.target {
            [config.width, config.height] = size;
            surface.configure(&self.device, config);
        }
        self.depth = depth_buffer(&self.device, size);
    }

    /// Moves animated textures on by one tick.
    pub fn animate(&mut self) {
        self.tick += 1;
        for animation in &self.animations {
            if let Some(mips) = animation.at(self.tick) {
                write_sprite(&self.queue, &self.sprites, animation.layer.into(), &mips);
                if let Some((shaded, _)) = &self.shaded {
                    shaded.sprite(animation.layer.into(), &mips);
                }
            }
        }
    }

    /// Draws one frame. The terrain must be prepared for the same view.
    pub fn draw(&mut self, view: &View, sky: &Sky, scene: &Scene) {
        let start = Instant::now();
        let output = match &self.target {
            Target::Texture(texture) => Err(texture.clone()),
            Target::Window { surface, config } => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Ok(t),
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    surface.configure(&self.device, config);
                    return;
                }
                // Minimised or not ready: skip this frame.
                _ => return,
            },
        };
        self.waited = start.elapsed();
        self.frames += 1;
        let color = output.as_ref().map_or_else(|t| t, |o| &o.texture).create_view(&Default::default());
        let section = (view.position / 16.0).floor();
        let frame = Frame {
            view_projection: view.matrix(self.aspect()),
            camera_section: section.as_ivec3().to_array(),
            fog_start: sky.fog_start,
            camera_offset: (view.position - section * 16.0).as_vec3(),
            fog_end: sky.fog_end,
            fog_color: sky.fog,
            daylight: sky.daylight,
            sky_tint: sky.tint,
            screen_width: self.size[0] as f32,
            ambient: sky.ambient,
            screen_height: self.size[1] as f32,
            // Always the same, so that a wider view does not stretch what the player holds.
            hand_projection: perspective_infinite_reverse(70_f32.to_radians(), self.aspect(), 0.05),
            glint: scene.glint.map_or([0.0; 4], |(g, _)| [g.x, g.y, g.width * g.zoom, 0.0]),
            glint_moved: scene.glint.map_or([0.0; 2], |(_, moved)| moved),
            time: scene.time,
            haze: sky.haze,
            unused: [0.0; 3],
        };
        self.queue.write_buffer(&self.frame, 0, bytemuck::bytes_of(&frame));
        self.painter.upload(&self.device, &self.queue, scene);
        let through_pack = self.shaded.is_some() && self.terrain.there;
        if let Some((shaded, picture)) = &mut self.shaded {
            self.terrain.shadows = shaded.shadow_distance();
            shaded.hear(std::mem::take(&mut self.terrain.forget), self.terrain.news.drain(..));
            for (at, image) in self.atlas.news.iter_mut().flat_map(|n| n.drain(..)) {
                shaded.picture(at, &image);
            }
            if through_pack {
                let size = self.size.map(|s| ((s as f32 * self.shader_resolution).round() as u32).max(1));
                shaded.draw(size, view, sky, scene, &self.terrain.in_view, picture);
            }
        }
        self.atlas.tidy();
        let measured = self.timer.start();
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let [r, g, b] = sky.fog.to_array().map(f64::from);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.timer.mark(measured, false),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bindings, &[]);
            if !through_pack {
                self.painter.draw(&mut pass, scene::SKY);
                self.painter.draw(&mut pass, scene::GLOW);
                for (which, pipeline) in self.pipelines.iter().enumerate() {
                    if which == 2 {
                        self.painter.draw(&mut pass, scene::SOLID);
                        self.painter.draw(&mut pass, scene::CRACKS);
                        self.painter.draw(&mut pass, scene::MASK);
                    }
                    pass.set_pipeline(pipeline);
                    self.terrain.draw(&mut pass, which);
                }
                self.painter.draw(&mut pass, scene::THROUGH);
                self.painter.draw(&mut pass, scene::TRANSLUCENT);
            }
        }
        {
            // What the player holds and the interface are in front of the whole world.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.timer.mark(measured, true),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bindings, &[]);
            if let Some((_, picture)) = self.shaded.as_ref().filter(|_| through_pack) {
                picture.draw(&mut pass);
                pass.set_bind_group(0, &self.bindings, &[]);
            } else {
                self.painter.draw(&mut pass, scene::HAND);
            }
            self.painter.draw(&mut pass, scene::INVERTED);
            self.painter.draw(&mut pass, scene::HUD);
            for overlay in self.overlays.iter().filter(|o| !o.in_front) {
                overlay.draw(&mut pass);
            }
            pass.set_bind_group(0, &self.bindings, &[]);
            self.painter.draw(&mut pass, scene::INTERFACE);
            for overlay in self.overlays.iter().filter(|o| o.in_front) {
                overlay.draw(&mut pass);
            }
        }
        if measured {
            self.timer.finish(&mut encoder);
        }
        let done = encoder.finish();
        // Frames that pile up come out unevenly: several at once and then a long one. So only one waits for the graphics card.
        if let Some(last) = self.last.take() {
            let _ = self
                .device
                .poll(wgpu::PollType::Wait { submission_index: Some(last), timeout: Some(Duration::from_millis(100)) });
        }
        self.last = self.queue.submit([done]);
        if measured {
            self.timer.ask();
        }
        if std::mem::take(&mut self.shoot) {
            self.shot = self.read(output.as_ref().map_or_else(|t| t, |o| &o.texture));
        }
        if let Ok(output) = output {
            self.queue.present(output);
        }
    }

    /// What was drawn last, without a window.
    pub fn picture(&self) -> Option<Image> {
        let Target::Texture(texture) = &self.target else {
            return None;
        };
        self.read(texture)
    }

    fn read(&self, texture: &wgpu::Texture) -> Option<Image> {
        if !texture.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            return None;
        }
        let [width, height] = [texture.width(), texture.height()];
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = buffer.slice(..).get_mapped_range().ok()?;
        let rows = data.chunks_exact(row as usize);
        let rgba = rows.flat_map(|r| r[..width as usize * 4].as_chunks::<4>().0).map(|&[b, g, r, _]| [r, g, b, 255]).collect();
        Some(Image { width: width as usize, height: height as usize, rgba })
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // The driver must be done before the window goes.
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let _ = &self.instance;
    }
}

fn extent([width, height]: [u32; 2]) -> wgpu::Extent3d {
    wgpu::Extent3d { width, height, depth_or_array_layers: 1 }
}

fn depth_buffer(device: &wgpu::Device, [width, height]: [u32; 2]) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth"),
        size: extent([width.max(1), height.max(1)]),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}

fn write_sprite(queue: &wgpu::Queue, texture: &wgpu::Texture, layer: u32, mips: &[Image]) {
    for (level, mip) in mips.iter().enumerate() {
        let size = mip.width as u32;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&mip.rgba),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 4), rows_per_image: None },
            extent([size, size]),
        );
    }
}
