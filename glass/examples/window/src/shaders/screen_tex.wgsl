// The dummy laptop's screen: the unit quad (world mesh `Quad`) textured with the live real view.
// The texture is already tonemapped; it is written back into the HDR target scaled up a little
// so the second ACES pass leaves it reading as a bright display rather than a dim print.

@group(1) @binding(0) var src: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct SOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_screen(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @builtin(instance_index) ii: u32) -> SOut {
    var o: SOut;
    o.clip = cam.view_proj * insts[ii].model * vec4<f32>(pos, 1.0);
    // Quad x, y ∈ [-1, 1], +Y up; texture v grows downward.
    o.uv = vec2<f32>(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    return o;
}

@fragment
fn fs_screen(in: SOut) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(src, samp, in.uv).rgb * 1.3, 1.0);
}
