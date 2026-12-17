// Main pass: GGX-lite + Lambert key light with PCF shadows, hemisphere ambient, rim, fog,
// antialiased wall grid. Writes linear HDR.

@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_samp: sampler_comparison;

const PI: f32 = 3.14159265;
const SKY: vec3<f32> = vec3<f32>(0.42, 0.50, 0.66);
const GROUND: vec3<f32> = vec3<f32>(0.20, 0.17, 0.15);
const FOG: vec3<f32> = vec3<f32>(0.10, 0.13, 0.19);
const RIM: vec3<f32> = vec3<f32>(0.55, 0.70, 1.00);

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) inst: u32,
};

@vertex
fn vs_main(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @builtin(instance_index) ii: u32) -> VsOut {
    let m = insts[ii];
    let w = m.model * vec4<f32>(pos, 1.0);
    var o: VsOut;
    o.clip = cam.view_proj * w;
    o.world = w.xyz;
    o.normal = (m.normal * vec4<f32>(nrm, 0.0)).xyz;
    o.inst = ii;
    return o;
}

// 3x3 PCF. 1 = lit, 0 = in shadow.
fn shadow(world: vec3<f32>, n: vec3<f32>, ndl: f32) -> f32 {
    if (cam.params.y < 0.5) {
        return 1.0;
    }
    // Normal offset scaled by how grazing the light is (fights acne without peter-panning).
    let offset = n * (0.0015 + 0.003 * (1.0 - ndl));
    let lp = cam.light_view_proj * vec4<f32>(world + offset, 1.0);
    let ndc = lp.xyz / lp.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z > 1.0) {
        return 1.0;
    }
    let t = cam.params.z;
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            sum += textureSampleCompareLevel(shadow_map, shadow_samp, uv + vec2<f32>(f32(x), f32(y)) * t, ndc.z);
        }
    }
    return sum / 9.0;
}

// Antialiased grid-line coverage for coordinates `g` (in cells).
fn grid_line(g: vec2<f32>) -> f32 {
    let w = fwidth(g);
    let d = abs(fract(g - 0.5) - 0.5) / max(w, vec2<f32>(1e-5));
    return 1.0 - min(min(d.x, d.y), 1.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let m = insts[in.inst];
    let n = normalize(in.normal);
    let v = normalize(cam.eye.xyz - in.world);
    let l = -cam.light_dir.xyz;
    let h = normalize(l + v);

    // Wall grid: 5 cm cells on the plane the surface lies in. Derivatives are taken for all three
    // projections in uniform control flow, then one is selected.
    let cell = 0.05;
    let gx = grid_line(in.world.zy / cell);
    let gy = grid_line(in.world.xz / cell);
    let gz = grid_line(in.world.xy / cell);
    let an = abs(n);
    var line = gz;
    if (an.x > an.y && an.x > an.z) { line = gx; } else if (an.y > an.z) { line = gy; }
    line = line * m.flags.x;

    var base = m.color_rough.rgb;
    base = mix(base, base * 0.55 + vec3<f32>(0.03, 0.05, 0.08), line * 0.8);
    let rough = clamp(m.color_rough.w, 0.05, 1.0);
    let metal = m.emis_metal.w;

    let ndl = max(dot(n, l), 0.0);
    let ndv = max(dot(n, v), 1e-4);
    let ndh = max(dot(n, h), 0.0);
    let vdh = max(dot(v, h), 0.0);

    // GGX D, Schlick F, Schlick-Smith G.
    let a = rough * rough;
    let a2 = a * a;
    let dd = ndh * ndh * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * dd * dd);
    let f0 = mix(vec3<f32>(0.04), base, metal);
    let f = f0 + (1.0 - f0) * pow(1.0 - vdh, 5.0);
    let k = (rough + 1.0) * (rough + 1.0) / 8.0;
    let g = (ndl / (ndl * (1.0 - k) + k)) * (ndv / (ndv * (1.0 - k) + k));
    let spec = d * f * g / max(4.0 * ndl * ndv, 1e-4);
    let diffuse = (1.0 - f) * (1.0 - metal) * base / PI;

    let vis = shadow(in.world, n, ndl);
    var color = (diffuse + spec) * cam.light_color.rgb * ndl * vis;

    // Hemisphere ambient for diffuse.
    let hemi = mix(GROUND, SKY, n.y * 0.5 + 0.5);
    color += hemi * base * (1.0 - metal) * 0.35;
    // Cheap environment reflection: a bright sky / dark floor gradient seen along the reflection
    // vector, with a soft "window" highlight; Fresnel-weighted, dimmed by roughness. This is what
    // makes metals read as metal instead of brown plastic.
    let r = reflect(-v, n);
    let env = mix(GROUND * 0.6, SKY * 1.6, smoothstep(-0.3, 0.6, r.y))
        + vec3<f32>(2.2, 2.1, 1.9) * pow(max(dot(r, l), 0.0), mix(64.0, 4.0, rough)) * 0.25;
    let fr = f0 + (max(vec3<f32>(1.0 - rough), f0) - f0) * pow(1.0 - ndv, 5.0);
    color += env * fr * (1.0 - 0.7 * rough) * mix(0.6, 1.0, vis);
    // Rim light: cool edge glow that separates objects from the room.
    let rim = pow(1.0 - ndv, 3.0) * (1.0 - m.flags.x);
    color += RIM * rim * 0.25;
    color += m.emis_metal.rgb;

    // Exponential distance fog toward the room colour.
    let dist = length(cam.eye.xyz - in.world);
    let fog = 1.0 - exp(-dist * cam.params.x);
    color = mix(color, FOG, fog);
    return vec4<f32>(color, 1.0);
}
