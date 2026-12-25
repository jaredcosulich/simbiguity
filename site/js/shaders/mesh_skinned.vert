#version 300 es
// Skinned mesh vertex shader (Program::PbrSkinned & Program::DepthSkinned).
// Linear blend skinning with four bone influences per vertex driven by
// `u_bones[32]` (M_i = W_i * inv(B_i)). Exact GPU twin of
// `crates/simbiguity-render/src/skinning.rs::skin_vertex_cpu`.
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;
layout(location = 3) in vec2 a_uv;
layout(location = 4) in vec4 a_tangent;
layout(location = 8) in vec2 a_uv2;
layout(location = 9) in vec4 a_joints;
layout(location = 10) in vec4 a_weights;

uniform mat4 u_model;
uniform mat4 u_viewProj;
uniform mat4 u_bones[32];

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_tangent;
out vec4 v_tint;
out vec2 v_uv2;
out vec4 v_wear;

void main() {
  ivec4 j = clamp(ivec4(a_joints + vec4(0.5)), ivec4(0), ivec4(31));
  vec4 w = max(a_weights, vec4(0.0));
  float wSum = w.x + w.y + w.z + w.w;
  w = wSum > 1e-6 ? (w / wSum) : vec4(1.0, 0.0, 0.0, 0.0);

  mat4 skin =
      w.x * u_bones[j.x]
    + w.y * u_bones[j.y]
    + w.z * u_bones[j.z]
    + w.w * u_bones[j.w];

  mat4 modelSkin = u_model * skin;
  vec4 world = modelSkin * vec4(a_position, 1.0);
  v_world = world.xyz;
  mat3 ms3 = mat3(modelSkin);
  v_normal = transpose(inverse(ms3)) * a_normal;
  v_tangent = vec4(ms3 * a_tangent.xyz, a_tangent.w);
  v_uv = a_uv;
  v_tint = vec4(1.0);
  v_uv2 = a_uv2;
  v_wear = vec4(0.0);
  gl_Position = u_viewProj * world;
}
