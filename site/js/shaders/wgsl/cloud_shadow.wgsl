// 2D volumetric cloud shadow map pass (WGSL port of cloud_shadow.frag).
@group(1) @binding(0) var t_volume: texture_3d<f32>;
@group(1) @binding(2) var t_cloudCoverageMap: texture_2d<f32>;

const MACRO_SCALE_M: f32 = 5200.0;
const SHAPE_VERTICAL_SCALE_M: f32 = 1500.0;
const SHADOW_STEPS: i32 = 6;

fn smooth_band(h: f32, lo0: f32, lo1: f32, hi0: f32, hi1: f32) -> f32 {
  return smoothstep(lo0, lo1, h) * (1.0 - smoothstep(hi0, hi1, h));
}

fn height_gradient(kind: f32, h: f32) -> f32 {
  if (h < 0.0 || h > 1.0) { return 0.0; }
  let k = clamp(kind, 0.0, 3.0);
  let g0 = smooth_band(h, 0.0, 0.12, 0.72, 1.0);
  let g1 = smooth_band(h, 0.0, 0.12, 0.58, 1.0);
  let g2 = smooth_band(h, 0.0, 0.10, 0.45, 0.96);
  let tower = smooth_band(h, 0.0, 0.07, 0.80, 1.0);
  let anvil = smooth_band(h, 0.70, 0.82, 0.90, 1.0) * 0.35;
  let g3 = min(tower + anvil, 1.0);
  if (k <= 1.0) { return mix(g0, g1, k); }
  if (k <= 2.0) { return mix(g1, g2, k - 1.0); }
  return mix(g2, g3, k - 2.0);
}

fn remap_clamped(v: f32, inLo: f32, inHi: f32) -> f32 {
  return clamp((v - inLo) / max(inHi - inLo, 1e-4), 0.0, 1.0);
}

fn cloud_density(p: vec3<f32>) -> f32 {
  let baseM = u.u_cloudLayer.x;
  let topM = u.u_cloudLayer.y;
  let cover = clamp(u.u_cloudLayer.z, 0.0, 1.0);
  if (cover <= 0.0 || topM <= baseM) { return 0.0; }
  var mapCov = 1.0;
  var effKind = u.u_cloudLayer.w;
  var heightScale = 1.0;
  if (u.u_cloudCoverage.z > 0.0 && u.u_cloudCoverage.w > 0.0) {
    let covUv = (p.xz - u.u_cloudCoverage.xy) * u.u_cloudCoverage.zw;
    if (covUv.x < 0.0 || covUv.x > 1.0 || covUv.y < 0.0 || covUv.y > 1.0) { return 0.0; }
    let wmap = textureSampleLevel(t_cloudCoverageMap, s_linear_clamp, covUv, 0.0);
    mapCov = wmap.r;
    if (mapCov <= 0.005) { return 0.0; }
    if (wmap.a < 0.9) {
      effKind = wmap.g * 3.0;
      heightScale = 0.5 + 0.5 * wmap.b;
    }
  }
  let effThick = max((topM - baseM) * heightScale, 100.0);
  let h = (p.y - baseM) / effThick;
  if (h <= 0.0 || h >= 1.0) { return 0.0; }
  let drifted = p.xz - u.u_cloudWind.xy * u.u_cloudWind.z;
  let uu = drifted.x / MACRO_SCALE_M;
  let vShape = (p.y - baseM) / SHAPE_VERTICAL_SCALE_M;
  let ww = drifted.y / MACRO_SCALE_M;
  let warpUv = vec2<f32>(uu * 0.31 - ww * 0.19, uu * 0.19 + ww * 0.31);
  let wx = textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(warpUv.x + 0.17, 0.18, warpUv.y + 0.53), 0.0).r - 0.5;
  let wz = textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(warpUv.x + 0.58, 0.72, warpUv.y + 0.26), 0.0).r - 0.5;
  let cuw = vec2<f32>(uu + wx * 0.36, ww + wz * 0.36);
  let covNoise = textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(cuw.x, 0.5, cuw.y), 0.0).r;
  let threshold = 1.0 - cover;
  var coverage = remap_clamped(covNoise, threshold - 0.03 * cover, min(threshold + 0.48, 1.0));
  let overcastFill = smoothstep(0.88, 1.0, cover);
  coverage = mix(coverage, 0.50 + 0.50 * covNoise, overcastFill) * mapCov;
  if (coverage <= 0.0) { return 0.0; }
  let cAvg = (
    covNoise * 2.0 +
    textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(cuw.x + 0.068, 0.5, cuw.y), 0.0).r +
    textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(cuw.x - 0.068, 0.5, cuw.y), 0.0).r +
    textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(cuw.x, 0.5, cuw.y + 0.068), 0.0).r +
    textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(cuw.x, 0.5, cuw.y - 0.068), 0.0).r
  ) / 6.0;
  let coreBroad = remap_clamped(cAvg, threshold - 0.02, min(threshold + 0.44, 1.0)) * mapCov;
  let domeCoupling = select(
    mix(0.96, 0.45, clamp(effKind - 2.0, 0.0, 1.0)),
    mix(0.15, 0.96, clamp(effKind * 0.5, 0.0, 1.0)),
    effKind <= 2.0
  );
  let localTop = mix(1.0, mix(0.14, 1.0, coreBroad), domeCoupling * (1.0 - overcastFill));
  let hLocal = h / max(localTop, 0.05);
  if (hLocal >= 1.0) { return 0.0; }
  let grad = height_gradient(effKind, hLocal);
  if (grad <= 0.0) { return 0.0; }
  let shape = textureSampleLevel(t_volume, s_linear_repeat_3d, vec3<f32>(drifted.x / 2400.0 + 0.13, vShape + 0.07, drifted.y / 2400.0 + 0.29), 0.0).r;
  let billowStrength = mix(0.26, 0.72, smoothstep(0.08, 0.62, hLocal)) * (1.0 - 0.55 * cover);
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
