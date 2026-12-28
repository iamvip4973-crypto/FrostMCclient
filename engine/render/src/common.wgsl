struct Frame {
    view_projection: mat4x4f,
    // Section the camera is in, and its place there in blocks. Together they stay exact far from the origin.
    camera_section: vec3i,
    fog_start: f32,
    camera_offset: vec3f,
    fog_end: f32,
    fog_color: vec3f,
    // Brightness of the sky, 0 to 1.
    daylight: f32,
    sky_tint: vec3f,
    screen_width: f32,
    ambient: vec3f,
    screen_height: f32,
    hand_projection: mat4x4f,
    // Place and size of the pattern of enchanted things in the atlas, and how far it has moved.
    glint: vec4f,
    glint_moved: vec2f,
    haze: vec2f,
    // Seconds.
    time: f32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var sprites: texture_2d_array<f32>;
@group(0) @binding(2) var sprite_sampler: sampler;
@group(0) @binding(3) var atlas: texture_2d<f32>;

// Light levels fall off quickly at first and slowly at the end.
fn curve(level: f32) -> f32 {
    return level / (4.0 - 3.0 * level);
}

fn lit(sky: f32, block: f32) -> vec3f {
    let sun = curve(sky) * frame.daylight * frame.sky_tint;
    let b = curve(block) * 1.4;
    // Torches are warm: green and blue fade earlier than red.
    let torch = vec3f(b, b * ((b * 0.6 + 0.4) * 0.6 + 0.4), b * (b * b * 0.6 + 0.4));
    let light = frame.ambient + sun + torch;
    return clamp(mix(light, vec3f(0.75), 0.04), vec3f(0.0), vec3f(1.0));
}

// The edge of the world, and the haze of the air, whichever is thicker.
fn fog_amount(position: vec3f) -> f32 {
    let distance = max(length(position.xz), abs(position.y));
    let edge = (distance - frame.fog_start) / (frame.fog_end - frame.fog_start);
    let haze = (length(position) - frame.haze.x) / (frame.haze.y - frame.haze.x);
    return clamp(max(edge, haze), 0.0, 1.0);
}

