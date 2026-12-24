#version 300 es
// Instanced wind-bent grass vertex shader (Program::Grass, paired with grass.frag).
// Rust computes the per-tile damped-oscillator bend state (crates/simbiguity-plants/src/grass.rs)
// and uploads it as an RGBA8 texture (`u_grassBendMap`: R = bend_x, G = bend_z,
// B = gust_intensity). This shader bends each blade by its tile's value and
// smoothly fades blade height across the far distance-thinning band (`u_grassParams.yz`).
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;
layout(location = 3) in vec2 a_uv;
layout(location = 4) in vec4 a_tangent;

// Per-instance attributes (divisor = 1, 12 floats / 48 bytes per instance):
layout(location = 5) in vec4 a_instPosScale; // xyz = blade root (rel origin), w = height scale
layout(location = 6) in vec4 a_instRot;      // xyzw = yaw quaternion (qx, qy, qz, qw)
layout(location = 7) in vec4 a_instTint;     // rgba = per-blade linear colour tint

uniform mat4 u_viewProj;
uniform vec4 u_eye;
uniform vec4 u_grassBounds; // xy = grid min xz (rel origin), zw = inv_span_x, inv_span_z
uniform vec4 u_grassParams; // x = max_bend, y = thin_start_m, z = thin_end_m, w = reserved
uniform sampler2D u_grassBendMap;

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_tangent;
out vec4 v_tint;

vec3 qrot(vec4 q, vec3 v) {
  vec3 t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

void main() {
  vec4 q = normalize(a_instRot);
  float h = a_instPosScale.w;
  if (u_grassParams.z > u_grassParams.y + 0.01) {
    float dist = length(a_instPosScale.xyz - u_eye.xyz);
    float fade = 1.0 - smoothstep(u_grassParams.y, u_grassParams.z, dist);
    h *= max(fade, 0.0);
  }
  // Normalized height along blade: 0 at root, 1 at tip.
  float t = clamp(a_position.y, 0.0, 1.0);

  // Sample per-tile bend state uploaded by Rust (128 encodes exact zero bend).
  vec2 gridUv = clamp((a_instPosScale.xz - u_grassBounds.xy) * u_grassBounds.zw, 0.0, 1.0);
  vec4 bendTex = texture(u_grassBendMap, gridUv);
  vec2 tileBend = ((bendTex.rg * 255.0 - 128.0) / 127.0) * u_grassParams.x;
  float gust = bendTex.b;

  // Display-only per-clump stiffness and phase jitter from the root position so
  // neighbouring clumps inside one bend tile sway naturally rather than in lockstep.
  // Uses a transcendental-free IGN hash (matching grass.frag) for cross-GPU parity.
  float h1 = fract(52.9829189 * fract(dot(a_instPosScale.xz, vec2(0.06711056, 0.00583715))));
  float h2 = fract(52.9829189 * fract(dot(a_instPosScale.xz + vec2(17.0, 31.0), vec2(0.06711056, 0.00583715))));
  float stiffness = 0.78 + 0.44 * h1;
  float phaseAngle = (h2 - 0.5) * 0.28;
  float cp = cos(phaseAngle);
  float sp = sin(phaseAngle);
  vec2 bend = vec2(tileBend.x * cp - tileBend.y * sp, tileBend.x * sp + tileBend.y * cp) * stiffness;

  // Width-compensated distance thinning: surviving distant clumps carry 1/keep
  // (clamped to <= 3) in a_instTint.a. Expand each blade ribbon along its own
  // width tangent so projected ground cover stays steady without stretching
  // clump spread or blade arch lean.
  float widthScale = clamp(a_instTint.a, 1.0, 3.0);
  float bladeTaper = max(1.0 - pow(t, 3.4), 0.0);
  vec2 bladeExpand = a_tangent.xz * ((a_uv.x - 0.5) * 0.082 * bladeTaper * (widthScale - 1.0));
  vec3 bladePos = a_position + vec3(bladeExpand.x, 0.0, bladeExpand.y);

  // Quadratic cantilever bend profile: root stays anchored, tip leans
  // smoothly in the bend direction while conserving approximate arc length.
  float bendMag = length(bend);
  float droop = min(0.55, 0.42 * bendMag * bendMag);
  vec3 local = qrot(q, bladePos * h);
  vec3 disp = vec3(bend.x * t * t * h, -droop * t * t * h, bend.y * t * t * h);
  vec3 world = a_instPosScale.xyz + local + disp;

  // Blend blade normal upward and tilt with wind bend so the meadow reads as
  // sunlit grass while travelling gust crests shimmer clearly.
  vec3 n0 = normalize(qrot(q, a_normal));
  vec3 bendTilt = vec3(-bend.x, 0.0, -bend.y) * (0.65 * t);
  vec3 n = normalize(mix(n0, vec3(0.0, 1.0, 0.0), 0.58) + bendTilt);

  float waveHighlight = 1.0 + 0.35 * gust * t;

  v_world = world;
  v_normal = n;
  v_tangent = vec4(normalize(qrot(q, a_tangent.xyz)), a_tangent.w);
  v_uv = vec2(a_uv.x, t);
  v_tint = vec4(a_instTint.rgb * waveHighlight, 1.0);
  gl_Position = u_viewProj * vec4(world, 1.0);
}
