#version 300 es
// Shared vertex shader for the unlit, lit, glow and PBR programs.
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;
// Texture coordinate and tangent (xyz + bitangent sign in w). Meshes
// without them read constant defaults: uv (0, 0), tangent +x.
layout(location = 3) in vec2 a_uv;
layout(location = 4) in vec4 a_tangent;
// Second, non-overlapping lightmap UV coordinate (default (-1, -1) when absent).
layout(location = 8) in vec2 a_uv2;
// Normalized RGBA8 per-vertex lived-in wear: R=dust, G=worn, B=smudge, A=tint (default 0).
layout(location = 9) in vec4 a_wear;

uniform mat4 u_model;
uniform mat4 u_viewProj;

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_tangent;
out vec4 v_tint;
out vec2 v_uv2;
out vec4 v_wear;

void main() {
  vec4 world = u_model * vec4(a_position, 1.0);
  v_world = world.xyz;
  // Inverse-transpose keeps normals perpendicular under non-uniform scale.
  v_normal = transpose(inverse(mat3(u_model))) * a_normal;
  // A tangent lies in the surface, so it transforms like a position.
  v_tangent = vec4(mat3(u_model) * a_tangent.xyz, a_tangent.w);
  v_uv = a_uv;
  v_tint = vec4(1.0);
  v_uv2 = a_uv2;
  v_wear = a_wear;
  gl_Position = u_viewProj * world;
}
