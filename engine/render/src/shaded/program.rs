//! One step of a pack: its program, compiled, and what is known about it.

use frost_shaders::{Directives, Expression, Macros, Memory, Properties, ShaderPack, Value};
use glam::Mat4;
use glow::HasContext;

use super::formats;

pub const ENTITY: u32 = 10;
pub const MIDDLE: u32 = 11;
pub const TANGENT: u32 = 12;
pub const TO_MIDDLE: u32 = 13;

/// Something that a program asks for by its name.
pub struct Wish {
    pub name: String,
    pub kind: u32,
    pub place: glow::UniformLocation,
}

pub struct Program {
    pub name: String,
    pub id: glow::Program,
    pub values: Vec<Wish>,
    pub samplers: Vec<Wish>,
    pub images: Vec<Wish>,
    /// Buffers that it writes.
    pub targets: Vec<usize>,
    /// Buffers that it reads made smaller.
    pub mips: Vec<usize>,
    pub constants: Directives,
    /// For one buffer or all: how to blend, or not at all.
    pub blends: Vec<(Option<usize>, Option<[u32; 4]>)>,
    /// Which alpha is drawn, if the pack says so. The inner `None` is all of them.
    pub alpha: Option<Option<(u32, f32)>>,
    /// Part of the picture that it draws to, and where that begins.
    pub scale: [f32; 3],
    /// For one that computes: groups in each direction, or a part of the screen and the size of a group.
    pub groups: Option<Groups>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Groups {
    Fixed([u32; 3]),
    Screen([f32; 2], [u32; 2]),
}

#[derive(Clone, Copy, Debug)]
pub enum Uniform {
    Value(Value),
    Matrix(Mat4),
}

impl<T: Into<Value>> From<T> for Uniform {
    fn from(v: T) -> Self {
        Self::Value(v.into())
    }
}

/// Programs that take the place of one that the pack does not have.
pub fn instead(name: &str) -> Option<&'static str> {
    Some(match name {
        "gbuffers_line" | "gbuffers_textured" | "gbuffers_skybasic" => "gbuffers_basic",
        "gbuffers_textured_lit" | "gbuffers_skytextured" | "gbuffers_clouds" | "gbuffers_armor_glint" => "gbuffers_textured",
        "gbuffers_terrain" | "gbuffers_entities" | "gbuffers_hand" | "gbuffers_weather" | "gbuffers_particles" => {
            "gbuffers_textured_lit"
        }
        "gbuffers_damagedblock" | "gbuffers_water" | "gbuffers_terrain_solid" | "gbuffers_terrain_cutout" => "gbuffers_terrain",
        "gbuffers_entities_translucent" => "gbuffers_entities",
        "gbuffers_hand_water" => "gbuffers_hand",
        "shadow_solid" | "shadow_cutout" | "shadow_water" | "shadow_entities" => "shadow",
        _ => return None,
    })
}

/// Whether the settings of the pack leave a program out: `program.world0/composite1.enabled = BLOOM`.
fn is_on(pack: &ShaderPack, properties: &Properties, known: &Macros, path: &str) -> bool {
    let Some(condition) = properties.get(&format!("program.{path}.enabled")) else { return true };
    let names = |name: &str| match pack.value(name) {
        Some("true") => Some(true.into()),
        Some("false") => Some(false.into()),
        _ => Some(frost_shaders::evaluate(known.get(name)?, known)?),
    };
    Expression::parse(condition, &mut 0).and_then(|e| e.value(&names, &mut Memory::default())).is_none_or(|v| v.parts[0] != 0.0)
}

pub struct Builder<'a> {
    pub gl: &'a glow::Context,
    pub pack: &'a ShaderPack,
    pub properties: &'a Properties,
    pub known: &'a Macros,
    /// Of the dimension, with a `/` at the end.
    pub folder: &'a str,
    pub problems: Vec<String>,
}

