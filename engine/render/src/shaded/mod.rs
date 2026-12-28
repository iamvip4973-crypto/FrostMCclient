//! Draws the world through a shader pack, with OpenGL and into a picture that nobody sees. The rest of Frost then lays the
//! picture behind its interface. Only while the player has a pack on: without one, none of this exists.

mod context;
mod corner;
mod formats;
mod moment;
mod program;

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use frost_assets::{Image, Pass};
use frost_shaders::{Directives, Macros, Properties, ShaderPack, numbered};
use glam::{DVec3, IVec3, Mat4, Vec3};
use glow::{HasContext, PixelPackData, PixelUnpackData};

pub use corner::{Corner, Shading, Sheet};
pub use moment::Moment;

use crate::gpu::{Sky, View};
use crate::overlay::Overlay;
use crate::scene::{self, BRIGHT, Point, Scene};
use crate::terrain::News;
use context::{Context, Old};
use moment::{Eyes, Values};
use program::{Builder, Groups, Program, Uniform, Wish};

/// Names of the steps of the world, for `renderStage`.
const STAGES: [&str; 25] = [
    "NONE",
    "SKY",
    "SUNSET",
    "CUSTOM_SKY",
    "SUN",
    "MOON",
    "STARS",
    "VOID",
    "TERRAIN_SOLID",
    "TERRAIN_CUTOUT_MIPPED",
    "TERRAIN_CUTOUT",
    "ENTITIES",
    "BLOCK_ENTITIES",
    "DESTROY",
    "OUTLINE",
    "DEBUG",
    "HAND_SOLID",
    "TERRAIN_TRANSLUCENT",
    "TRIPWIRE",
    "PARTICLES",
    "CLOUDS",
    "RAIN_SNOW",
    "WORLD_BORDER",
    "HAND_TRANSLUCENT",
    "LAST",
];

/// Steps of the world that a pack may have a program for. Others stand in for those that are missing.
const WORLD: [&str; 13] = [
    "shadow",
    "gbuffers_basic",
    "gbuffers_textured",
    "gbuffers_textured_lit",
    "gbuffers_skybasic",
    "gbuffers_skytextured",
    "gbuffers_clouds",
    "gbuffers_terrain",
    "gbuffers_damagedblock",
    "gbuffers_water",
    "gbuffers_entities",
    "gbuffers_weather",
    "gbuffers_hand",
];

/// For what the pack has no program for: as plain as can be.
const PLAIN: [&str; 2] = [
    "#version 120\nvarying vec2 uv; varying vec2 light; varying vec4 color;\nvoid main() { gl_Position = ftransform(); \
     uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy; light = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy; color = gl_Color; }",
    "#version 120\nuniform sampler2D gtexture; uniform sampler2D lightmap; varying vec2 uv; varying vec2 light; varying vec4 color;\n\
     void main() { gl_FragData[0] = texture2D(gtexture, uv) * color * vec4(texture2D(lightmap, light).rgb, 1.0); }",
];

/// The game's names for what is there, so that packs can tell which game they are in.
pub fn macros(version: u32) -> Macros {
    let mut macros: Macros = [
        ("MC_VERSION", version.to_string()),
        ("MC_GL_VERSION", "460".into()),
        ("MC_GLSL_VERSION", "460".into()),
        ("MC_OS_WINDOWS", String::new()),
        ("MC_RENDER_QUALITY", "1.0".into()),
        ("MC_SHADOW_QUALITY", "1.0".into()),
        ("MC_HAND_DEPTH", "0.125".into()),
        ("IS_FROST", String::new()),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into();
    macros.extend(STAGES.iter().enumerate().map(|(i, name)| (format!("MC_RENDER_STAGE_{name}"), i.to_string())));
    macros
}

#[derive(Clone, Copy, Debug)]
struct Picture {
    id: glow::Texture,
    target: u32,
    look: Look,
}

/// How a program reads a picture.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Look {
    Hard,
    Soft,
    /// Soft, and smaller from afar.
    Far,
    /// Pixels up close, smaller from afar.
    Blocks,
    /// The same in all directions without an end.
    Repeated,
    /// Compares with the depth that the program gives.
    Compared,
}

/// A buffer that the steps hand on. While one side is read, the other is written.
struct Buffer {
    sides: [glow::Texture; 2],
    front: usize,
    size: [i32; 2],
    format: [u32; 3],
    /// `None` keeps what was in it.
    clear: Option<Clear>,
}

#[derive(Clone, Copy)]
enum Clear {
    Fog,
    Color([f32; 4]),
}

struct Section {
    position: [i32; 3],
    array: glow::VertexArray,
    corners: glow::Buffer,
    /// Quads that are solid, cut out and see-through.
    counts: [u32; 3],
    /// The see-through ones, if their order matters.
    sorted: Option<(Vec<[Corner; 4]>, Vec<Vec3>, Vec3)>,
}

/// Part of what the scene brings that is drawn in one go.
struct Run {
    program: &'static str,
    stage: &'static str,
    /// Takes its pictures from the blocks' sheet and not from the other one.
    blocks: bool,
    hurt: u8,
    first: u32,
    count: u32,
}

/// What all steps of one kind may use.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Shadow,
    World,
    Screen,
}

struct Steps {
    world: HashMap<&'static str, Program>,
    /// Name, those that compute before it, and itself.
    prepare: Vec<(Vec<Program>, Option<Program>)>,
    deferred: Vec<(Vec<Program>, Option<Program>)>,
    composite: Vec<(Vec<Program>, Option<Program>)>,
    shadowcomp: Vec<Program>,
    last: Option<Program>,
}

impl Steps {
    fn all(&self) -> impl Iterator<Item = &Program> {
        let screen = [&self.prepare, &self.deferred, &self.composite].into_iter().flatten();
        let screen = screen.flat_map(|(computing, own)| computing.iter().chain(own));
        self.world.values().chain(screen).chain(&self.shadowcomp).chain(&self.last)
    }
}

pub struct Shaded {
    gl: glow::Context,
    old: Old,
    pack: ShaderPack,
    folder: String,
    dimension: String,
    /// How the shadows of the last frame were seen and from where, if this frame may use them.
    shadows_from: Option<(Mat4, DVec3)>,
    properties: Properties,
    constants: Directives,
    items: HashMap<String, i32>,
    steps: Steps,
    values: Values,
    /// What did not compile, for the player to read.
    pub problems: Vec<String>,
    /// The graphics driver has given everything of this pack up. It has to be made anew.
    pub lost: bool,
    size: [u32; 2],
    buffers: HashMap<usize, Buffer>,
    /// Everything, without what is see-through, and without the hand too.
    depths: [glow::Texture; 3],
    /// The same two for the light, its two colours, and the edge of all of them.
    shadow_depths: [glow::Texture; 2],
    shadow_colors: [glow::Texture; 2],
    shadow_size: i32,
    sheet: Sheet,
    sheet_picture: glow::Texture,
    atlas: glow::Texture,
    atlas_size: usize,
    /// By the number of the block and sky light.
    lightmap: glow::Texture,
    /// For normals, for shine, and white.
    plain: [glow::Texture; 3],
    /// Pictures that the pack brings, by the kind of step and name.
    own_pictures: HashMap<(String, String), Picture>,
    looks: HashMap<Look, glow::Sampler>,
    targets: HashMap<Vec<glow::Texture>, glow::Framebuffer>,
    sections: HashMap<u32, Section>,
    quads: glow::Buffer,
    quads_len: u32,
    /// What the scene brings, and the square in front of the eyes at its start.
    scene: (glow::VertexArray, glow::Buffer),
    runs: Vec<Vec<Run>>,
    corners: Vec<Corner>,
    /// The finished picture, and the same upside down.
    done: [glow::Texture; 2],
    /// Pictures on their way back, and whether there is one.
    returns: [(glow::Buffer, bool); 2],
    middle_depth: f32,
    last: Instant,
    turn: usize,
    /// Nothing was drawn yet with these programs.
    fresh: bool,
    /// Goes last, because everything else is in it.
    _context: Context,
}

fn texture(gl: &glow::Context) -> Result<glow::Texture, String> {
    // SAFETY: the context is current.
    unsafe { gl.create_texture() }
}

/// Gives a picture a new size, without anything in it.
fn resize(gl: &glow::Context, id: glow::Texture, [internal, format, kind]: [u32; 3], [width, height]: [i32; 2]) {
    // SAFETY: the context is current and no pixels are read.
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(id));
        let none = PixelUnpackData::Slice(None);
        gl.tex_image_2d(glow::TEXTURE_2D, 0, internal as i32, width.max(1), height.max(1), 0, format, kind, none);
        // Without this it lacks its smaller pictures for the driver, which then refuses to copy it.
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
    }
}

