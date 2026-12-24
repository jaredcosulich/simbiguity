// Instanced wind-bent grass vertex shader (WGSL port of grass.vert).
@group(1) @binding(9) var t_grassBendMap: texture_2d<f32>;

struct VsIn {
  @location(0) a_position: vec3<f32>,
  @location(1) a_normal: vec3<f32>,
  @location(3) a_uv: vec2<f32>,
  @location(4) a_tangent: vec4<f32>,
  @location(5) a_instPosScale: vec4<f32>,
  @location(6) a_instRot: vec4<f32>,
  @location(7) a_instTint: vec4<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(3) v_tangent: vec4<f32>,
  @location(4) v_tint: vec4<f32>,
};

fn qrot(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
  let t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
  let q = normalize(in.a_instRot);
  var h = in.a_instPosScale.w;
  if (u.u_grassParams.z > u.u_grassParams.y + 0.01) {
    let dist = length(in.a_instPosScale.xyz - u.u_eye.xyz);
    let fade = 1.0 - smoothstep(u.u_grassParams.y, u.u_grassParams.z, dist);
    h *= max(fade, 0.0);
  }
  let t = clamp(in.a_position.y, 0.0, 1.0);

  let gridUv = clamp((in.a_instPosScale.xz - u.u_grassBounds.xy) * u.u_grassBounds.zw, vec2<f32>(0.0), vec2<f32>(1.0));
  let bendTex = textureSampleLevel(t_grassBendMap, s_linear_clamp, gridUv, 0.0);
  let tileBend = ((bendTex.rg * 255.0 - 128.0) / 127.0) * u.u_grassParams.x;
  let gust = bendTex.b;

  // Display-only per-clump stiffness and phase jitter from the root position so
  // neighbouring clumps inside one bend tile sway naturally rather than in lockstep.
  // Uses a transcendental-free IGN hash (matching grass.wgsl) for cross-GPU parity.
  let h1 = fract(52.9829189 * fract(dot(in.a_instPosScale.xz, vec2<f32>(0.06711056, 0.00583715))));
  let h2 = fract(52.9829189 * fract(dot(in.a_instPosScale.xz + vec2<f32>(17.0, 31.0), vec2<f32>(0.06711056, 0.00583715))));
  let stiffness = 0.78 + 0.44 * h1;
  let phaseAngle = (h2 - 0.5) * 0.28;
  let cp = cos(phaseAngle);
  let sp = sin(phaseAngle);
  let bend = vec2<f32>(tileBend.x * cp - tileBend.y * sp, tileBend.x * sp + tileBend.y * cp) * stiffness;

  // Width-compensated distance thinning: surviving distant clumps carry 1/keep
  // (clamped to <= 3) in a_instTint.a. Expand each blade ribbon along its own
  // width tangent so projected ground cover stays steady without stretching
  // clump spread or blade arch lean.
  let widthScale = clamp(in.a_instTint.a, 1.0, 3.0);
  let bladeTaper = max(1.0 - pow(t, 3.4), 0.0);
  let bladeExpand = in.a_tangent.xz * ((in.a_uv.x - 0.5) * 0.082 * bladeTaper * (widthScale - 1.0));
  let bladePos = in.a_position + vec3<f32>(bladeExpand.x, 0.0, bladeExpand.y);

  let bendMag = length(bend);
  let droop = min(0.55, 0.42 * bendMag * bendMag);
  let local = qrot(q, bladePos * h);
  let disp = vec3<f32>(bend.x * t * t * h, -droop * t * t * h, bend.y * t * t * h);
  let world = in.a_instPosScale.xyz + local + disp;

  let n0 = normalize(qrot(q, in.a_normal));
  let bendTilt = vec3<f32>(-bend.x, 0.0, -bend.y) * (0.65 * t);
  let n = normalize(mix(n0, vec3<f32>(0.0, 1.0, 0.0), 0.58) + bendTilt);

  let waveHighlight = 1.0 + 0.35 * gust * t;

  var out: VsOut;
  out.v_world = world;
  out.v_normal = n;
  out.v_tangent = vec4<f32>(normalize(qrot(q, in.a_tangent.xyz)), in.a_tangent.w);
  out.v_uv = vec2<f32>(in.a_uv.x, t);
  out.v_tint = vec4<f32>(in.a_instTint.rgb * waveHighlight, 1.0);
  out.pos = gl_clip_to_wgpu(u.u_viewProj * vec4<f32>(world, 1.0));
  return out;
}
