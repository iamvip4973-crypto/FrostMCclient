struct Surface {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec3f,
    @location(2) fog: f32,
    @location(3) @interpolate(flat) layer: u32,
}

@vertex
fn vertex(@location(0) data: vec4u, @location(1) section: vec4i) -> Surface {
    let local = vec3f(vec3u(data.x & 0xffffu, data.x >> 16u, data.y & 0xffffu)) / 2048.0 - 8.0;
    let position = vec3f((section.xyz - frame.camera_section) * 16) + (local - frame.camera_offset);
    var out: Surface;
    out.position = frame.view_projection * vec4f(position, 1.0);
    out.uv = vec2f(vec2u(data.z & 0xfffu, (data.z >> 12u) & 0xfffu)) / 2048.0;
    out.layer = (data.y >> 16u) & 0xfffu;
    out.color = unpack4x8unorm(data.w).rgb * lit(f32(data.z >> 24u) / 255.0, f32(data.w >> 24u) / 255.0);
    out.fog = fog_amount(position);
    return out;
}

@fragment
fn solid(in: Surface) -> @location(0) vec4f {
    let texel = textureSample(sprites, sprite_sampler, in.uv, in.layer);
    return vec4f(mix(texel.rgb * in.color, frame.fog_color, in.fog), 1.0);
}

@fragment
fn cutout(in: Surface) -> @location(0) vec4f {
    let texel = textureSample(sprites, sprite_sampler, in.uv, in.layer);
    if texel.a < 0.5 {
        discard;
    }
    return vec4f(mix(texel.rgb * in.color, frame.fog_color, in.fog), 1.0);
}

@fragment
fn translucent(in: Surface) -> @location(0) vec4f {
    let texel = textureSample(sprites, sprite_sampler, in.uv, in.layer);
    if texel.a < 0.01 {
        discard;
    }
    return vec4f(mix(texel.rgb * in.color, frame.fog_color, in.fog), texel.a);
}