impl Builder<'_> {
    /// `None` if the pack does not have it, leaves it out, or it does not compile. The last one is a problem.
    pub fn build(&mut self, name: &str) -> Option<Program> {
        let path = format!("{}{name}", self.folder);
        let text = |end: &str| self.pack.program(&format!("{path}.{end}"));
        let (vertex, fragment) = (text("vsh")?, text("fsh")?);
        if !is_on(self.pack, self.properties, self.known, &path) {
            return None;
        }
        let geometry = text("gsh");
        let mut parts = vec![(glow::VERTEX_SHADER, vertex.as_str()), (glow::FRAGMENT_SHADER, fragment.as_str())];
        parts.extend(geometry.as_deref().map(|g| (glow::GEOMETRY_SHADER, g)));
        let constants = Directives::read(&fragment);
        self.link(name, &path, &parts, constants)
    }

    /// Those that compute before a step: `composite.csh`, `composite_a.csh` and so on.
    pub fn computing(&mut self, name: &str) -> Vec<Program> {
        let names = std::iter::once(name.to_owned()).chain(('a'..='z').map(|c| format!("{name}_{c}")));
        let mut found = Vec::new();
        for name in names {
            let path = format!("{}{name}", self.folder);
            let Some(text) = self.pack.program(&format!("{path}.csh")) else { continue };
            if !is_on(self.pack, self.properties, self.known, &path) {
                continue;
            }
            let constants = Directives::read(&text);
            let groups = groups(&text, &constants);
            if let Some(mut program) = self.link(&name, &path, &[(glow::COMPUTE_SHADER, &text)], constants) {
                program.groups = Some(groups);
                found.push(program);
            }
        }
        found
    }

    fn link(&mut self, name: &str, path: &str, parts: &[(u32, &str)], constants: Directives) -> Option<Program> {
        // Packs lean on what some drivers give old programs without being asked: whole numbers and the number of a corner.
        let helped = |problem| {
            let texts: Option<Vec<(u32, String)>> =
                parts.iter().map(|(kind, text)| Some((*kind, with_whole_numbers(text)?))).collect();
            let again = texts.map(|t| link(self.gl, &t.iter().map(|(k, t)| (*k, t.as_str())).collect::<Vec<_>>()));
            again.and_then(Result::ok).ok_or(problem)
        };
        match link(self.gl, parts).or_else(helped) {
            Ok(id) => Some(self.describe(name, path, id, constants)),
            Err(problem) => {
                self.problems.push(format!("{path}: {}", problem.trim()));
                None
            }
        }
    }

    pub fn describe(&self, name: &str, path: &str, id: glow::Program, constants: Directives) -> Program {
        let gl = self.gl;
        let mut program = Program {
            name: name.to_owned(),
            id,
            values: Vec::new(),
            samplers: Vec::new(),
            images: Vec::new(),
            targets: constants.targets.clone(),
            mips: Vec::new(),
            blends: Vec::new(),
            alpha: None,
            scale: [1.0, 0.0, 0.0],
            groups: None,
            constants,
        };
        // SAFETY: the context is current and the program was linked in it.
        unsafe {
            for i in 0..gl.get_active_uniforms(id) {
                let Some(uniform) = gl.get_active_uniform(id, i) else { continue };
                let name = uniform.name.trim_end_matches("[0]").to_owned();
                // Those with old names have no place.
                let Some(place) = gl.get_uniform_location(id, &uniform.name) else { continue };
                let wishes = match uniform.utype {
                    glow::FLOAT..=glow::FLOAT_VEC4
                    | glow::INT_VEC2..=glow::FLOAT_MAT4
                    | glow::INT
                    | glow::UNSIGNED_INT_VEC2..=glow::UNSIGNED_INT_VEC4
                    | glow::UNSIGNED_INT => &mut program.values,
                    0x904C..=0x906C => &mut program.images,
                    _ => &mut program.samplers,
                };
                wishes.push(Wish { name, kind: uniform.utype, place });
            }
        }
        for (key, value) in &program.constants.constants {
            let mip = key.strip_suffix("MipmapEnabled").filter(|_| value == "true").and_then(formats::buffer_number);
            program.mips.extend(mip);
        }
        for own in [path, name] {
            let blend = |v: &str| {
                let factors: Vec<u32> = v.split_whitespace().filter_map(formats::factor).collect();
                <[u32; 4]>::try_from(factors).ok()
            };
            if let Some(v) = self.properties.get(&format!("blend.{own}")) {
                program.blends.insert(0, (None, blend(v)));
            }
            for (buffer, v) in self.properties.below(&format!("blend.{own}.")) {
                program.blends.extend(formats::buffer_number(buffer).map(|b| (Some(b), blend(v))));
            }
            if let Some(v) = self.properties.get(&format!("alphaTest.{own}")) {
                let test = v.split_once(' ').and_then(|(f, r)| Some((formats::comparison(f)?, r.trim().parse().ok()?)));
                program.alpha = Some(test);
            }
            if let Some(v) = self.properties.get(&format!("scale.{own}")) {
                let numbers: Vec<f32> = v.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                numbers.iter().take(3).enumerate().for_each(|(i, n)| program.scale[i] = n.clamp(0.0, 1.0));
            }
        }
        program
    }
}

