// Fullscreen triangle: HDR (resolved) → exposure → ACES fit (Narkowicz 2015) → linear output;
// the sRGB surface does the gamma encode.

@group(0) @binding(0) var hdr: texture_2d<f32>;

// exposure; debug grid on (0/1); pixels per centimetre on the glass (x, y).
struct Params { exposure: f32, grid: f32, px_per_cm_x: f32, px_per_cm_y: f32 };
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
    var out = aces(c * tp.exposure);
    if (tp.grid > 0.5) {
        // 1 cm grid on the glass, centred on the window: points on the screen plane land on the
        // same pixel from every eye position, so a screen-space grid IS a grid on the glass.
        let centre = vec2<f32>(textureDimensions(hdr)) * 0.5;
        let ppc = vec2<f32>(tp.px_per_cm_x, tp.px_per_cm_y);
        let cm = (pos.xy - centre) / ppc;
        let px = abs(fract(cm + 0.5) - 0.5) * ppc;            // distance to nearest line, px
        let n = abs(round(cm));
        let on = min(px.x, px.y) < 0.75;
        let ten = (px.x < 1.25 && n.x % 10.0 == 0.0) || (px.y < 1.25 && n.y % 10.0 == 0.0);
        let five = (px.x < 1.0 && n.x % 5.0 == 0.0) || (px.y < 1.0 && n.y % 5.0 == 0.0);
        if (ten) {
            out = vec3<f32>(1.0, 0.15, 0.1);
        } else if (five) {
            out = vec3<f32>(1.0, 1.0, 0.2);
        } else if (on) {
            out = mix(out, vec3<f32>(1.0), 0.7);
        }
    }
    return vec4<f32>(out, 1.0);
}
