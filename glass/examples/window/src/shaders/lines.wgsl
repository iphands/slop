// World view lines (frustum, screen outline, webcam cone): unlit, into the HDR target.
// Drawn twice: an "x-ray" pass with no depth test at reduced intensity, so segments hidden behind
// the laptop lid (the frustum's part inside the virtual room) stay visible, then a depth-tested
// pass at full intensity on top.

struct LOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_line(@location(0) pos: vec3<f32>, @location(1) color: vec3<f32>) -> LOut {
    var o: LOut;
    o.clip = cam.view_proj * vec4<f32>(pos, 1.0);
    o.color = color;
    return o;
}

@fragment
fn fs_line(in: LOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color * 1.6, 1.0);
}

@fragment
fn fs_xray(in: LOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color * 0.45, 1.0);
}
