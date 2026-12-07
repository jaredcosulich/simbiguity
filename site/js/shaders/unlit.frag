#version 300 es
// Flat colour, no lighting.
precision highp float;

uniform vec4 u_color;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
// A GI scene target's surface and indirect images (pipeline.rs): nothing
// to reflect, no indirect light.
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

void main() {
  o_color = u_color;
  o_emissive = vec4(0.0, 0.0, 0.0, 0.0);
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
