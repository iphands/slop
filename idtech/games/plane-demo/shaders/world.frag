#version 450

layout(push_constant) uniform Push {
    mat4 mvp;
    vec4 clipPlane;
    float clipEnabled;
    vec3 lightDir;
    float time;
    vec3 camPos;
    float styleFlags;
} pc;

layout(location = 0) in vec3 vColor;
layout(location = 1) in vec3 vNormal;
layout(location = 2) in vec3 vWorldPos;
layout(location = 3) in vec2 vUv;

layout(set = 0, binding = 0) uniform sampler2D characterTex;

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

    vec3 n = normalize(vNormal);
    float diff = max(dot(n, normalize(pc.lightDir)), 0.0);
    // Hemisphere ambient (sky above, ground below) replaces the old flat
    // 0.38 constant so upward-facing surfaces read brighter than undersides.
    vec3 ambient = mix(vec3(0.10, 0.12, 0.16), vec3(0.38, 0.45, 0.58),
                       0.5 + 0.5 * n.y);
    // Character (styleFlags = 1): sample the atlas. RGB is albedo, alpha
    // is baked AO (Plan 02 T4/T5). Everything else keeps the flat
    // vertex-colour path.
    vec3 base = vColor;
    if (pc.styleFlags > 0.5) {
        vec4 t = texture(characterTex, vUv);
        base = t.rgb * t.a;
    }
    vec3 col = base * (ambient + 0.62 * diff);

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
