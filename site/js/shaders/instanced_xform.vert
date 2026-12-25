#version 300 es
// Full-transform instanced PBR vertex shader (Program::InstancedXform, paired
// with pbr.frag): per-instance translation, unit quaternion rotation, uniform
// scale and linear RGB colour tint (Command::DrawInstancedTransforms).
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;
layout(location = 3) in vec2 a_uv;
layout(location = 4) in vec4 a_tangent;

// Per-instance attributes (divisor = 1, 12 floats / 48 bytes per instance):
layout(location = 5) in vec4 a_instPosScale; // xyz = translation (rel origin), w = uniform scale
layout(location = 6) in vec4 a_instRot;      // xyzw = unit rotation quaternion (qx, qy, qz, qw)
layout(location = 7) in vec4 a_instTint;     // rgba = per-instance linear colour tint

uniform mat4 u_viewProj;

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_tangent;
out vec4 v_tint;
out vec2 v_uv2;
out vec4 v_wear;

vec3 qrot(vec4 q, vec3 v) {
  vec3 t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

void main() {
  vec4 q = normalize(a_instRot);
  vec3 world = qrot(q, a_position * a_instPosScale.w) + a_instPosScale.xyz;
  v_world = world;
  v_normal = normalize(qrot(q, a_normal));
  v_tangent = vec4(normalize(qrot(q, a_tangent.xyz)), a_tangent.w);
  v_uv = a_uv;
  v_tint = a_instTint;
  v_uv2 = vec2(-1.0);
  v_wear = vec4(0.0);
  gl_Position = u_viewProj * vec4(world, 1.0);
}
