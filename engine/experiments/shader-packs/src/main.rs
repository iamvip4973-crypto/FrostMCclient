//! Opens an OpenGL context with the old names (`gl_Vertex` and the like) that shader packs use, and gives it small
//! programs of our own in each of the dialects that packs are written in.

use std::ffi::CString;
use std::num::NonZeroU32;

use glow::HasContext;
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{ContextApi, ContextAttributesBuilder, GlProfile, Version};
use glutin::display::GetGlDisplay;
use glutin::prelude::*;
use glutin_winit::{DisplayBuilder, GlWindow};
use winit::application::ApplicationHandler;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::raw_window_handle::HasWindowHandle;
use winit::window::{Window, WindowId};

const OLD_VERTEX: &str = "#version 120
attribute vec4 mc_Entity; attribute vec4 at_tangent; varying vec2 uv; varying vec4 color; varying float id;
uniform vec3 cameraPosition; uniform mat4 gbufferModelViewInverse;
void main() { uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy; color = gl_Color; id = mc_Entity.x;
  vec4 at = gbufferModelViewInverse * gl_ModelViewMatrix * gl_Vertex; at.xyz += cameraPosition * 0.0;
  gl_Position = ftransform(); gl_Position.xy += (gl_NormalMatrix * gl_Normal).xy * 0.0 + at_tangent.xy * 0.0; gl_FogFragCoord = at.x; }";
const OLD_FRAGMENT: &str = "#version 120
#extension GL_ARB_shader_texture_lod : enable
uniform sampler2D texture; uniform sampler2DShadow shadow; varying vec2 uv; varying vec4 color; varying float id;
/* DRAWBUFFERS:01 */
void main() { vec4 c = texture2D(texture, uv) * color * shadow2D(shadow, vec3(uv, 0.5)).x;
  gl_FragData[0] = vec4(mix(c.rgb, gl_Fog.color.rgb, 0.1), c.a); gl_FragData[1] = texture2DLod(texture, uv, 0.0) * id; }";
const NEW_VERTEX: &str = "#version 330 compatibility
in vec2 mc_midTexCoord; out vec2 uv; flat out int id; in vec4 mc_Entity;
void main() { uv = gl_MultiTexCoord0.xy + mc_midTexCoord * 0.0; id = int(mc_Entity.x); gl_Position = gl_ProjectionMatrix * gl_ModelViewMatrix * gl_Vertex; }";
const NEW_FRAGMENT: &str = "#version 330 compatibility
uniform sampler2D gtexture; uniform sampler2DShadow shadowtex0; in vec2 uv; flat in int id;
layout(location = 0) out vec4 a; layout(location = 1) out vec4 b;
void main() { a = texture(gtexture, uv) * texture(shadowtex0, vec3(uv, 0.5)); b = vec4(id) + textureLod(gtexture, uv, 0.0); }";
const COMPUTE: &str = "#version 430 compatibility
layout(local_size_x = 8, local_size_y = 8) in; layout(rgba16f) uniform image2D colorimg1; uniform sampler2D colortex0;
layout(r32ui) uniform uimage3D voxels; layout(std430, binding = 0) buffer Data { vec4 numbers[]; };
void main() { ivec2 at = ivec2(gl_GlobalInvocationID.xy); imageAtomicMax(voxels, ivec3(at, 0), 1u);
  imageStore(colorimg1, at, texelFetch(colortex0, at, 0) + numbers[0]); }";

fn program(gl: &glow::Context, parts: &[(u32, &str)]) -> Result<glow::Program, String> {
    // SAFETY: the context is current, and all names come from it.
    unsafe {
        let program = gl.create_program()?;
        for (kind, text) in parts {
            let shader = gl.create_shader(*kind)?;
            gl.shader_source(shader, text);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(gl.get_shader_info_log(shader));
            }
            gl.attach_shader(program, shader);
        }
        gl.link_program(program);
        if gl.get_program_link_status(program) { Ok(program) } else { Err(gl.get_program_info_log(program)) }
    }
}

struct Trial;

impl ApplicationHandler for Trial {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        let window = Window::default_attributes().with_visible(false);
        let builder = DisplayBuilder::new().with_window_attributes(Some(window));
        let (window, config) = builder
            .build(events, ConfigTemplateBuilder::new(), |mut all| {
                all.find(|c| c.hardware_accelerated() && c.srgb_capable()).expect("no format")
            })
            .expect("no display");
        let window = window.expect("no window");
        let attributes = ContextAttributesBuilder::new()
            .with_profile(GlProfile::Compatibility)
            .with_context_api(ContextApi::OpenGl(Some(Version::new(4, 6))))
            .build(Some(window.window_handle().expect("no handle").as_raw()));
        let display = config.display();
        // SAFETY: the window lives until the end of this function, longer than what is made for it.
        let gl = unsafe {
            let context = display.create_context(&config, &attributes).expect("no context");
            let shape = window.build_surface_attributes(Default::default()).expect("no size");
            let surface = display.create_window_surface(&config, &shape).expect("no surface");
            let _current = Box::leak(Box::new((context.make_current(&surface).expect("not current"), surface, NonZeroU32::MIN)));
            glow::Context::from_loader_function(|name| display.get_proc_address(&CString::new(name).unwrap()))
        };
        // SAFETY: the context is current.
        let [version, renderer, glsl] =
            [glow::VERSION, glow::RENDERER, glow::SHADING_LANGUAGE_VERSION].map(|n| unsafe { gl.get_parameter_string(n) });
        println!("{version} | {renderer} | GLSL {glsl}");
        let (vertex, fragment) = (glow::VERTEX_SHADER, glow::FRAGMENT_SHADER);
        let trials: [(&str, &[(u32, &str)]); 3] = [
            ("version 120", &[(vertex, OLD_VERTEX), (fragment, OLD_FRAGMENT)]),
            ("version 330 compatibility", &[(vertex, NEW_VERTEX), (fragment, NEW_FRAGMENT)]),
            ("version 430 compute", &[(glow::COMPUTE_SHADER, COMPUTE)]),
        ];
        for (name, parts) in trials {
            println!("{name}: {}", program(&gl, parts).map_or_else(|e| e, |_| "compiles".into()));
        }
        events.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: winit::event::WindowEvent) {}
}

fn main() {
    EventLoop::new().unwrap().run_app(&mut Trial).unwrap();
}
