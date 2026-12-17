// Volumetric clouds ray march (WGSL port of clouds.frag).
@group(1) @binding(0) var t_volume: texture_3d<f32>;
@group(1) @binding(1) var t_src2: texture_2d<f32>;
@group(1) @binding(2) var t_cloudCoverageMap: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const MACRO_SCALE_M: f32 = 3200.0;
const DETAIL_FREQ: f32 = 3.5;
const MAX_CLOUD_DIST: f32 = 42000.0;
const PHASE_G_FWD: f32 = 0.8;
const PHASE_G_BACK: f32 = -0.3;
const PHASE_W: f32 = 0.75;
const PRIMARY_STEPS: i32 = 20;
const LIGHT_STEPS: i32 = 3;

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

fn cloud_density(p: vec3<f32>, eye: vec3<f32>, detailed: bool) -> f32 {
  let baseM = u.u_cloudLayer.x;
  let topM = u.u_cloudLayer.y;
  let cover = clamp(u.u_cloudLayer.z, 0.0, 1.0);
  if (cover <= 0.0 || topM <= baseM) { return 0.0; }

  let dh = p.xz - eye.xz;
  let r2 = dot(dh, dh);
  let alt = p.y - r2 / 1.2742e7;
  let h = (alt - baseM) / (topM - baseM);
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
  let billowed = remap_clamped(coverage * grad, (1.0 - shape) * billowStrength, 1.0);
  if (billowed <= 0.0) { return 0.0; }
  if (!detailed) { return billowed; }

  let uvw = vec3<f32>(uu, vv, ww);
  let detail = textureSampleLevel(t_volume, s_linear_repeat_3d, uvw * DETAIL_FREQ + vec3<f32>(0.17, 0.31, 0.53), 0.0).r;
  let erodeStrength = 0.18 * (1.0 - 0.75 * cover);
  return remap_clamped(billowed, detail * erodeStrength, 1.0);
}

fn hg(g: f32, c: f32) -> f32 {
  let g2 = g * g;
  let d = 1.0 + g2 - 2.0 * g * clamp(c, -1.0, 1.0);
  return (1.0 - g2) / (4.0 * PI * d * sqrt(max(d, 1e-12)));
}

fn phase_two_lobe(c: f32, gFwd: f32, gBack: f32) -> f32 {
  return PHASE_W * hg(gFwd, c) + (1.0 - PHASE_W) * hg(gBack, c);
}

fn multiple_scatter(tau: f32, cosTheta: f32) -> f32 {
  var sum = 0.0;
  var amp = 1.0;
  var ext = 1.0;
  var ecc = 1.0;
  for (var n: i32 = 0; n < 4; n++) {
    sum += amp * exp(-tau * ext) * phase_two_lobe(cosTheta, PHASE_G_FWD * ecc, PHASE_G_BACK * ecc);
    amp *= 0.5;
    ext *= 0.5;
    ecc *= 0.5;
  }
  return sum;
}