fn fill(gl: &glow::Context, id: glow::Texture, level: i32, [width, height]: [usize; 2], rgba: Option<&[[u8; 4]]>) {
    if rgba.is_some_and(|r| r.len() != width * height) {
        return;
    }
    // SAFETY: the context is current, and the pixels are as many as the size needs.
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(id));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            level,
            glow::RGBA8 as i32,
            width as i32,
            height as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            PixelUnpackData::Slice(rgba.map(bytemuck::cast_slice)),
        );
    }
}

fn fill_part(gl: &glow::Context, id: glow::Texture, level: i32, [x, y]: [usize; 2], image: &Image) {
    if image.rgba.len() != image.width * image.height {
        return;
    }
    // SAFETY: the context is current, and the pixels are as many as the size needs.
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(id));
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            level,
            x as i32,
            y as i32,
            image.width as i32,
            image.height as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            PixelUnpackData::Slice(Some(bytemuck::cast_slice(&image.rgba))),
        );
    }
}

/// Levels of smaller pictures of blocks. Further down, neighbours on the sheet run into each other.
fn levels(size: usize) -> i32 {
    size.ilog2().min(4) as i32
}

fn samplers(gl: &glow::Context) -> Result<HashMap<Look, glow::Sampler>, String> {
    let (hard, soft) = (glow::NEAREST, glow::LINEAR);
    let kinds = [
        (Look::Hard, hard, hard, glow::CLAMP_TO_EDGE),
        (Look::Soft, soft, soft, glow::CLAMP_TO_EDGE),
        (Look::Far, glow::LINEAR_MIPMAP_LINEAR, soft, glow::CLAMP_TO_EDGE),
        (Look::Blocks, glow::NEAREST_MIPMAP_LINEAR, hard, glow::CLAMP_TO_EDGE),
        (Look::Repeated, soft, soft, glow::REPEAT),
        (Look::Compared, soft, soft, glow::CLAMP_TO_EDGE),
    ];
    let mut out = HashMap::new();
    for (look, small, large, edge) in kinds {
        // SAFETY: the context is current and the sampler was just made.
        unsafe {
            let sampler = gl.create_sampler()?;
            gl.sampler_parameter_i32(sampler, glow::TEXTURE_MIN_FILTER, small as i32);
            gl.sampler_parameter_i32(sampler, glow::TEXTURE_MAG_FILTER, large as i32);
            for side in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T, glow::TEXTURE_WRAP_R] {
                gl.sampler_parameter_i32(sampler, side, edge as i32);
            }
            if look == Look::Compared {
                gl.sampler_parameter_i32(sampler, glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE as i32);
                gl.sampler_parameter_i32(sampler, glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL as i32);
            }
            out.insert(look, sampler);
        }
    }
    Ok(out)
}

/// Tells the driver how a [`Corner`] lies in the buffer that is bound, for the vertex array that is.
fn describe_corners(gl: &glow::Context, old: &Old) {
    let stride = size_of::<Corner>() as i32;
    let at = |offset: usize| offset as *const std::ffi::c_void;
    // SAFETY: a buffer is bound, so the pointers are offsets into it. They are those of the fields of `Corner`.
    unsafe {
        (old.vertex_pointer)(3, glow::FLOAT, stride, at(std::mem::offset_of!(Corner, position)));
        (old.color_pointer)(4, glow::UNSIGNED_BYTE, stride, at(std::mem::offset_of!(Corner, color)));
        (old.normal_pointer)(glow::BYTE, stride, at(std::mem::offset_of!(Corner, normal)));
        (old.client_active_texture)(glow::TEXTURE0);
        (old.tex_coord_pointer)(2, glow::FLOAT, stride, at(std::mem::offset_of!(Corner, uv)));
        (old.enable_client_state)(context::TEXTURE_COORD_ARRAY);
        // Packs of all ages find the light in one of these two.
        for unit in [glow::TEXTURE1, glow::TEXTURE2] {
            (old.client_active_texture)(unit);
            (old.tex_coord_pointer)(2, glow::SHORT, stride, at(std::mem::offset_of!(Corner, light)));
            (old.enable_client_state)(context::TEXTURE_COORD_ARRAY);
        }
        (old.client_active_texture)(glow::TEXTURE0);
        for array in [context::VERTEX_ARRAY, context::COLOR_ARRAY, context::NORMAL_ARRAY] {
            (old.enable_client_state)(array);
        }
        for (place, count, kind, normal, offset) in [
            (program::ENTITY, 2, glow::SHORT, false, std::mem::offset_of!(Corner, block)),
            (program::MIDDLE, 2, glow::FLOAT, false, std::mem::offset_of!(Corner, middle)),
            (program::TANGENT, 4, glow::BYTE, true, std::mem::offset_of!(Corner, tangent)),
            (program::TO_MIDDLE, 4, glow::BYTE, false, std::mem::offset_of!(Corner, to_middle)),
        ] {
            gl.enable_vertex_attrib_array(place);
            gl.vertex_attrib_pointer_f32(place, count, kind, normal, stride, offset as i32);
        }
    }
}

impl Shaded {
    /// `dimension` is where the player is. `sprites` are the pictures of the blocks with their smaller ones.
    pub fn new(
        mut pack: ShaderPack,
        dimension: &str,
        size: [u32; 2],
        sheet: Sheet,
        sprites: &[(Image, Pass)],
        atlas_size: usize,
    ) -> Result<Self, String> {
        let context = Context::new()?;
        // SAFETY: the context is current on this thread, and `find` gives its functions.
        let gl = unsafe { glow::Context::from_loader_function(|name| context.find(name)) };
        let old = Old::load(&context)?;
        // SAFETY: the context is current.
        let [vendor, card, version] =
            [glow::VENDOR, glow::RENDERER, glow::VERSION].map(|n| unsafe { gl.get_parameter_string(n).to_uppercase() });
        let largest = unsafe_max_texture(&gl);
        if gl.version().major < 4 {
            return Err(format!("shader packs need OpenGL 4, and this graphics driver has {version}"));
        }
        if sheet.pixels().iter().any(|s| *s > largest) {
            return Err("the resource packs have too fine pictures of blocks for shader packs on this graphics card".into());
        }
        let maker = ["AMD", "ATI", "INTEL", "MESA", "NVIDIA"].into_iter().find(|v| vendor.contains(v)).unwrap_or("OTHER");
        let kind = ["RADEON", "GEFORCE", "QUADRO", "INTEL"].into_iter().find(|v| card.contains(v)).unwrap_or("OTHER");
        pack.macros.insert(format!("MC_GL_VENDOR_{maker}"), String::new());
        pack.macros.insert(format!("MC_GL_RENDERER_{kind}"), String::new());

        let new = || texture(&gl);
        // SAFETY: the context is current.
        let (quads, scene, done) = unsafe {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            (gl.create_buffer()?, (gl.create_vertex_array()?, gl.create_buffer()?), [new()?, new()?])
        };
        // SAFETY: as above.
        let returns = unsafe { [(gl.create_buffer()?, false), (gl.create_buffer()?, false)] };
        let mut made = Self {
            looks: samplers(&gl)?,
            depths: [new()?, new()?, new()?],
            shadow_depths: [new()?, new()?],
            shadow_colors: [new()?, new()?],
            sheet_picture: new()?,
            atlas: new()?,
            lightmap: new()?,
            plain: [new()?, new()?, new()?],
            gl,
            old,
            pack,
            folder: String::new(),
            dimension: String::new(),
            shadows_from: None,
            properties: Properties::default(),
            constants: Directives::default(),
            items: HashMap::new(),
            steps: Steps {
                world: HashMap::new(),
                prepare: Vec::new(),
                deferred: Vec::new(),
                composite: Vec::new(),
                shadowcomp: Vec::new(),
                last: None,
            },
            values: Values::default(),
            problems: Vec::new(),
            lost: false,
            size,
            buffers: HashMap::new(),
            shadow_size: 0,
            sheet,
            atlas_size,
            own_pictures: HashMap::new(),
            targets: HashMap::new(),
            sections: HashMap::new(),
            quads,
            quads_len: 0,
            scene,
            runs: Vec::new(),
            corners: Vec::new(),
            done,
            returns,
            middle_depth: 1.0,
            last: Instant::now(),
            turn: 0,
            fresh: true,
            _context: context,
        };
        made.load_pictures(sprites);
        // SAFETY: the array and the buffer were just made.
        unsafe {
            made.gl.bind_vertex_array(Some(made.scene.0));
            made.gl.bind_buffer(glow::ARRAY_BUFFER, Some(made.scene.1));
            describe_corners(&made.gl, &made.old);
        }
        made.enter(dimension)?;
        Ok(made)
    }

