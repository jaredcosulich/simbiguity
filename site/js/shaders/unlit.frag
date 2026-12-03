#version 300 es
// Flat colour, no lighting.
precision highp float;

uniform vec4 u_color;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;

void main() {
  o_color = u_color;
  o_emissive = vec4(0.0, 0.0, 0.0, 0.0);
}
