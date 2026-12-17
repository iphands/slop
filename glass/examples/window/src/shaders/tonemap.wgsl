// Fullscreen triangle: HDR (resolved) → exposure → ACES fit (Narkowicz 2015) → linear output;
// the sRGB surface does the gamma encode.

@group(0) @binding(0) var hdr: texture_2d<f32>;

struct Params { exposure: f32, _pad0: f32, _pad1: f32, _pad2: f32 };
@group(0) @binding(1) var<uniform> tp: Params;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_tonemap(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(hdr, vec2<i32>(pos.xy), 0).rgb;
    return vec4<f32>(aces(c * tp.exposure), 1.0);
}
