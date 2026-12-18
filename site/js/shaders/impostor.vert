#version 300 es
// Octahedral billboard impostor vertex shader (Program::Impostor, paired with
// impostor.frag). Orients each unit quad [-1, 1]^2 toward the camera, picks
// the matching octahedral atlas cell from the instance-local view direction,
// and forwards instance rotation + view ray + radius so impostor.frag decodes
// object-space normals and 3D depth for full relighting and shadows.
layout(location = 0) in vec3 a_position;
layout(location = 3) in vec2 a_uv;

// Per-instance attributes (divisor = 1, 12 floats / 48 bytes per instance):
layout(location = 5) in vec4 a_instPosScale; // xyz = translation (rel origin), w = uniform scale
layout(location = 6) in vec4 a_instRot;      // xyzw = unit rotation quaternion (qx, qy, qz, qw)
layout(location = 7) in vec4 a_instTint;     // rgba = per-instance linear colour tint

uniform mat4 u_viewProj;
uniform vec4 u_eye;
// x = grid (cells/side), y = local bounding radius, z = has normal/depth atlas (>0.5), w = local center Y offset
uniform vec4 u_impostor;

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_tint;
out vec4 v_instRot;
out vec4 v_viewRadius; // xyz = unit view_dir (center -> eye), w = world radius

vec3 qrot(vec4 q, vec3 v) {
  vec3 t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

vec3 qrot_inv(vec4 q, vec3 v) {
  vec3 u = -q.xyz;
  vec3 t = 2.0 * cross(u, v);
  return v + q.w * t + cross(u, t);
}

// Octahedral map with +Y as pole (matches Impostor::encode_direction).
vec2 oct_encode_yup(vec3 d) {
  vec3 p = vec3(d.x, d.z, d.y);
  float l1 = abs(p.x) + abs(p.y) + abs(p.z);
  if (l1 <= 1e-6) return vec2(0.0);
  vec2 uv = p.xy / l1;
  if (p.z < 0.0) {
    vec2 s = vec2(uv.x < 0.0 ? -1.0 : 1.0, uv.y < 0.0 ? -1.0 : 1.0);
    uv = (1.0 - abs(uv.yx)) * s;
  }
  return uv;
}

void main() {
  vec4 q = normalize(a_instRot);
  vec3 center = a_instPosScale.xyz + qrot(q, vec3(0.0, u_impostor.w * a_instPosScale.w, 0.0));
  float r = a_instPosScale.w * max(u_impostor.y, 0.1);
  vec3 to_eye = u_eye.xyz - center;
  float dist = max(length(to_eye), 1e-4);
  vec3 view_dir = to_eye / dist;

  vec3 up_hint = abs(view_dir.y) > 0.98 ? vec3(0.0, 0.0, 1.0) : vec3(0.0, 1.0, 0.0);
  vec3 right = normalize(cross(up_hint, view_dir));
  vec3 up = cross(view_dir, right);

  vec3 world = center + (right * a_position.x + up * a_position.y) * r;
  v_world = world;
  v_normal = normalize(view_dir * 0.45 + vec3(0.0, 0.85, 0.0));
  v_instRot = q;
  v_viewRadius = vec4(view_dir, r);

  vec3 local_view = normalize(qrot_inv(q, view_dir));
  vec2 oct = oct_encode_yup(local_view);
  float grid = max(u_impostor.x, 1.0);
  vec2 cell = clamp(floor((oct * 0.5 + 0.5) * grid), vec2(0.0), vec2(grid - 1.0));
  v_uv = (cell + a_uv) / grid;
  v_tint = a_instTint;

  gl_Position = u_viewProj * vec4(world, 1.0);
}
