#version 300 es
// Self-lit particles: a bright core fading toward the rim (drawn additively).
precision highp float;

uniform vec4 u_color;
uniform vec4 u_eye;
uniform float u_emissive;

in vec3 v_normal;
in vec3 v_world;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
// A GI scene target's surface and indirect images (pipeline.rs): adds
// nothing (zero alpha under any blend).
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

void main() {
  vec3 n = normalize(v_normal);
  vec3 v = normalize(u_eye.xyz - v_world);
  float core = 0.35 + 0.65 * pow(max(dot(n, v), 0.0), 1.5);
  vec4 color = vec4(u_color.rgb * core * u_emissive, 1.0);
  o_color = color;
  o_emissive = color;
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
