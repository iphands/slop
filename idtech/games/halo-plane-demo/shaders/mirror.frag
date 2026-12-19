#version 450

layout(set = 0, binding = 0) uniform sampler2D reflectionTex;
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColor;

void main() {
    // Sample as rendered. The reflection camera is mirrored (left-handed
    // basis), so its image is already a true reflection; flipping here
    // would undo the mirror and show a copy of the forward view.
    vec4 refl = texture(reflectionTex, vUv);
    vec3 col = refl.rgb * vec3(0.92, 0.99, 1.02);

    // Chrome frame around the glass.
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
