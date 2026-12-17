// Compose pass: blit an offscreen view into the current viewport (the main rect or the PiP inset),
// or fill the viewport with the inset's border colour. Sampling the sRGB view texture yields
// linear colour and the sRGB surface re-encodes it, so the blit is colour-exact.

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Fullscreen triangle over the viewport; uv (0,0) = top-left of the viewport.
@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> VsOut {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: VsOut;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}

@fragment
fn fs_tex(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(src, samp, in.uv).rgb, 1.0);
}

@fragment
fn fs_border(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.80, 0.82, 0.86, 1.0);
}
