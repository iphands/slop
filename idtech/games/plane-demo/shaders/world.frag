#version 450

// Push block layout must match world.vert and C++ WorldPush exactly
// (std140): model at offset 128, total 192 bytes.
layout(push_constant) uniform Push {
    mat4 mvp;          // 0
    vec4 clipPlane;    // 64
    float clipEnabled; // 80
    vec3 lightDir;     // 96
    float time;        // 108
    vec3 camPos;       // 112
    float styleFlags;  // 124: 1 = player model, 0.5 = blob shadow (kStyleBlob)
    mat4 model;        // 128
} pc;

layout(location = 0) in vec3 vColor;
layout(location = 1) in vec3 vNormal;
layout(location = 2) in vec3 vWorldPos;
layout(location = 3) in vec2 vUv;

layout(set = 0, binding = 0) uniform sampler2D characterTex;
// Normal atlas (tangent space, roughness in alpha). v1 assets bind a 1x1
// dummy (0.5, 0.5, 1.0), so the perturbation is zero for them.
layout(set = 0, binding = 1) uniform sampler2D characterNormal;

layout(location = 0) out vec4 outColor;

float panelLine(vec2 p) {
    vec2 g = abs(fract(p) - 0.5);
    float d = min(g.x, g.y);
    return smoothstep(0.46, 0.5, d);
}

void main() {
    // Planar-reflection clipping: discard geometry behind the mirror plane.
    if (pc.clipEnabled > 0.5) {
        float d = dot(vWorldPos, pc.clipPlane.xyz) + pc.clipPlane.w;
        if (d <= 0.0) {
            discard;
        }
    }

    // Blob shadow (styleFlags = kStyleBlob, 0.5): deliberate dead zone —
    // no texture, no grid, no lighting. Radial falloff from the disc UV.
    if (abs(pc.styleFlags - 0.5) < 0.25) {
        float r = length(vUv - 0.5) * 2.0;
        float a = smoothstep(1.0, 0.35, r) * 0.75;
        outColor = vec4(vec3(0.0), a);
        return;
    }

    vec3 n = normalize(vNormal);
    // Character (styleFlags = 1): sample the atlas. RGB is albedo, alpha
    // is baked AO (Plan 02 T4/T5). Everything else keeps the flat
    // vertex-colour path.
    vec3 base = vColor;
    float spec = 0.0;
    float visorGlow = 0.0;
    if (pc.styleFlags > 0.5) {
        vec4 t = texture(characterTex, vUv);
        base = t.rgb * t.a;  // RGB albedo, alpha = baked AO
        // Tangent-free normal perturbation (Lengyel): build the tangent
        // frame from screen-space derivatives of world pos + UV. Islands
        // are dilated ~8 px in T3 so derivatives rarely straddle a seam;
        // degenerate determinants keep the flat geometric normal.
        vec2 dudx = dFdx(vUv);
        vec2 dudy = dFdy(vUv);
        vec3 dpdx = dFdx(vWorldPos);
        vec3 dpdy = dFdy(vWorldPos);
        // Solve dpdx = T*dudx.x + B*dudy.x, dpdy = T*dudx.y + B*dudy.y.
        vec3 T = dpdx * dudy.y - dpdy * dudx.y;
        vec3 B = dpdy * dudx.x - dpdx * dudy.x;
        float det = dot(cross(T, B), n);
        if (abs(det) > 1e-8 * max(length(T) * length(B), 1e-12)) {
            vec4 nt = texture(characterNormal, vUv);
            vec3 bump = nt.rgb * 2.0 - 1.0;
            vec3 grad = T * bump.x + B * bump.y;
            // sign(det) flips the gradient when the UV frame is mirrored.
            n = normalize(abs(det) * n + sign(det) * grad);
            // Roughness from the normal atlas alpha drives a small Blinn
            // term, character only. Dummy v1 alpha = 1.0 (matte).
            vec3 viewDir = normalize(pc.camPos - vWorldPos);
            vec3 halfV = normalize(viewDir + normalize(pc.lightDir));
            spec = pow(max(dot(n, halfV), 0.0),
                       mix(8.0, 64.0, 1.0 - nt.a)) * (1.0 - nt.a) * 0.35;
        }
        // Emissive visor: cyan-range test on the LINEAR-decoded albedo
        // (shader domain; sRGB (0.45, 0.98, 1.00) -> ~(0.17, 0.96, 1.0)).
        // Blender spike (T4) confirmed zero non-visor texels in range.
        if (t.g > 0.85 && t.b > 0.90 && t.r < 0.35 && t.g > t.r + 0.4) {
            visorGlow = 1.0;
        }
    }
    float diff = max(dot(n, normalize(pc.lightDir)), 0.0);
    // Hemisphere ambient (sky above, ground below) replaces the old flat
    // 0.38 constant so upward-facing surfaces read brighter than undersides.
    vec3 ambient = mix(vec3(0.10, 0.12, 0.16), vec3(0.38, 0.45, 0.58),
                       0.5 + 0.5 * n.y);
    vec3 col = base * (ambient + 0.62 * diff) + spec;
    col += visorGlow * base * 1.5;

    // Procedural panel / floor grid lines. The player model sets
    // pc.styleFlags to 1 so armor is not painted with crawling grid lines
    // or hazard stripes.
    if (pc.styleFlags < 0.5) {
        vec2 proj;
        if (abs(n.y) > 0.5) {
            proj = vWorldPos.xz;
        } else if (abs(n.x) > 0.5) {
            proj = vWorldPos.zy;
        } else {
            proj = vWorldPos.xy;
        }
        col *= 1.0 - 0.28 * panelLine(proj);
    }

    // Hazard stripes on the floor near the arena edges.
    if (pc.styleFlags < 0.5 && abs(n.y) > 0.5 && vNormal.y > 0.0) {
        float edge = max(abs(vWorldPos.x), abs(vWorldPos.z));
        if (edge > 8.4) {
            float stripe = step(0.5, fract((vWorldPos.x + vWorldPos.z) * 0.8));
            col = mix(col, vec3(0.55, 0.38, 0.05), stripe * 0.45);
        }
    }

    // Distance fog.
    float fog = smoothstep(10.0, 26.0, length(vWorldPos - pc.camPos));
    col = mix(col, vec3(0.02, 0.045, 0.09), fog);

    outColor = vec4(col, 1.0);
}
