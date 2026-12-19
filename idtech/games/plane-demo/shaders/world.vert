#version 450

layout(push_constant) uniform Push {
    mat4 mvp;
    vec4 clipPlane;   // xyz = normal, w = constant (n . p + w > 0 is visible)
    float clipEnabled;
    vec3 lightDir;
    float time;
    vec3 camPos;
    float styleFlags;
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
    vNormal = inNormal;
    vWorldPos = inPos;
    vUv = inUv;
    gl_Position = pc.mvp * vec4(inPos, 1.0);
}
