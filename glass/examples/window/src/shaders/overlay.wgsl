// Console overlay (Plan 10): pixel-space quads drawn last on the surface. A quad is either the
// translucent panel (glyph = 0xFFFFFFFF) or one 8x8 font8x8 glyph, scaled by an integer.
// The font lives in the uniform: 96 glyphs (ASCII 0x20..0x7F) x 8 row bytes, packed 4 per u32
// (little-endian), 4 u32 per vec4. Bit 0 of a row byte is the leftmost pixel.

struct Overlay {
    screen: vec4<f32>,                 // width, height (px), unused, unused
    font: array<vec4<u32>, 48>,        // 768 bytes
};

@group(0) @binding(0) var<uniform> u: Overlay;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,                   // font pixels, (0,0) top-left of the quad
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) glyph: u32,
};

@vertex
fn vs_quad(
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) glyph: u32,
) -> VsOut {
    // Two triangles: (0,0) (1,0) (0,1) / (0,1) (1,0) (1,1).
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let px = rect.xy + c * rect.zw;
    var o: VsOut;
    o.pos = vec4<f32>(px.x / u.screen.x * 2.0 - 1.0, 1.0 - px.y / u.screen.y * 2.0, 0.0, 1.0);
    o.uv = c * 8.0;
    o.color = color;
    o.glyph = glyph;
    return o;
}

@fragment
fn fs_quad(in: VsOut) -> @location(0) vec4<f32> {
    if in.glyph == 0xFFFFFFFFu {
        return in.color;
    }
    let col = u32(clamp(in.uv.x, 0.0, 7.0));
    let row = u32(clamp(in.uv.y, 0.0, 7.0));
    let byte_i = (in.glyph - 32u) * 8u + row;
    let word_i = byte_i / 4u;
    let word = u.font[word_i / 4u][word_i % 4u];
    let bits = (word >> ((byte_i % 4u) * 8u)) & 0xFFu;
    if ((bits >> col) & 1u) == 0u {
        discard;
    }
    return in.color;
}
