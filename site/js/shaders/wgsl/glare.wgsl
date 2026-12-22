// Quarter-resolution lens glare pass (WGSL port of glare.frag / lens_glare.rs).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(3) var t_src3: texture_2d<f32>;

const GLARE_TAU: f32 = 6.28318530718;
const GLARE_MAX_RAYS: i32 = 21;
const GLARE_FIXED_TAPS: i32 = 6;
const GLARE_MAX_TAPS: i32 = 48;
const GLARE_STARBURST_WEIGHT: f32 = 0.75;
const GLARE_GHOST_WEIGHT: f32 = 0.25;

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let halo = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
  let blades = i32(u.u_cameraGlare.x + 0.5);
  let share = clamp(u.u_cameraGlare.w, 0.0, 1.0);
  if (blades <= 0 || share <= 0.0) {
    return vec4<f32>(halo, 1.0);
  }

  let rawSpikes = select(blades * 2, blades, (blades % 2) == 0);
  let rays = min(rawSpikes, GLARE_MAX_RAYS);
  let steps = clamp((GLARE_MAX_TAPS - GLARE_FIXED_TAPS) / max(rays, 1), 1, 6);

  let spikeLenPx = max(u.u_cameraGlare.z, 0.0);
  let wCenter = 0.12 + 0.78 * (1.0 - clamp(spikeLenPx / 40.0, 0.0, 1.0));
  let stepQuarterPx = (spikeLenPx * 0.65) / f32(steps);

  let center = textureSampleLevel(t_src3, s_linear_clamp, uv, 0.0).rgb;
  var spikeAcc = vec3<f32>(0.0);
  var spikeWSum = 0.0;
  for (var k: i32 = 0; k < GLARE_MAX_RAYS; k++) {
    if (k >= rays) { break; }
    let angle = u.u_cameraGlare.y + f32(k) * (GLARE_TAU / f32(rays));
    let dir = vec2<f32>(cos(angle), -sin(angle));
    for (var m: i32 = 1; m <= 6; m++) {
      if (m > steps) { break; }
      let t = f32(m) / f32(steps);
      let w = 1.0 / (1.0 + 4.0 * t * t);
      let suv = clamp(uv + dir * (stepQuarterPx * f32(m)) * u.u_pass.zw, vec2<f32>(0.0), vec2<f32>(1.0));
      spikeAcc += textureSampleLevel(t_src3, s_linear_clamp, suv, 0.0).rgb * w;
      spikeWSum += w;
    }
  }
  let star = wCenter * center + (1.0 - wCenter) * (spikeAcc / max(spikeWSum, 1e-6));

  let ghostScales = array<f32, 4>(1.0, 0.5, 0.25, -0.5);
  let ghostWeights = array<f32, 4>(0.35, 0.30, 0.20, 0.15);
  let ghostTints = array<vec3<f32>, 4>(
    vec3<f32>(0.82, 1.08, 1.10),
    vec3<f32>(1.12, 0.96, 0.92),
    vec3<f32>(0.88, 1.14, 0.98),
    vec3<f32>(1.02, 0.90, 1.08),
  );
  var ghostAcc = vec3<f32>(0.0);
  for (var i: i32 = 0; i < 4; i++) {
    let s = ghostScales[i];
    let guv = vec2<f32>(0.5) + s * (vec2<f32>(0.5) - uv);
    let g = textureSampleLevel(t_src1, s_linear_clamp, clamp(guv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
    ghostAcc += ghostWeights[i] * (s * s) * ghostTints[i] * g;
  }

  let glareCol = GLARE_STARBURST_WEIGHT * star + GLARE_GHOST_WEIGHT * ghostAcc;
  return vec4<f32>(mix(halo, glareCol, share), 1.0);
}
