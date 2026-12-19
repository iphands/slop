#version 450

layout(push_constant) uniform Push {
    mat4 mvp;
    mat4 reflViewProj;
} pc;

layout(set = 0, binding = 0) uniform sampler2D reflectionTex;
layout(location = 0) in vec2 vUv;
layout(location = 2) in vec3 vWorldPos;
layout(location = 0) out vec4 outColor;

void main() {
    // Projective planar reflection: the ray from the virtual eye through
    // this mirror fragment is the mirror image of the player's incident
    // ray, so the reflected content at this fragment is exactly what the
    // reflection render produced at this fragment's projection through
    // the reflection viewProj. Corner UVs would squeeze the whole
    // reflection FOV into the glass and look like a copy of the forward
    // view; the homography below is correct at any viewing angle.
    vec4 cp = pc.reflViewProj * vec4(vWorldPos, 1.0);
    if (cp.w <= 1e-4) {
        discard;
    }
    vec2 uv = cp.xy / cp.w * 0.5 + 0.5;
    vec4 refl = texture(reflectionTex, uv);
    vec3 col = refl.rgb * vec3(0.92, 0.99, 1.02);

    // Chrome frame around the glass (quad-local, not part of the image).
    float edge = min(min(vUv.x, 1.0 - vUv.x), min(vUv.y, 1.0 - vUv.y));
    if (edge < 0.045) {
        float frame = 0.45 + 0.35 * sin(vUv.x * 40.0 + vUv.y * 25.0);
        col = vec3(frame, frame * 1.05, frame * 1.15);
    }

    // Diagonal sheen.
    float sheen = smoothstep(0.02, 0.0, abs(vUv.x + vUv.y - 0.7)) * 0.10;
    col += vec3(sheen);

    outColor = vec4(col, 1.0);
}
