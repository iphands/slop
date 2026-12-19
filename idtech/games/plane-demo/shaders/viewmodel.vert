#version 450

layout(push_constant) uniform Push {
    mat4 proj;
    vec3 offset;
    float recoil;
    float flipX;
    float flash;
} pc;

layout(location = 0) in vec3 inPos;
layout(location = 1) in vec3 inColor;

layout(location = 0) out vec3 vColor;

void main() {
    vec3 p = inPos;
    p.x *= pc.flipX;
    p += pc.offset;
    p.y += pc.recoil;
    gl_Position = pc.proj * vec4(p, 1.0);
    vColor = inColor;
}
