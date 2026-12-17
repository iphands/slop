// Shared by shadow.wgsl and lit.wgsl (concatenated in render.rs).

struct Camera {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    eye: vec4<f32>,          // xyz = eye (screen frame, metres)
    light_dir: vec4<f32>,    // xyz = direction the light travels (normalised)
    light_color: vec4<f32>,  // rgb = radiance
    room: vec4<f32>,         // w, h, depth, time
    params: vec4<f32>,       // fog density (1/m), shadows on (0/1), shadow texel size, exposure
};

struct Inst {
    model: mat4x4<f32>,
    normal: mat4x4<f32>,     // inverse-transpose of the model 3x3, padded
    color_rough: vec4<f32>,  // base colour, roughness
    emis_metal: vec4<f32>,   // emissive, metallic
    flags: vec4<f32>,        // x: wall grid
};

@group(0) @binding(0) var<uniform> cam: Camera;
@group(0) @binding(1) var<storage, read> insts: array<Inst>;
