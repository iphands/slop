#version 450

layout(set = 0, binding = 0) uniform sampler2D fontTex;
layout(location = 0) in vec2 vUv;
layout(location = 1) in vec4 vColor;
layout(location = 2) in float vTextured;
layout(location = 0) out vec4 outColor;

void main() {
    if (vTextured > 0.5) {
        vec4 glyph = texture(fontTex, vUv);
        if (glyph.a < 0.5) {
            discard;
        }
        outColor = vColor;
    } else {
        outColor = vColor;
    }
}
