// Depth-only pass from the key light.

@vertex
fn vs_shadow(@location(0) pos: vec3<f32>, @builtin(instance_index) ii: u32) -> @builtin(position) vec4<f32> {
    return cam.light_view_proj * insts[ii].model * vec4<f32>(pos, 1.0);
}
