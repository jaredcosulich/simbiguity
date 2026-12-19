#version 300 es
// Instanced shadow-map pass (Program::InstancedDepth, paired with depth.frag):
// per-instance translation, unit quaternion rotation and uniform scale
// (Command::DrawInstancedTransforms, INSTANCE_TRANSFORM_STRIDE = 12 floats).
layout(location = 0) in vec3 a_position;
layout(location = 3) in vec2 a_uv;

// Per-instance attributes (divisor = 1, 12 floats / 48 bytes per instance):
layout(location = 5) in vec4 a_instPosScale; // xyz = translation, w = uniform scale
layout(location = 6) in vec4 a_instRot;      // xyzw = unit rotation quaternion (qx, qy, qz, qw)

uniform mat4 u_viewProj;

out vec3 v_world;
out vec2 v_uv;

vec3 qrot(vec4 q, vec3 v) {
  vec3 t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

void main() {
  vec4 q = normalize(a_instRot);
  vec3 world = qrot(q, a_position * a_instPosScale.w) + a_instPosScale.xyz;
  v_world = world;
  v_uv = a_uv;
  gl_Position = u_viewProj * vec4(world, 1.0);
}
