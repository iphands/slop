#version 450

layout(push_constant) uniform Push {
    mat4 proj;
    vec3 offset;
    float recoil;
    float flipX;
    float flash;
} pc;

layout(location = 0) in vec3 vColor;
layout(location = 0) out vec4 outColor;

void main() {
    vec3 col = vColor * (1.0 + pc.flash * 1.6);
    outColor = vec4(col, 1.0);
}
