#version 300 es
// An additive halo: strongest at the centre of the sphere as seen from the
// camera, fading to nothing at its silhouette.
precision highp float;

uniform vec4 u_color;
uniform vec4 u_eye;
uniform float u_emissive;

in vec3 v_world;
in vec3 v_normal;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
// A GI scene target's surface and indirect images (pipeline.rs): adds
// nothing (zero alpha under any blend).
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

void main() {
  vec3 n = normalize(v_normal);
  vec3 v = normalize(u_eye.xyz - v_world);
  float facing = max(dot(n, v), 0.0);
  float halo = pow(facing, 3.0) * u_emissive;
  vec4 color = vec4(u_color.rgb * halo, halo);
  o_color = color;
  o_emissive = vec4(u_color.rgb * halo, 1.0);
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