    fn load_pictures(&mut self, sprites: &[(Image, Pass)]) {
        let gl = &self.gl;
        let [width, height] = self.sheet.pixels();
        let most = levels(self.sheet.size);
        for level in 0..=most {
            fill(gl, self.sheet_picture, level, [width >> level, height >> level], None);
        }
        // SAFETY: the sheet is bound by `fill`.
        unsafe { gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, most) };
        for (layer, (image, pass)) in sprites.iter().enumerate() {
            self.sprite(layer, &image.clone().mips(*pass));
        }
        fill(&self.gl, self.atlas, 0, [self.atlas_size; 2], None);
        for (plain, color) in self.plain.into_iter().zip([[128, 128, 255, 255], [0, 0, 0, 0], [255; 4]]) {
            fill(&self.gl, plain, 0, [1, 1], Some(&[color]));
        }
    }

    /// Replaces the picture of a block.
    pub fn sprite(&self, layer: usize, mips: &[Image]) {
        let [x, y] = self.sheet.corner(layer);
        for (level, mip) in mips.iter().enumerate().take(levels(self.sheet.size) as usize + 1) {
            fill_part(&self.gl, self.sheet_picture, level as i32, [x >> level, y >> level], mip);
        }
    }

    /// Puts a picture into the one that has everything but the blocks.
    pub fn picture(&self, at: [u32; 2], image: &Image) {
        fill_part(&self.gl, self.atlas, 0, at.map(|v| v as usize), image);
    }

    /// Reads the programs again, after another dimension or other settings.
    fn enter(&mut self, dimension: &str) -> Result<(), String> {
        dimension.clone_into(&mut self.dimension);
        self.fresh = true;
        self.folder = self.pack.folder(dimension);
        let known = self.pack.known();
        self.properties = self.pack.properties("shaders.properties");
        self.items =
            numbered(&self.pack.properties("item.properties"), "item.").into_iter().map(|(n, item)| (item.name, n)).collect();
        for program in self.steps.all() {
            // SAFETY: nothing uses the old programs any more.
            unsafe { self.gl.delete_program(program.id) };
        }
        let mut builder = Builder {
            gl: &self.gl,
            pack: &self.pack,
            properties: &self.properties,
            known: &known,
            folder: &self.folder,
            problems: Vec::new(),
        };
        let mut world = HashMap::new();
        for name in WORLD {
            world.extend(builder.build(name).map(|p| (name, p)));
        }
        if !world.contains_key("gbuffers_basic") {
            let plain = program::link(&self.gl, &[(glow::VERTEX_SHADER, PLAIN[0]), (glow::FRAGMENT_SHADER, PLAIN[1])])?;
            world.insert("gbuffers_basic", builder.describe("gbuffers_basic", "", plain, Directives::read(PLAIN[1])));
        }
        let mut row = |before: &str| {
            let mut found = Vec::new();
            for i in 0..100 {
                let name = if i == 0 { before.to_owned() } else { format!("{before}{i}") };
                let step = (builder.computing(&name), builder.build(&name));
                if !step.0.is_empty() || step.1.is_some() {
                    found.push(step);
                }
            }
            found
        };
        let (prepare, deferred, composite) = (row("prepare"), row("deferred"), row("composite"));
        let shadowcomp = row("shadowcomp").into_iter().flat_map(|s| s.0).collect();
        let last = builder.build("final");
        self.problems = builder.problems;
        self.steps = Steps { world, prepare, deferred, composite, shadowcomp, last };
        // Settings may stand in any program. The first that has one counts.
        let mut constants = Directives::default();
        for program in self.steps.all() {
            for (name, value) in &program.constants.constants {
                let number = program.constants.number(name).map(|v| v.to_string());
                constants.constants.entry(name.clone()).or_insert_with(|| match number {
                    Some(number) => number,
                    None => value.clone(),
                });
            }
        }
        self.constants = constants;
        let numbers = known.iter().filter_map(|(name, v)| Some((name.clone(), frost_shaders::evaluate(v, &known)?)));
        self.values = Values::new(&self.properties, numbers.collect());
        self.load_own_pictures();
        self.make_buffers()
    }

    fn make_buffers(&mut self) -> Result<(), String> {
        let mut used: BTreeSet<usize> = [0].into();
        for program in self.steps.all() {
            used.extend(&program.targets);
            used.extend(program.samplers.iter().chain(&program.images).filter_map(|w| formats::buffer_number(&w.name)));
        }
        let gl = &self.gl;
        self.targets.clear();
        for buffer in std::mem::take(&mut self.buffers).into_values() {
            // SAFETY: nothing refers to the old buffers any more.
            buffer.sides.into_iter().for_each(|t| unsafe { gl.delete_texture(t) });
        }
        let old = ["gcolor", "gdepth", "gnormal", "composite", "gaux1", "gaux2", "gaux3", "gaux4"];
        for number in used {
            let names = [Some(format!("colortex{number}")), old.get(number).map(|n| (*n).to_owned())];
            let constant = |end: &str| {
                names.iter().flatten().find_map(|n| self.constants.constants.get(&format!("{n}{end}")).map(String::as_str))
            };
            let usual = if number == 1 { "RGBA32F" } else { "RGBA8" };
            let format = constant("Format").and_then(formats::buffer).or_else(|| formats::buffer(usual));
            let Some(format) = format else { continue };
            let color = constant("ClearColor").and_then(|v| frost_shaders::evaluate(v, &Macros::new())).map(|v| v.parts);
            let clear = match (color, number) {
                (Some(color), _) => Clear::Color(color),
                (None, 0) => Clear::Fog,
                (None, 1) => Clear::Color([1.0; 4]),
                _ => Clear::Color([0.0; 4]),
            };
            let kept = matches!(constant("Clear"), Some("false" | "0"));
            let size = names.iter().flatten().find_map(|n| self.properties.get(&format!("size.buffer.{n}")));
            let size = size.map(|s| {
                let mut numbers = s.split_whitespace().zip(self.size).map(|(n, whole)| {
                    let part: f32 = n.parse().unwrap_or(1.0);
                    if n.contains('.') { (part * whole as f32) as i32 } else { part as i32 }.clamp(1, 8192)
                });
                [numbers.next().unwrap_or(1), numbers.next().unwrap_or(1)]
            });
            let size = size.unwrap_or(self.size.map(|s| s as i32));
            let sides = [texture(gl)?, texture(gl)?];
            sides.into_iter().for_each(|t| resize(gl, t, format, size));
            self.buffers.insert(number, Buffer { sides, front: 0, size, format, clear: (!kept).then_some(clear) });
        }
        let screen = self.size.map(|s| s as i32);
        let depth = [glow::DEPTH_COMPONENT32F, glow::DEPTH_COMPONENT, glow::FLOAT];
        self.depths.into_iter().for_each(|t| resize(gl, t, depth, screen));
        // SAFETY: the context is current, and the buffers get room without content.
        unsafe {
            for (i, format) in [glow::RGB8, glow::RGBA8].into_iter().enumerate() {
                resize(gl, self.done[i], [format, glow::RGBA, glow::UNSIGNED_BYTE], screen);
            }
            for (buffer, waiting) in &mut self.returns {
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(*buffer));
                // The picture and the depth of its middle.
                gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, screen[0] * screen[1] * 4 + 4, glow::STREAM_READ);
                *waiting = false;
            }
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        }
        self.shadow_size = match self.steps.world.contains_key("shadow") {
            true => self.constants.number("shadowMapResolution").unwrap_or(1024.0).clamp(1.0, 16384.0) as i32,
            false => 1,
        };
        let edge = [self.shadow_size; 2];
        self.shadow_depths.into_iter().for_each(|t| resize(gl, t, depth, edge));
        for (i, id) in self.shadow_colors.into_iter().enumerate() {
            let format = self.constants.constants.get(&format!("shadowcolor{i}Format")).and_then(|f| formats::buffer(f));
            resize(gl, id, format.unwrap_or([glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE]), edge);
        }
        Ok(())
    }

    /// Pictures that come with the pack: `texture.composite.colortex5 = textures/clouds.png`.
    fn load_own_pictures(&mut self) {
        let gl = &self.gl;
        for (_, old) in self.own_pictures.drain() {
            // SAFETY: only the old programs used it.
            unsafe { gl.delete_texture(old.id) };
        }
        let of_steps = self.properties.below("texture.").map(|(key, v)| {
            let (step, name) = key.split_once('.').unwrap_or(("", key));
            let name = if step.is_empty() && name == "noise" { "noisetex" } else { name };
            ((step.to_owned(), name.to_owned()), v)
        });
        let of_all = self.properties.below("customTexture.").map(|(name, v)| ((String::new(), name.to_owned()), v));
        let wanted: Vec<_> = of_steps.chain(of_all).collect();
        for (place, value) in wanted {
            match own_picture(gl, &self.pack, value) {
                Some(picture) => {
                    self.own_pictures.insert(place, picture);
                }
                None => self.problems.push(format!("shaders.properties: there is no picture \"{value}\"")),
            }
        }
        let noise = (String::new(), "noisetex".to_owned());
        if !self.own_pictures.contains_key(&noise) {
            let edge = self.constants.number("noiseTextureResolution").unwrap_or(256.0).clamp(1.0, 4096.0) as usize;
            let mut seed = 0x9E37_79B9_u32;
            let pixels: Vec<[u8; 4]> = (0..edge * edge)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    seed.to_le_bytes()
                })
                .collect();
            if let Ok(id) = texture(gl) {
                fill(gl, id, 0, [edge; 2], Some(&pixels));
                self.own_pictures.insert(noise, Picture { id, target: glow::TEXTURE_2D, look: Look::Repeated });
            }
        }
    }

    /// How far away the pack wants to see shadows, in blocks.
    pub fn shadow_distance(&self) -> f32 {
        if self.steps.world.contains_key("shadow") { self.number("shadowDistance", 160.0) } else { 0.0 }
    }

    fn number(&self, name: &str, usual: f32) -> f32 {
        self.constants.number(name).unwrap_or(usual)
    }

    /// Takes over sections that have changed.
    pub fn hear(&mut self, forget: bool, news: impl Iterator<Item = News>) {
        let gl = &self.gl;
        let drop = |s: Section| {
            // SAFETY: nobody draws the section any more.
            unsafe {
                gl.delete_vertex_array(s.array);
                gl.delete_buffer(s.corners);
            }
        };
        if forget {
            self.sections.drain().for_each(|(_, s)| drop(s));
        }
        let mut most = 0;
        for News { slot, position, mesh } in news {
            let old = self.sections.remove(&slot);
            let Some(mesh) = mesh.filter(|m| m.shaded.iter().any(|s| !s.is_empty())) else {
                old.into_iter().for_each(drop);
                continue;
            };
            let counts = [0, 1, 2].map(|i| (mesh.shaded[i].len() / 4) as u32);
            let corners: Vec<Corner> = mesh.shaded.iter().flatten().copied().collect();
            // SAFETY: the context is current, and the data lives through the call.
            let made = unsafe {
                let ids = match old {
                    Some(old) => Ok((old.array, old.corners)),
                    None => gl.create_vertex_array().and_then(|a| Ok((a, gl.create_buffer()?))),
                };
                let Ok((array, buffer)) = ids else { continue };
                gl.bind_vertex_array(Some(array));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(&corners), glow::STATIC_DRAW);
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.quads));
                describe_corners(gl, &self.old);
                (array, buffer)
            };
            let centers = mesh.translucent;
            // Quads in one plane never cover each other. That is most water.
            let flat = (0..3).any(|axis| centers.iter().all(|c| (c[axis] - centers[0][axis]).abs() < 0.01));
            let quads = mesh.shaded[2].as_chunks::<4>().0;
            let sorted = (!flat && quads.len() == centers.len()).then(|| (quads.to_vec(), centers, Vec3::splat(f32::MAX)));
            self.sections.insert(slot, Section { position, array: made.0, corners: made.1, counts, sorted });
            most = most.max(counts.iter().sum());
        }
        self.need_quads(most);
    }

    /// Makes sure that there are triangles for this many quads.
    fn need_quads(&mut self, count: u32) {
        if count <= self.quads_len {
            return;
        }
        self.quads_len = count.next_power_of_two().max(1 << 14);
        let order: Vec<u32> = (0..self.quads_len).flat_map(|q| [0, 1, 2, 2, 3, 0].map(|i| q * 4 + i)).collect();
        // SAFETY: the context is current. Without an array, the binding changes none of them.
        unsafe {
            self.gl.bind_vertex_array(None);
            self.gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.quads));
            self.gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytemuck::cast_slice(&order), glow::STATIC_DRAW);
        }
    }

    /// Draws the world into a picture and hands over the last one that is ready.
    pub fn draw(&mut self, size: [u32; 2], view: &View, sky: &Sky, scene: &Scene, in_view: &[u32], out: &mut Overlay) {
        if size.contains(&0) {
            return;
        }
        let moved = scene.moment.dimension != self.dimension;
        if moved || size != self.size {
            self.size = size;
            let dimension = scene.moment.dimension.clone();
            let folder = self.pack.folder(&dimension);
            let done = if folder == self.folder { self.make_buffers() } else { self.enter(&dimension) };
            self.dimension = dimension;
            if let Err(problem) = done {
                self.problems.push(problem);
                return;
            }
        }
        let now = Instant::now();
        let passed = (now - self.last).as_secs_f32().clamp(0.0001, 1.0);
        self.last = now;
        self.gather(scene);
        self.fill_lightmap(sky);

        let aspect = size[0] as f32 / size[1] as f32;
        let turn = Mat4::from_rotation_x(view.pitch.to_radians()) * Mat4::from_rotation_y((view.yaw + 180.0).to_radians());
        let far = (scene.moment.distance * 4.0).max(512.0);
        let tilt = self.number("sunPathRotation", 0.0);
        let half = self.shadow_distance().max(1.0);
        let step = self.number("shadowIntervalSize", 2.0);
        let mut eyes = Eyes {
            view: view.tilt * turn,
            projection: moment::perspective(view.fov.to_radians(), aspect, 0.05, far),
            shadow_view: moment::shadow_view(scene.moment.sun, tilt, view.position, step),
            shadow_projection: match self.constants.number("shadowMapFov") {
                Some(fov) => moment::perspective(fov.to_radians(), 1.0, 0.05, 256.0),
                None => moment::shadow(half, self.number("shadowNearPlane", 0.05), self.number("shadowFarPlane", 256.0).max(1.0)),
            },
            // A float has too few places for the far corners of a world, so it begins anew after so many blocks.
            position: view.position.with_x(view.position.x % 30000.0).with_z(view.position.z % 30000.0).as_vec3(),
        };
        let again = self.keep_shadows(&mut eyes, view.position, moved);
        self.values.update(&moment::Frame {
            moment: &scene.moment,
            sky,
            eyes,
            size,
            passed,
            sheet: self.sheet.pixels(),
            tilt,
            constant: &|name| self.constants.number(name),
            middle_depth: self.middle_depth,
            item: &|name| {
                let full = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
                self.items.get(&full).copied().unwrap_or(if self.items.is_empty() { 0 } else { -1 })
            },
        });
        // SAFETY: the context is current.
        unsafe {
            let gl = &self.gl;
            for (name, value) in [
                (context::FOG_COLOR, [sky.fog.x, sky.fog.y, sky.fog.z, 1.0]),
                (context::FOG_START, [sky.fog_start; 4]),
                (context::FOG_END, [sky.fog_end; 4]),
                (context::FOG_DENSITY, [0.0; 4]),
            ] {
                (self.old.fog)(name, value.as_ptr());
            }
            gl.front_face(glow::CCW);
            gl.cull_face(glow::BACK);
        }
        if self.steps.world.contains_key("shadow") && !again {
            self.draw_shadows(&eyes, view.position);
            // Intel's driver for the HD 630 sometimes hangs for 20 seconds and gives up when the shadows of the land and
            // the picture reach the graphics card in one go.
            // SAFETY: the context is current.
            unsafe { self.gl.flush() };
        }
        self.clear(sky);
        for i in 0..self.steps.prepare.len() {
            self.screen_step("prepare", i);
        }
        self.sort(in_view, view.position);
        self.draw_world(&eyes, view.position, in_view);
        for i in 0..self.steps.composite.len() {
            self.screen_step("composite", i);
        }
        self.finish();
        self.hand_over(out);
        // SAFETY: the context is current.
        self.lost |= self.old.reset_status.is_some_and(|status| unsafe { status() } != glow::NO_ERROR);
        if std::mem::take(&mut self.fresh) {
            // SAFETY: the context is current.
            let error = unsafe { self.gl.get_error() };
            if error != glow::NO_ERROR {
                self.problems.push(format!("the graphics driver refuses a step (0x{error:X})"));
            }
        }
    }

    /// Turns what the scene brings into corners, and finds out which program draws what.
    fn gather(&mut self, scene: &Scene) {
        self.corners.clear();
        // The square in front of the eyes, for all steps that draw to the whole screen.
        let places = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        self.corners.extend(places.map(|[x, y]| Corner {
            position: [x, y, 0.0],
            color: [255; 4],
            normal: [0, 0, 127, 0],
            uv: [x, y],
            ..Corner::default()
        }));
        self.runs.clear();
        let edge = self.atlas_size as f32;
        for (which, batch) in [
            (scene::SKY, &scene.sky),
            (scene::GLOW, &scene.glow),
            (scene::SOLID, &scene.solid),
            (scene::CRACKS, &scene.cracks),
            (scene::THROUGH, &scene.through),
            (scene::TRANSLUCENT, &scene.translucent),
            (scene::HAND, &scene.hand),
        ] {
            let mut runs: Vec<Run> = Vec::new();
            for quad in batch.0.as_chunks::<4>().0 {
                let first = self.corners.len() as u32 / 4;
                let (program, stage) = program_for(which, &quad[0]);
                let (blocks, hurt) = (quad[0].layer > 0, quad[0].hurt);
                let mut corners = quad.map(|p| Corner {
                    position: p.position.to_array(),
                    color: p.color,
                    uv: if blocks { self.sheet.place(p.layer as u16 - 1, p.uv) } else { p.uv.map(|v| v / edge) },
                    light: if p.flags & BRIGHT != 0 { [240; 2] } else { Corner::light(p.light) },
                    block: [-1; 2],
                    ..Corner::default()
                });
                corner::finish(&mut corners);
                self.corners.extend(corners);
                match runs.last_mut() {
                    Some(r) if (r.program, r.stage, r.blocks, r.hurt) == (program, stage, blocks, hurt) => r.count += 1,
                    _ => runs.push(Run { program, stage, blocks, hurt, first, count: 1 }),
                }
            }
            self.runs.push(runs);
        }
        self.need_quads(self.corners.len() as u32 / 4);
        // SAFETY: the context is current, and the data lives through the call.
        unsafe {
            self.gl.bind_vertex_array(Some(self.scene.0));
            self.gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.quads));
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.scene.1));
            self.gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(&self.corners), glow::STREAM_DRAW);
        }
    }

    /// Minecraft's picture of all pairs of light, which some packs use.
    fn fill_lightmap(&self, sky: &Sky) {
        let curve = |level: f32| level / (4.0 - 3.0 * level);
        let pixel = |i: usize| {
            let b = curve((i % 16) as f32 / 15.0) * 1.4;
            let torch = Vec3::new(b, b * ((b * 0.6 + 0.4) * 0.6 + 0.4), b * (b * b * 0.6 + 0.4));
            let light = sky.ambient + curve((i / 16) as f32 / 15.0) * sky.daylight * sky.tint + torch;
            let [r, g, b] = light.lerp(Vec3::splat(0.75), 0.04).to_array().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
            [r, g, b, 255]
        };
        fill(&self.gl, self.lightmap, 0, [16; 2], Some(&std::array::from_fn::<_, 256, _>(pixel)));
    }

    /// Puts see-through quads into their order again, for a few sections near the player in each frame.
    fn sort(&mut self, in_view: &[u32], camera: DVec3) {
        let mut left = 8;
        for slot in in_view {
            let Some(section) = self.sections.get_mut(slot) else { continue };
            let from = (camera - IVec3::from_array(section.position).as_dvec3() * 16.0).as_vec3();
            let Some((quads, centers, last)) = &mut section.sorted else { continue };
            let moved = last.distance(from);
            if left == 0 || moved <= 0.5 || moved <= from.distance(Vec3::splat(8.0)) / 16.0 {
                continue;
            }
            left -= 1;
            *last = from;
            let mut order: Vec<usize> = (0..quads.len()).collect();
            order.sort_by(|a, b| centers[*b].distance_squared(from).total_cmp(&centers[*a].distance_squared(from)));
            let corners: Vec<Corner> = order.iter().flat_map(|i| quads[*i]).collect();
            let start = (section.counts[0] + section.counts[1]) as usize * 4 * size_of::<Corner>();
            // SAFETY: the buffer has room for exactly these at its end.
            unsafe {
                self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(section.corners));
                self.gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, start as i32, bytemuck::cast_slice(&corners));
            }
        }
    }

    /// Everything that is drawn goes to these pictures from here on.
    fn draw_to(&mut self, colors: &[glow::Texture], depth: Option<glow::Texture>) {
        let gl = &self.gl;
        let key: Vec<glow::Texture> = colors.iter().copied().chain(depth).collect();
        // SAFETY: the context is current, and all pictures are its own.
        unsafe {
            if let Some(known) = self.targets.get(&key) {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(*known));
                return;
            }
            let Ok(target) = gl.create_framebuffer() else { return };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
            let places: Vec<u32> = (0..colors.len() as u32).map(|i| glow::COLOR_ATTACHMENT0 + i).collect();
            for (place, id) in places.iter().zip(colors) {
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, *place, glow::TEXTURE_2D, Some(*id), 0);
            }
            if depth.is_some() {
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, depth, 0);
            }
            if places.is_empty() {
                gl.draw_buffer(glow::NONE);
                gl.read_buffer(glow::NONE);
            } else {
                gl.draw_buffers(&places);
            }
            let state = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            if state != glow::FRAMEBUFFER_COMPLETE {
                self.problems.push(format!("the graphics driver cannot draw into these buffers together (0x{state:X})"));
            }
            self.targets.insert(key, target);
        }
    }

    fn clear(&mut self, sky: &Sky) {
        let mut numbers: Vec<usize> = self.buffers.keys().copied().collect();
        numbers.sort_unstable();
        for number in numbers {
            let buffer = &self.buffers[&number];
            let Some(clear) = buffer.clear else { continue };
            let (id, format) = (buffer.sides[buffer.front], buffer.format);
            let color = match clear {
                Clear::Fog => sky.fog.extend(1.0).to_array(),
                Clear::Color(color) => color,
            };
            self.draw_to(&[id], None);
            // SAFETY: the target has one colour.
            unsafe {
                self.gl.color_mask(true, true, true, true);
                match format[2] {
                    glow::INT => self.gl.clear_buffer_i32_slice(glow::COLOR, 0, &color.map(|v| v as i32)),
                    glow::UNSIGNED_INT => self.gl.clear_buffer_u32_slice(glow::COLOR, 0, &color.map(|v| v as u32)),
                    _ => self.gl.clear_buffer_f32_slice(glow::COLOR, 0, &color),
                }
            }
        }
        self.draw_to(&[], Some(self.depths[0]));
        // SAFETY: the target has a depth.
        unsafe {
            self.gl.depth_mask(true);
            self.gl.clear_buffer_f32_slice(glow::DEPTH, 0, &[1.0]);
        }
    }

    /// What a program means by a name, in this step.
    fn picture_for(&self, wish: &Wish, step: Step, own: &str, blocks: bool) -> Picture {
        let plain = |id, look| Picture { id, target: glow::TEXTURE_2D, look };
        let name = wish.name.as_str();
        // `composite12` finds its pictures under `composite`.
        let kind = own.trim_end_matches(|c: char| c.is_ascii_digit());
        let kind = if step == Step::World { "gbuffers" } else { kind };
        let found = self.own_pictures.get(&(kind.to_owned(), name.to_owned()));
        if let Some(found) = found.or_else(|| self.own_pictures.get(&(String::new(), name.to_owned()))) {
            return *found;
        }
        let compares = matches!(wish.kind, glow::SAMPLER_2D_SHADOW);
        let shadow = |i: usize| {
            let is = |name: &str| self.constants.constants.get(name).is_some_and(|v| v == "true" || v == "1");
            let hard = is(&format!("shadowtex{i}Nearest")) || is(&format!("shadow{i}MinMagNearest")) || is("shadowtexNearest");
            let look = if compares {
                Look::Compared
            } else if hard {
                Look::Hard
            } else {
                Look::Soft
            };
            plain(self.shadow_depths[i], look)
        };
        match name {
            "gtexture" | "texture" | "tex" => {
                if step == Step::Screen {
                    return self.buffer_picture(0);
                }
                if blocks { plain(self.sheet_picture, Look::Blocks) } else { plain(self.atlas, Look::Hard) }
            }
            "lightmap" => plain(self.lightmap, Look::Soft),
            "normals" => plain(self.plain[0], Look::Hard),
            "specular" => plain(self.plain[1], Look::Hard),
            "shadowtex0" | "watershadow" => shadow(0),
            "shadowtex1" => shadow(1),
            "shadowtex0HW" => plain(self.shadow_depths[0], Look::Compared),
            "shadowtex1HW" => plain(self.shadow_depths[1], Look::Compared),
            // Only a pack that tells the shadow of water apart means the one without it.
            "shadow" => shadow(usize::from(self.steps.all().any(|p| p.samplers.iter().any(|s| s.name == "watershadow")))),
            "shadowcolor" | "shadowcolor0" => plain(self.shadow_colors[0], Look::Soft),
            "shadowcolor1" => plain(self.shadow_colors[1], Look::Soft),
            "depthtex0" | "gdepthtex" => plain(self.depths[0], Look::Hard),
            "depthtex1" => plain(self.depths[1], Look::Hard),
            "depthtex2" => plain(self.depths[2], Look::Hard),
            _ => match formats::buffer_number(name) {
                Some(number) => self.buffer_picture(number),
                None => plain(self.plain[2], Look::Hard),
            },
        }
    }

    fn buffer_picture(&self, number: usize) -> Picture {
        let Some(buffer) = self.buffers.get(&number) else {
            return Picture { id: self.plain[1], target: glow::TEXTURE_2D, look: Look::Hard };
        };
        let whole = matches!(buffer.format[2], glow::INT | glow::UNSIGNED_INT);
        Picture { id: buffer.sides[buffer.front], target: glow::TEXTURE_2D, look: if whole { Look::Hard } else { Look::Soft } }
    }

    /// Makes a program the one that draws, with all it asks for.
    fn begin(&self, program: &Program, step: Step, blocks: bool) {
        let gl = &self.gl;
        // SAFETY: the context is current. All places belong to this program, and all pictures to the context.
        unsafe {
            gl.use_program(Some(program.id));
            for wish in &program.values {
                if let Some(value) = self.values.all.get(&wish.name) {
                    Program::set(gl, wish, value);
                }
            }
            for (unit, wish) in program.samplers.iter().enumerate() {
                let picture = self.picture_for(wish, step, &program.name, blocks);
                let small = formats::buffer_number(&wish.name).is_some_and(|n| program.mips.contains(&n));
                let look = if small && picture.look == Look::Soft { Look::Far } else { picture.look };
                gl.active_texture(glow::TEXTURE0 + unit as u32);
                gl.bind_texture(picture.target, Some(picture.id));
                gl.bind_sampler(unit as u32, self.looks.get(&look).copied());
                gl.uniform_1_i32(Some(&wish.place), unit as i32);
            }
            gl.active_texture(glow::TEXTURE0);
            for (unit, wish) in program.images.iter().enumerate() {
                let shadow = wish.name.strip_prefix("shadowcolorimg").and_then(|n| n.parse::<usize>().ok());
                let (id, format) = match (shadow, formats::buffer_number(&wish.name).and_then(|n| self.buffers.get(&n))) {
                    (Some(i), _) if i < 2 => (self.shadow_colors[i], glow::RGBA8),
                    (_, Some(b)) => (b.sides[b.front], b.format[0]),
                    _ => continue,
                };
                gl.bind_image_texture(unit as u32, Some(id), 0, false, 0, glow::READ_WRITE, format);
                gl.uniform_1_i32(Some(&wish.place), unit as i32);
            }
        }
    }

    fn compute(&self, program: &Program, size: [i32; 2]) {
        self.begin(program, Step::Screen, false);
        let [x, y, z] = match program.groups {
            Some(Groups::Fixed(groups)) => groups,
            Some(Groups::Screen(part, local)) => {
                let along = |i: usize| ((size[i] as f32 * part[i]).ceil() as u32).div_ceil(local[i]);
                [along(0), along(1), 1]
            }
            None => return,
        };
        // SAFETY: the program computes, and is in use.
        unsafe {
            self.gl.dispatch_compute(x.min(65535), y.min(65535), z.min(65535));
            self.gl.memory_barrier(glow::ALL_BARRIER_BITS);
        }
    }

    fn load_matrix(&self, which: u32, matrix: &Mat4) {
        // SAFETY: the pointer is to 16 floats that live through the call.
        unsafe {
            (self.old.matrix_mode)(which);
            (self.old.load_matrix)(matrix.to_cols_array().as_ptr());
        }
    }

    /// The square in front of the eyes, through a program.
    fn whole_screen(&self) {
        let gl = &self.gl;
        let unit = Mat4::from_translation(Vec3::new(-1.0, -1.0, 0.0)) * Mat4::from_scale(Vec3::new(2.0, 2.0, 1.0));
        self.load_matrix(context::MODELVIEW, &Mat4::IDENTITY);
        self.load_matrix(context::PROJECTION, &unit);
        // SAFETY: the array has the square at its start.
        unsafe {
            (self.old.matrix_mode)(context::TEXTURE_MATRIX);
            (self.old.load_matrix)(Mat4::IDENTITY.to_cols_array().as_ptr());
            for state in [glow::DEPTH_TEST, glow::BLEND, glow::CULL_FACE, context::ALPHA_TEST, glow::POLYGON_OFFSET_FILL] {
                gl.disable(state);
            }
            gl.depth_mask(false);
            gl.color_mask(true, true, true, true);
            gl.bind_vertex_array(Some(self.scene.0));
            gl.draw_elements(glow::TRIANGLES, 6, glow::UNSIGNED_INT, 0);
        }
    }

    /// Smaller pictures of the buffers that the program wants to read so.
    fn make_small(&self, program: &Program) {
        for buffer in program.mips.iter().filter_map(|n| self.buffers.get(n)) {
            // SAFETY: the buffer is a picture of the context.
            unsafe {
                self.gl.bind_texture(glow::TEXTURE_2D, Some(buffer.sides[buffer.front]));
                self.gl.generate_mipmap(glow::TEXTURE_2D);
            }
        }
    }

    fn screen_step(&mut self, kind: &str, i: usize) {
        // Out of its place for the time of the step, because the step changes the buffers.
        let row = match kind {
            "prepare" => &mut self.steps.prepare,
            "deferred" => &mut self.steps.deferred,
            _ => &mut self.steps.composite,
        };
        let (computing, own) = std::mem::take(&mut row[i]);
        for program in &computing {
            self.compute(program, self.size.map(|s| s as i32));
        }
        if let Some(program) = &own {
            self.make_small(program);
            let back: Vec<_> =
                program.targets.iter().filter_map(|n| self.buffers.get(n)).map(|b| (b.sides[1 - b.front], b.size)).collect();
            let size = back.first().map_or([1, 1], |b| b.1);
            self.draw_to(&back.iter().map(|b| b.0).collect::<Vec<_>>(), None);
            self.begin(program, Step::Screen, false);
            let [scale, x, y] = program.scale;
            let along = |i: usize, v: f32| (size[i] as f32 * v) as i32;
            // SAFETY: the context is current.
            unsafe { self.gl.viewport(along(0, x), along(1, y), along(0, scale).max(1), along(1, scale).max(1)) };
            self.whole_screen();
            for number in &program.targets {
                let stays = [format!("colortex{number}")]
                    .iter()
                    .any(|n| self.properties.get(&format!("flip.{}{}.{n}", self.folder, program.name)) == Some("false"));
                if let Some(buffer) = self.buffers.get_mut(number).filter(|_| !stays) {
                    buffer.front = 1 - buffer.front;
                }
            }
        }
        let row = match kind {
            "prepare" => &mut self.steps.prepare,
            "deferred" => &mut self.steps.deferred,
            _ => &mut self.steps.composite,
        };
        row[i] = (computing, own);
    }

    /// The program for a part of the world, or the one that stands in for it.
    fn program(&self, name: &'static str) -> Option<&Program> {
        let mut name = name;
        loop {
            if let Some(program) = self.steps.world.get(name) {
                return Some(program);
            }
            name = program::instead(name)?;
        }
    }

    fn set_dynamic(&self, program: &Program, name: &str, value: &Uniform) {
        for wish in program.values.iter().filter(|w| w.name == name) {
            Program::set(&self.gl, wish, value);
        }
    }

    /// Makes ready for a part of the world: its program, where it draws to, and how it blends.
    fn begin_world(&mut self, name: &'static str, stage: &str, blocks: bool, blend: Option<[u32; 4]>, eyes: &Eyes) -> bool {
        let Some(program) = self.program(name) else { return false };
        let light = name == "shadow";
        let (colors, depth, size) = if light {
            (self.shadow_colors.to_vec(), self.shadow_depths[0], [self.shadow_size; 2])
        } else {
            let sides = program.targets.iter().filter_map(|n| self.buffers.get(n)).map(|b| b.sides[b.front]).collect();
            (sides, self.depths[0], self.size.map(|s| s as i32))
        };
        self.draw_to(&colors, Some(depth));
        let Some(program) = self.program(name) else { return false };
        self.begin(program, if light { Step::Shadow } else { Step::World }, blocks);
        let number = STAGES.iter().position(|s| *s == stage).unwrap_or(0);
        self.set_dynamic(program, "renderStage", &(number as f32).into());
        if !blocks {
            self.set_dynamic(program, "atlasSize", &[0.0; 2].into());
        }
        self.load_matrix(context::PROJECTION, if light { &eyes.shadow_projection } else { &eyes.projection });
        let gl = &self.gl;
        // SAFETY: the context is current.
        unsafe {
            gl.viewport(0, 0, size[0], size[1]);
            // The light goes from 0 to 240 in the corners and from 0 to 1 on its picture.
            let small = Mat4::from_translation(Vec3::splat(1.0 / 32.0)) * Mat4::from_scale(Vec3::splat(1.0 / 256.0));
            for unit in [glow::TEXTURE1, glow::TEXTURE2] {
                gl.active_texture(unit);
                self.load_matrix(context::TEXTURE_MATRIX, &small);
            }
            gl.active_texture(glow::TEXTURE0);
            self.load_matrix(context::TEXTURE_MATRIX, &Mat4::IDENTITY);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.color_mask(true, true, true, true);
            match program.alpha {
                Some(None) => gl.disable(context::ALPHA_TEST),
                test => {
                    let (compare, limit) = test.flatten().unwrap_or((glow::GREATER, 0.1));
                    gl.enable(context::ALPHA_TEST);
                    (self.old.alpha_func)(compare, limit);
                }
            }
            let own = program.blends.iter().find(|b| b.0.is_none()).map(|b| b.1);
            match own.unwrap_or(blend) {
                Some([a, b, c, d]) => {
                    gl.enable(glow::BLEND);
                    gl.blend_func_separate(a, b, c, d);
                }
                None => gl.disable(glow::BLEND),
            }
            for (number, blend) in program.blends.iter().filter_map(|(n, b)| Some(((*n)?, b))) {
                let Some(place) = program.targets.iter().position(|t| *t == number) else { continue };
                let place = place as u32;
                match blend {
                    Some([a, b, c, d]) => {
                        gl.enable_draw_buffer(glow::BLEND, place);
                        gl.blend_func_separate_draw_buffer(place, *a, *b, *c, *d);
                    }
                    None => gl.disable_draw_buffer(glow::BLEND, place),
                }
            }
        }
        true
    }

    fn draw_sections<'a>(
        &self,
        slots: impl Iterator<Item = &'a u32>,
        passes: std::ops::Range<usize>,
        view: &Mat4,
        camera: DVec3,
    ) {
        // SAFETY: the matrix mode is for what follows.
        unsafe { (self.old.matrix_mode)(context::MODELVIEW) };
        for section in slots.filter_map(|s| self.sections.get(s)) {
            let start: u32 = section.counts[..passes.start].iter().sum();
            let count: u32 = section.counts[passes.clone()].iter().sum();
            if count == 0 {
                continue;
            }
            let place = (IVec3::from_array(section.position).as_dvec3() * 16.0 - camera).as_vec3();
            let matrix = *view * Mat4::from_translation(place);
            // SAFETY: the array has this many quads, and there are triangles for all of them.
            unsafe {
                (self.old.load_matrix)(matrix.to_cols_array().as_ptr());
                self.gl.bind_vertex_array(Some(section.array));
                self.gl.draw_elements(glow::TRIANGLES, count as i32 * 6, glow::UNSIGNED_INT, start as i32 * 24);
            }
        }
    }

    fn draw_shadows(&mut self, eyes: &Eyes, camera: DVec3) {
        self.draw_to(&self.shadow_colors.clone(), Some(self.shadow_depths[0]));
        // SAFETY: the target has both colours and a depth.
        unsafe {
            self.gl.color_mask(true, true, true, true);
            self.gl.depth_mask(true);
            self.gl.clear_buffer_f32_slice(glow::DEPTH, 0, &[1.0]);
            self.gl.clear_buffer_f32_slice(glow::COLOR, 0, &[1.0; 4]);
            self.gl.clear_buffer_f32_slice(glow::COLOR, 1, &[1.0; 4]);
        }
        let wanted = |name: &str| self.properties.get(name) != Some("false");
        let (terrain, water, bodies) = (wanted("shadowTerrain"), wanted("shadowTranslucent"), wanted("shadowEntities"));
        let half = self.shadow_distance() + 14.0;
        let slots: Vec<u32> = self
            .sections
            .iter()
            .filter(|(_, s)| {
                let middle = (IVec3::from_array(s.position).as_dvec3() * 16.0 + 8.0 - camera).as_vec3();
                let seen = eyes.shadow_view.transform_point3(middle);
                seen.x.abs() < half && seen.y.abs() < half
            })
            .map(|(slot, _)| *slot)
            .collect();
        if terrain && self.begin_world("shadow", "TERRAIN_SOLID", true, None, eyes) {
            // Leaves and the like throw a shadow from both sides.
            // SAFETY: the context is current.
            unsafe { self.gl.disable(glow::CULL_FACE) };
            self.draw_sections(slots.iter(), 0..2, &eyes.shadow_view, camera);
        }
        if bodies {
            self.draw_runs(2, Some("shadow"), None, eyes);
        }
        self.copy_depth(self.shadow_depths, [self.shadow_size; 2]);
        if water && self.begin_world("shadow", "TERRAIN_TRANSLUCENT", true, None, eyes) {
            self.draw_sections(slots.iter(), 2..3, &eyes.shadow_view, camera);
        }
        for program in &self.steps.shadowcomp {
            self.compute(program, [self.shadow_size; 2]);
        }
    }

    fn copy_depth(&self, [from, to]: [glow::Texture; 2], [width, height]: [i32; 2]) {
        let kind = glow::TEXTURE_2D;
        // SAFETY: both have the same format and at least this size.
        unsafe { self.gl.copy_image_sub_data(from, kind, 0, 0, 0, 0, to, kind, 0, 0, 0, 0, width, height, 1) };
    }

    /// Draws what the scene brought for a place in the order. `instead` is a program for all of it.
    fn draw_runs(&mut self, which: usize, instead: Option<&'static str>, blend: Option<[u32; 4]>, eyes: &Eyes) {
        let runs = std::mem::take(&mut self.runs[which]);
        for run in &runs {
            let name = instead.unwrap_or(run.program);
            if self.is_hidden(run) || !self.begin_world(name, run.stage, run.blocks, blend, eyes) {
                continue;
            }
            if let Some(program) = self.program(name).filter(|_| run.hurt > 0) {
                self.set_dynamic(program, "entityColor", &[1.0, 0.0, 0.0, f32::from(run.hurt) / 255.0].into());
            }
            let hand = name == "gbuffers_hand";
            let view = match (hand, instead.is_some()) {
                (true, _) => Mat4::IDENTITY,
                (_, true) => eyes.shadow_view,
                _ => eyes.view,
            };
            self.load_matrix(context::MODELVIEW, &view);
            if hand {
                // Always the same width of view, and in front of everything.
                let aspect = self.size[0] as f32 / self.size[1] as f32;
                let near = Mat4::from_scale(Vec3::new(1.0, 1.0, 0.125));
                self.load_matrix(context::PROJECTION, &(near * moment::perspective(70_f32.to_radians(), aspect, 0.05, 512.0)));
            }
            // SAFETY: the array has all quads of the scene, and there are triangles for all of them.
            unsafe {
                self.gl.disable(glow::CULL_FACE);
                self.gl.bind_vertex_array(Some(self.scene.0));
                self.gl.draw_elements(glow::TRIANGLES, run.count as i32 * 6, glow::UNSIGNED_INT, run.first as i32 * 24);
            }
        }
        self.runs[which] = runs;
    }

    /// Things of the sky that the pack draws itself.
    fn is_hidden(&self, run: &Run) -> bool {
        let key = match run.stage {
            "SUN" => "sun",
            "MOON" => "moon",
            "STARS" => "stars",
            "CLOUDS" => "clouds",
            _ => return false,
        };
        matches!(self.properties.get(key), Some("false" | "off"))
    }

    fn draw_world(&mut self, eyes: &Eyes, camera: DVec3, in_view: &[u32]) {
        const MIXED: [u32; 4] = [glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA];
        let screen = self.size.map(|s| s as i32);
        let depth = |gl: &glow::Context, write: bool| {
            // SAFETY: the context is current.
            unsafe { gl.depth_mask(write) }
        };
        depth(&self.gl, false);
        self.draw_runs(0, None, Some(MIXED), eyes);
        self.draw_runs(1, None, Some([glow::SRC_ALPHA, glow::ONE, glow::ONE, glow::ZERO]), eyes);
        depth(&self.gl, true);
        for (pass, stage) in [(0, "TERRAIN_SOLID"), (1, "TERRAIN_CUTOUT")] {
            if self.begin_world("gbuffers_terrain", stage, true, None, eyes) {
                // SAFETY: the context is current.
                unsafe { self.gl.enable(glow::CULL_FACE) };
                self.draw_sections(in_view.iter(), pass..pass + 1, &eyes.view, camera);
            }
        }
        self.draw_runs(2, None, Some(MIXED), eyes);
        // SAFETY: the context is current.
        unsafe {
            self.gl.enable(glow::POLYGON_OFFSET_FILL);
            self.gl.polygon_offset(-1.0, -10.0);
            depth(&self.gl, false);
            self.draw_runs(3, None, Some([glow::DST_COLOR, glow::SRC_COLOR, glow::ONE, glow::ZERO]), eyes);
            self.gl.disable(glow::POLYGON_OFFSET_FILL);
            depth(&self.gl, true);
        }
        self.copy_depth([self.depths[0], self.depths[2]], screen);
        self.draw_runs(6, None, Some(MIXED), eyes);
        self.copy_depth([self.depths[0], self.depths[1]], screen);
        for i in 0..self.steps.deferred.len() {
            self.screen_step("deferred", i);
        }
        depth(&self.gl, true);
        if self.begin_world("gbuffers_water", "TERRAIN_TRANSLUCENT", true, Some(MIXED), eyes) {
            // Water is seen from below too.
            // SAFETY: the context is current.
            unsafe { self.gl.disable(glow::CULL_FACE) };
            self.draw_sections(in_view.iter().rev(), 2..3, &eyes.view, camera);
        }
        self.draw_runs(4, None, Some(MIXED), eyes);
        self.draw_runs(5, None, Some(MIXED), eyes);
    }

    /// Shadows are drawn in every second frame only. In between the old ones are looked at from the new place.
    fn keep_shadows(&mut self, eyes: &mut Eyes, camera: DVec3, moved: bool) -> bool {
        if let Some((view, from)) = self.shadows_from.take().filter(|_| !moved && !self.fresh)
            // Some packs write down in this step what is around the camera, and that must be of this frame.
            && self.steps.shadowcomp.is_empty()
            && self.steps.world.get("shadow").is_some_and(|p| p.images.is_empty())
            && camera.distance_squared(from) < 16.0
        {
            eyes.shadow_view = view * Mat4::from_translation((camera - from).as_vec3());
            return true;
        }
        self.shadows_from = Some((eyes.shadow_view, camera));
        false
    }

    /// The last step, and the way back to the rest of Frost.
    fn finish(&mut self) {
        let [width, height] = self.size.map(|s| s as i32);
        if let Some(program) = self.steps.last.take() {
            self.make_small(&program);
            self.draw_to(&[self.done[0]], None);
            self.begin(&program, Step::Screen, false);
            // SAFETY: the context is current.
            unsafe { self.gl.viewport(0, 0, width, height) };
            self.whole_screen();
            self.steps.last = Some(program);
        } else if let Some(first) = self.buffers.get(&0).map(|b| b.sides[b.front]) {
            self.draw_to(&[self.done[0]], None);
            let to = self.targets.get(&vec![self.done[0]]).copied();
            self.draw_to(&[first], None);
            self.blit(to, [0, 0, width, height]);
        }
        // OpenGL has its first row below.
        self.draw_to(&[self.done[1]], None);
        let to = self.targets.get(&vec![self.done[1]]).copied();
        self.draw_to(&[self.done[0]], None);
        self.blit(to, [0, height, width, 0]);
        let (buffer, waiting) = &mut self.returns[self.turn];
        // SAFETY: the buffer has room for the picture and one number behind it.
        unsafe {
            let gl = &self.gl;
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(*buffer));
            gl.bind_framebuffer(glow::FRAMEBUFFER, to);
            let (format, kind) = (glow::RGBA, glow::UNSIGNED_BYTE);
            gl.read_pixels(0, 0, width, height, format, kind, PixelPackData::BufferOffset(0));
            if let Some(world) = self.targets.get(&vec![self.depths[0]]) {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(*world));
                let place = PixelPackData::BufferOffset((width * height * 4) as u32);
                gl.read_pixels(width / 2, height / 2, 1, 1, glow::DEPTH_COMPONENT, glow::FLOAT, place);
            }
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            gl.flush();
            *waiting = true;
        }
        self.turn = 1 - self.turn;
    }

    /// From the target that is bound to another one.
    fn blit(&self, to: Option<glow::Framebuffer>, [x, y, right, top]: [i32; 4]) {
        let [width, height] = self.size.map(|s| s as i32);
        let (color, look) = (glow::COLOR_BUFFER_BIT, glow::NEAREST);
        // SAFETY: both targets have one colour of the size of the screen.
        unsafe {
            self.gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, to);
            self.gl.color_mask(true, true, true, true);
            self.gl.blit_framebuffer(0, 0, width, height, x, y, right, top, color, look);
        }
    }

    /// The picture of the last frame, which is ready by now. To wait for this one would leave the processor idle.
    fn hand_over(&mut self, out: &mut Overlay) {
        let (buffer, waiting) = &mut self.returns[self.turn];
        if !std::mem::take(waiting) {
            return;
        }
        let [width, height] = self.size;
        let len = (width * height * 4) as usize;
        // SAFETY: the buffer has this many bytes, stays mapped as long as they are read, and nobody writes to it.
        unsafe {
            self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(*buffer));
            let from = self.gl.map_buffer_range(glow::PIXEL_PACK_BUFFER, 0, len as i32 + 4, glow::MAP_READ_BIT);
            if !from.is_null() {
                let bytes = std::slice::from_raw_parts(from, len + 4);
                out.write([width, height], 0, &bytes[..len]);
                self.middle_depth = f32::from_le_bytes(std::array::from_fn(|i| bytes[len + i]));
                self.gl.unmap_buffer(glow::PIXEL_PACK_BUFFER);
            }
            self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        }
    }
}

