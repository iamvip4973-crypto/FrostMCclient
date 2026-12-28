const BRIGHT = 1u;
const NO_FOG = 2u;
const GLINT = 4u;
const PORTAL = 8u;

struct Point {
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    // Sky light, block light, flags, how red.
    @location(3) extra: vec4u,
    @location(4) layer: u32,
}

struct Paint {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) fog: f32,
    @location(3) hurt: f32,
    @location(4) @interpolate(flat) layer: u32,
    @location(5) @interpolate(flat) flags: u32,
}

fn painted(point: Point, position: vec4f) -> Paint {
    var out: Paint;
    out.position = position;
    out.uv = point.uv;
    out.color = point.color;
    if (point.extra.z & BRIGHT) == 0u {
        out.color = vec4f(point.color.rgb * lit(f32(point.extra.x) / 255.0, f32(point.extra.y) / 255.0), point.color.a);
    }
    out.fog = 0.0;
    out.hurt = f32(point.extra.w) / 255.0;
    out.layer = point.layer;
    out.flags = point.extra.z;
    if (point.extra.z & PORTAL) != 0u {
        out.color.r = f32(point.extra.x + point.extra.y * 256u);
    }
    return out;
}

@vertex
fn world(point: Point) -> Paint {
    var out = painted(point, frame.view_projection * vec4f(point.position, 1.0));
    if (point.extra.z & NO_FOG) == 0u {
        out.fog = fog_amount(point.position);
    }
    return out;
}

@vertex
fn hand(point: Point) -> Paint {
    // The nearer half of the depth belongs to the interface.
    return painted(point, frame.hand_projection * vec4f(point.position, 1.0) * vec4f(1.0, 1.0, 0.5, 1.0));
}

@vertex
fn overlay(point: Point) -> Paint {
    let place = point.position.xy / vec2f(frame.screen_width, frame.screen_height) * 2.0 - 1.0;
    return painted(point, vec4f(place.x, -place.y, 0.5 + point.position.z * 0.5, 1.0));
}

fn glint_at(place: vec2i) -> vec3f {
    let size = i32(frame.glint.z);
    return textureLoad(atlas, vec2i(frame.glint.xy) + ((place % size) + size) % size, 0).rgb;
}

// The pattern that moves over enchanted things, without hard pixels.
fn glint(uv: vec2f) -> vec3f {
    let at = vec2f(uv.x * 0.98 - uv.y * 0.17, uv.x * 0.17 + uv.y * 0.98) + frame.glint_moved - 0.5;
    let first = vec2i(floor(at));
    let part = fract(at);
    let above = mix(glint_at(first), glint_at(first + vec2i(1, 0)), part.x);
    let below = mix(glint_at(first + vec2i(0, 1)), glint_at(first + vec2i(1, 1)), part.x);
    let color = mix(above, below, part.y);
    return color * color * 0.75;
}

// Layers of stars that turn and slide over each other. They belong to the screen and not to the block, so they seem to be far away.
fn portal(corner: vec2f, size: f32, place: vec2f) -> vec3f {
    let at = (place - 0.5 * vec2f(frame.screen_width, frame.screen_height)) / frame.screen_height;
    var color = vec3f(0.01, 0.04, 0.05);
    for (var i = 1; i <= 14; i++) {
        let n = f32(i);
        let turn = vec2f(cos(n * n * 0.8), sin(n * n * 0.8));
        let turned = vec2f(at.x * turn.x - at.y * turn.y, at.x * turn.y + at.y * turn.x);
        let moved = turned * (4.0 - n * 0.2) + vec2f(n * 0.37, n * 0.61 + frame.time * (0.004 + 0.0012 * n));
        let star = textureLoad(atlas, vec2i(corner + fract(moved) * (size - 0.01)), 0).rgb;
        color += star * (vec3f(0.16, 0.26, 0.28) + vec3f(0.12, 0.12, 0.14) * sin(n * vec3f(2.1, 1.3, 0.9) + vec3f(0.0, 1.0, 2.0)));
    }
    return color;
}

@fragment
fn paint(in: Paint) -> @location(0) vec4f {
    // Both are read, because the hardware needs the same reads for neighbouring pixels.
    let block = textureSample(sprites, sprite_sampler, in.uv, max(in.layer, 1u) - 1u);
    let other = textureLoad(atlas, vec2u(max(in.uv, vec2f(0.0))), 0);
    let texel = select(block, other, in.layer == 0u) * in.color;
    if (in.flags & PORTAL) != 0u {
        return vec4f(mix(portal(in.uv, in.color.r, in.position.xy), frame.fog_color, in.fog), 1.0);
    }
    if texel.a < 0.02 {
        discard;
    }
    var color = mix(texel.rgb, vec3f(1.0, 0.0, 0.0), in.hurt);
    if (in.flags & GLINT) != 0u && frame.glint.z > 0.0 {
        color = min(color + glint(in.uv), vec3f(1.0));
    }
    return vec4f(mix(color, frame.fog_color, in.fog), texel.a);
}
