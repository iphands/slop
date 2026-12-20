#version 450

// Push block layout must match world.frag and C++ WorldPush exactly
// (std140): model at offset 128, total 192 bytes.
layout(push_constant) uniform Push {
    mat4 mvp;         // 0
    vec4 clipPlane;   // 64: xyz = normal, w = constant (n . p + w > 0 is visible)
    float clipEnabled;  // 80
    vec3 lightDir;    // 96
    float time;       // 108
    vec3 camPos;      // 112
    float styleFlags; // 124: 1 = player model, 0.5 = blob shadow (kStyleBlob)
    mat4 model;       // 128
} pc;

layout(location = 0) in vec3 inPos;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec3 inColor;
layout(location = 3) in vec2 inUv;

layout(location = 0) out vec3 vColor;
layout(location = 1) out vec3 vNormal;
layout(location = 2) out vec3 vWorldPos;
layout(location = 3) out vec2 vUv;

void main() {
    vColor = inColor;
    // World-space position/normal so clip plane, fog and the Blinn view
    // vector are space-consistent for model-transformed draws. Models are
    // rotation + uniform scale only, so mat3(model) + normalize is exact.
    vWorldPos = (pc.model * vec4(inPos, 1.0)).xyz;
    vNormal = normalize(mat3(pc.model) * inNormal);
    vUv = inUv;
    gl_Position = pc.mvp * vec4(inPos, 1.0);
}