fn groups(text: &str, constants: &Directives) -> Groups {
    let numbers = |name: &str| {
        let value = constants.constants.get(name)?;
        let list = value.split_once('(')?.1.split(')').next()?;
        list.split(',').map(|n| Some(frost_shaders::evaluate(n, &constants.macros)?.parts[0])).collect::<Option<Vec<f32>>>()
    };
    if let Some(&[x, y, z]) = numbers("workGroups").as_deref() {
        return Groups::Fixed([x as u32, y as u32, z as u32]);
    }
    let local = |axis: &str| {
        let rest = text.split_once(&format!("local_size_{axis}"))?.1.trim_start_matches([' ', '=']);
        rest[..rest.find(|c: char| !c.is_ascii_digit())?].parse().ok()
    };
    let part = numbers("workGroupsRender").and_then(|n| <[f32; 2]>::try_from(n).ok()).unwrap_or([1.0; 2]);
    Groups::Screen(part, [local("x"), local("y")].map(|n: Option<u32>| n.unwrap_or(1).max(1)))
}

/// Asks for `GL_EXT_gpu_shader4`, in programs too old to have what is in it.
fn with_whole_numbers(text: &str) -> Option<String> {
    let start = text.find("#version")?;
    let end = start + text[start..].find('\n')? + 1;
    let version: u32 = text[start + 8..end].split_whitespace().next()?.parse().ok()?;
    (version < 130).then(|| format!("{}#extension GL_EXT_gpu_shader4 : enable\n{}", &text[..end], &text[end..]))
}

pub fn link(gl: &glow::Context, parts: &[(u32, &str)]) -> Result<glow::Program, String> {
    // SAFETY: the context is current, and all names come from it.
    unsafe {
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        let mut problem = None;
        for (kind, text) in parts {
            let shader = gl.create_shader(*kind)?;
            gl.shader_source(shader, text);
            gl.compile_shader(shader);
            gl.attach_shader(program, shader);
            shaders.push(shader);
            if !gl.get_shader_compile_status(shader) {
                problem = Some(gl.get_shader_info_log(shader));
                break;
            }
        }
        if problem.is_none() {
            for (place, name) in
                [(ENTITY, "mc_Entity"), (MIDDLE, "mc_midTexCoord"), (TANGENT, "at_tangent"), (TO_MIDDLE, "at_midBlock")]
            {
                gl.bind_attrib_location(program, place, name);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                problem = Some(gl.get_program_info_log(program));
            }
        }
        // They go when the program goes.
        shaders.into_iter().for_each(|s| gl.delete_shader(s));
        match problem {
            Some(problem) => {
                gl.delete_program(program);
                Err(problem)
            }
            None => Ok(program),
        }
    }
}

impl Program {
    /// Sets one value, in the form that the program has it. The program must be in use.
    pub fn set(gl: &glow::Context, wish: &Wish, value: &Uniform) {
        let place = Some(&wish.place);
        // SAFETY: the place belongs to the program in use, and the kind is its own.
        unsafe {
            match value {
                Uniform::Matrix(m) if wish.kind == glow::FLOAT_MAT3 => {
                    gl.uniform_matrix_3_f32_slice(place, false, &glam::Mat3::from_mat4(*m).to_cols_array());
                }
                Uniform::Matrix(m) => gl.uniform_matrix_4_f32_slice(place, false, &m.to_cols_array()),
                Uniform::Value(v) => {
                    let [x, y, z, w] = v.parts;
                    let whole = v.parts.map(|v| v as i32);
                    match wish.kind {
                        glow::FLOAT => gl.uniform_1_f32(place, x),
                        glow::FLOAT_VEC2 => gl.uniform_2_f32(place, x, y),
                        glow::FLOAT_VEC3 => gl.uniform_3_f32(place, x, y, z),
                        glow::FLOAT_VEC4 => gl.uniform_4_f32(place, x, y, z, w),
                        glow::INT | glow::BOOL => gl.uniform_1_i32(place, whole[0]),
                        glow::UNSIGNED_INT => gl.uniform_1_u32(place, x as u32),
                        glow::INT_VEC2 | glow::BOOL_VEC2 => gl.uniform_2_i32(place, whole[0], whole[1]),
                        glow::INT_VEC3 | glow::BOOL_VEC3 => gl.uniform_3_i32(place, whole[0], whole[1], whole[2]),
                        glow::INT_VEC4 | glow::BOOL_VEC4 => gl.uniform_4_i32(place, whole[0], whole[1], whole[2], whole[3]),
                        _ => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_programs_ask_for_whole_numbers() {
        let old = with_whole_numbers("#version 120 // old\nvoid main() {}\n").unwrap();
        assert_eq!(old, "#version 120 // old\n#extension GL_EXT_gpu_shader4 : enable\nvoid main() {}\n");
        assert_eq!(with_whole_numbers("#version 330 compatibility\nvoid main() {}"), None);
    }
}
