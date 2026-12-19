#version 450

layout(push_constant) uniform Push {
    mat4 mvp;
    mat4 reflViewProj;
} pc;

layout(location = 0) in vec3 inPos;
layout(location = 1) in vec2 inUv;

layout(location = 0) out vec2 vUv;
layout(location = 2) out vec3 vWorldPos;

void main() {
    vUv = inUv;
    vWorldPos = inPos;
    gl_Position = pc.mvp * vec4(inPos, 1.0);
}