fn intersect_slab(eye: vec3<f32>, dir: vec3<f32>, baseM: f32, topM: f32, maxDist: f32) -> vec2<f32> {
  if (abs(dir.y) < 1e-5) {
    if (eye.y >= baseM && eye.y <= topM) { return vec2<f32>(0.0, maxDist); }
    return vec2<f32>(1.0, 0.0);
  }
  let ta = (baseM - eye.y) / dir.y;
  let tb = (topM - eye.y) / dir.y;
  return vec2<f32>(max(min(ta, tb), 0.0), min(max(ta, tb), maxDist));
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
  let eye = u.u_eye.xyz;
  let ndc = wgpu_uv_to_ndc(uv);

  let farW = u.u_invViewProj * vec4<f32>(ndc, 1.0, 1.0);
  let dir = normalize(farW.xyz / farW.w - eye);

  var maxDist = MAX_CLOUD_DIST;
  if (depth < 1.0) {
    let hitW = u.u_invViewProj * vec4<f32>(ndc, depth * 2.0 - 1.0, 1.0);
    maxDist = min(length(hitW.xyz / hitW.w - eye), MAX_CLOUD_DIST);
  }

  let baseM = u.u_cloudLayer.x;
  let topM = u.u_cloudLayer.y;
  let cover = clamp(u.u_cloudLayer.z, 0.0, 1.0);
  let sigmaScale = u.u_cloudWind.w;
  if (cover <= 0.0 || sigmaScale <= 0.0) {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
  }

  let span = intersect_slab(eye, dir, baseM, topM + 250.0, maxDist);
  if (span.y <= span.x) {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
  }

  let sunDir = normalize(u.u_cloudSun.xyz);
  let sunLux = u.u_cloudSun.w;
  let sunCol = u.u_cloudLight.rgb;
  let skyNits = u.u_cloudLight.w;
  let skyCol = u.u_cloudSky.rgb;

  let sunVis = smoothstep(-0.08, 0.04, sunDir.y);
  let cosTheta = dot(sunDir, dir);
  let fc = gl_frag_coord(pos);
  let ign = fract(52.9829189 * fract(dot(fc, vec2<f32>(0.06711056, 0.00583715))));
  let jitter = fract(ign + u.u_pass.x);

  let maxSpan = select(28000.0, 10000.0, span.x < 200.0);
  let tEnd = min(span.y, span.x + maxSpan);
  let dt = (tEnd - span.x) / f32(PRIMARY_STEPS);
  let thickness = max(topM - baseM, 100.0);
  let lightStep = max(thickness * 0.26, 60.0);

  var inScatter = vec3<f32>(0.0);
  var T = 1.0;
  var weightedDist = 0.0;
  var weightSum = 0.0;

  for (var i: i32 = 0; i < PRIMARY_STEPS; i++) {
    if (T < 0.01) { break; }
    let t = span.x + (f32(i) + jitter) * dt;
    let p = eye + dir * t;
    let rho = cloud_density(p, eye, true);
    if (rho <= 1e-4) { continue; }

    let sigmaT = sigmaScale * rho;
    var tauSun = 0.0;
    for (var j: i32 = 0; j < LIGHT_STEPS; j++) {
      let lt = (f32(j) + 0.5) * lightStep;
      let lp = p + sunDir * lt;
      if (lp.y > topM + 250.0 || lp.y < baseM - 50.0) { break; }
      tauSun += sigmaScale * cloud_density(lp, eye, false) * lightStep;
    }

    let ms = multiple_scatter(tauSun, cosTheta);
    let powder = 1.0 - 0.32 * exp(-2.0 * tauSun);
    let lightTerm = ms * mix(1.0, powder, 0.55);

    let dh = p.xz - eye.xz;
    let alt = p.y - dot(dh, dh) / 1.2742e7;
    let h = clamp((alt - baseM) / thickness, 0.0, 1.0);

    let direct = sunCol * (sunLux * sunVis * lightTerm * 3.4);
    var baseDark = mix(0.28, 0.14, cover);
    if (u.u_cloudLayer.w > 2.5) { baseDark *= 0.60; }
    let skyAmb = mix(vec3<f32>(baseDark), vec3<f32>(1.15), pow(h, 0.72)) * mix(vec3<f32>(1.0), skyCol, 0.30) * skyNits;
    let lowSun = smoothstep(0.28, -0.02, sunDir.y) * sunVis;
    let sunsetUnder = sunCol * (sunLux * 0.085 * lowSun * (1.0 - h) * exp(-tauSun * 0.20));
    let source = direct + skyAmb + sunsetUnder;

    let stepT = exp(-sigmaT * dt);
    let integ = (1.0 - stepT) / max(sigmaT, 1e-6);
    inScatter += T * sigmaT * source * integ;
    weightedDist += t * (T * (1.0 - stepT));
    weightSum += T * (1.0 - stepT);
    T *= stepT;
  }

  if (weightSum > 1e-5) {
    let meanDist = weightedDist / weightSum;
    let aerial = exp(-meanDist / 32000.0);
    let horizonHaze = mix(skyCol, vec3<f32>(0.85, 0.90, 0.97), 0.55) * skyNits * (1.0 - 0.55 * cover);
    inScatter = mix(horizonHaze * (1.0 - T), inScatter, aerial);
  }
  return vec4<f32>(inScatter * u_exposure(), T);
}