fn unsafe_max_texture(gl: &glow::Context) -> usize {
    // SAFETY: the context is current.
    unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) }.max(0) as usize
}

/// Program and stage for something that the scene brings.
fn program_for(which: usize, point: &Point) -> (&'static str, &'static str) {
    let white = point.layer == 0 && point.uv.iter().all(|v| *v < 2.0);
    match which {
        scene::SKY if white => ("gbuffers_skybasic", "SKY"),
        scene::GLOW if white => ("gbuffers_skybasic", "STARS"),
        // The moon and the sun are on opposite sides, and only one of them is pale. Packs treat both the same.
        scene::SKY | scene::GLOW => ("gbuffers_skytextured", "SUN"),
        scene::SOLID => ("gbuffers_entities", "ENTITIES"),
        scene::CRACKS => ("gbuffers_damagedblock", "DESTROY"),
        scene::HAND => ("gbuffers_hand", "HAND_SOLID"),
        _ if point.flags & scene::CLOUD != 0 => ("gbuffers_clouds", "CLOUDS"),
        _ if point.flags & scene::WEATHER != 0 => ("gbuffers_weather", "RAIN_SNOW"),
        _ if white => ("gbuffers_basic", "OUTLINE"),
        _ => ("gbuffers_textured", "PARTICLES"),
    }
}

