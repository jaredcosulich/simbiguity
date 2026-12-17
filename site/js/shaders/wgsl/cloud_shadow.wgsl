// 2D volumetric cloud shadow map pass (WGSL port of cloud_shadow.frag).
@group(1) @binding(0) var t_volume: texture_3d<f32>;
@group(1) @binding(2) var t_cloudCoverageMap: texture_2d<f32>;

const MACRO_SCALE_M: f32 = 3200.0;
const SHADOW_STEPS: i32 = 6;

fn smooth_band(h: f32, lo0: f32, lo1: f32, hi0: f32, hi1: f32) -> f32 {
  return smoothstep(lo0, lo1, h) * (1.0 - smoothstep(hi0, hi1, h));
}

fn height_gradient(kind: f32, h: f32) -> f32 {
  if (h < 0.0 || h > 1.0) { return 0.0; }
  if (kind < 0.5) { return smooth_band(h, 0.0, 0.12, 0.72, 1.0); }
  if (kind < 1.5) { return smooth_band(h, 0.0, 0.12, 0.58, 1.0); }
  if (kind < 2.5) { return smooth_band(h, 0.0, 0.10, 0.45, 0.96); }
  let tower = smooth_band(h, 0.0, 0.07, 0.80, 1.0);
  let anvil = smooth_band(h, 0.70, 0.82, 0.90, 1.0) * 0.35;
  return min(tower + anvil, 1.0);
}

fn remap_clamped(v: f32, inLo: f32, inHi: f32) -> f32 {
  return clamp((v - inLo) / max(inHi - inLo, 1e-4), 0.0, 1.0);
}

fn cloud_density(p: vec3<f32>) -> f32 {
  let baseM = u.u_cloudLayer.x;
  let topM = u.u_cloudLayer.y;
  let cover = clamp(u.u_cloudLayer.z, 0.0, 1.0);
  if (cover <= 0.0 || topM <= baseM) { return 0.0; }
  let h = (p.y - baseM) / (topM - baseM);
  if (h <= 0.0 || h >= 1.0) { return 0.0; }
  let grad = height_gradient(u.u_cloudLayer.w, h);
  if (grad <= 0.0) { return 0.0; }
  var mapCov = 1.0;
  if (u.u_cloudCoverage.z > 0.0 && u.u_cloudCoverage.w > 0.0) {
    let covUv = (p.xz - u.u_cloudCoverage.xy) * u.u_cloudCoverage.zw;
    if (covUv.x < 0.0 || covUv.x > 1.0 || covUv.y < 0.0 || covUv.y > 1.0) { return 0.0; }
    mapCov = textureSampleLevel(t_cloudCoverageMap, s_linear_clamp, covUv, 0.0).r;
    if (mapCov <= 0.005) { return 0.0; }
  }
  let drifted = p.xz - u.u_cloudWind.xy * u.u_cloudWind.z;
  let uu = drifted.x / MACRO_SCALE_M;
  let vv = h * 0.45;
  let ww = drifted.y / MACRO_SCALE_M;
  let covNoise = textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(uu, 0.5, ww), 0.0).r;
  let threshold = 1.0 - cover;
  let coverage = remap_clamped(covNoise, threshold - 0.02 * cover, min(threshold + 0.30, 1.0)) * mapCov;
  if (coverage <= 0.0) { return 0.0; }
  let shape = textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(uu * 1.6 + 0.13, vv, ww * 1.6 + 0.29), 0.0).r;
  let billowStrength = 0.28 * (1.0 - 0.65 * cover);
  return remap_clamped(coverage * grad, (1.0 - shape) * billowStrength, 1.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let span = 1.0 / max(u.u_cloudShadow.z, 1e-6);
  let worldXZ = u.u_cloudShadow.xy + (uv - 0.5) * span;

  let baseM = u.u_cloudLayer.x;
  let topM = u.u_cloudLayer.y;
  let sigmaScale = u.u_cloudWind.w;
  var sun = normalize(u.u_cloudSun.xyz);
  if (sun.y < 0.2) { sun = normalize(vec3<f32>(sun.x, 0.2, sun.z)); }

  let t0 = baseM / sun.y;
  let t1 = topM / sun.y;
  let dt = (t1 - t0) / f32(SHADOW_STEPS);
  let origin = vec3<f32>(worldXZ.x, 0.0, worldXZ.y);

  var tau = 0.0;
  for (var i: i32 = 0; i < SHADOW_STEPS; i++) {
    let p = origin + sun * (t0 + (f32(i) + 0.5) * dt);
    tau += sigmaScale * cloud_density(p) * dt;
  }
  let trans = mix(0.12, 1.0, exp(-tau));
  return vec4<f32>(trans, trans, trans, 1.0);
}