/// A picture of the pack: a PNG file, or raw pixels with their size: `lut.dat TEXTURE_3D RGBA8 32 32 32 RGBA UNSIGNED_BYTE`.
fn own_picture(gl: &glow::Context, pack: &ShaderPack, value: &str) -> Option<Picture> {
    let mut words = value.split_whitespace();
    let bytes = pack.bytes(words.next()?)?;
    let words: Vec<&str> = words.collect();
    if words.is_empty() {
        let image = Image::decode(bytes)?;
        let id = texture(gl).ok()?;
        fill(gl, id, 0, [image.width, image.height], Some(&image.rgba));
        return Some(Picture { id, target: glow::TEXTURE_2D, look: Look::Repeated });
    }
    let (&[kind, internal], rest) = words.split_first_chunk::<2>()?;
    let (numbers, &[format, pixel]) = rest.split_last_chunk::<2>()?;
    let size: Vec<i32> = numbers.iter().map(|n| n.parse().ok().filter(|n| (1..=8192).contains(n))).collect::<Option<_>>()?;
    let [internal, ..] = formats::buffer(internal)?;
    let (format, pixel, each) = formats::pixels(format, pixel)?;
    if size.iter().map(|s| *s as usize).product::<usize>() * each != bytes.len() {
        return None;
    }
    let id = texture(gl).ok()?;
    let data = PixelUnpackData::Slice(Some(bytes));
    // SAFETY: the context is current, and there are exactly as many bytes as the size needs.
    let target = unsafe {
        match (kind, &size[..]) {
            ("TEXTURE_2D", &[width, height]) => {
                gl.bind_texture(glow::TEXTURE_2D, Some(id));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, internal as i32, width, height, 0, format, pixel, data);
                glow::TEXTURE_2D
            }
            ("TEXTURE_3D", &[width, height, depth]) => {
                gl.bind_texture(glow::TEXTURE_3D, Some(id));
                gl.tex_image_3d(glow::TEXTURE_3D, 0, internal as i32, width, height, depth, 0, format, pixel, data);
                glow::TEXTURE_3D
            }
            _ => {
                gl.delete_texture(id);
                return None;
            }
        }
    };
    Some(Picture { id, target, look: Look::Repeated })
}
