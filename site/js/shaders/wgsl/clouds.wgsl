// Volumetric clouds ray march (WGSL port of clouds.frag).
@group(1) @binding(0) var t_volume: texture_3d<f32>;
@group(1) @binding(1) var t_src2: texture_2d<f32>;
@group(1) @binding(2) var t_cloudCoverageMap: texture_2d<f32>;
@group(1) @binding(3) var t_cloudDetail: texture_3d<f32>;
@group(1) @binding(4) var t_src0: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const MACRO_SCALE_M: f32 = 5200.0;
const SHAPE_VERTICAL_SCALE_M: f32 = 1500.0;
const DETAIL_SCALE_M: f32 = 380.0;
const MAX_CLOUD_DIST: f32 = 46000.0;
const PHASE_G_FWD: f32 = 0.8;
const PHASE_G_BACK: f32 = -0.3;
const PHASE_W: f32 = 0.75;
const MAX_PRIMARY_STEPS: i32 = 96;
const LIGHT_STEPS: i32 = 6;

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

fn sky_sh_irradiance(n: vec3<f32>) -> vec3<f32> {
  let n4 = vec4<f32>(n, 1.0);
  let x1 = vec3<f32>(dot(u.u_skySh0, n4), dot(u.u_skySh1, n4), dot(u.u_skySh2, n4));
  let vB = n.xyzz * n.yzzx;
  let x2 = vec3<f32>(dot(u.u_skySh3, vB), dot(u.u_skySh4, vB), dot(u.u_skySh5, vB));
  let vC = n.x * n.x - n.y * n.y;
  return max(x1 + x2 + u.u_skySh6.rgb * vC, vec3<f32>(0.0));
}

fn cloud_density(p: vec3<f32>, eye: vec3<f32>, detailed: bool, detailLod: f32) -> f32 {
  let baseM = u.u_cloudLayer.x;
  let topM = u.u_cloudLayer.y;
  let cover = clamp(u.u_cloudLayer.z, 0.0, 1.0);
  if (cover <= 0.0 || topM <= baseM) { return 0.0; }

  let dh = p.xz - eye.xz;
  let r2 = dot(dh, dh);
  let alt = p.y - r2 / 1.2742e7;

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
  let h = (alt - baseM) / effThick;
  if (h <= 0.0 || h >= 1.0) { return 0.0; }

  let drifted = p.xz - u.u_cloudWind.xy * u.u_cloudWind.z;
  let uu = drifted.x / MACRO_SCALE_M;
  let vShape = (alt - baseM) / SHAPE_VERTICAL_SCALE_M;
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
  let billowed = remap_clamped(coverage * grad, (1.0 - shape) * billowStrength, 1.0);
  if (billowed <= 0.0) { return 0.0; }
  if (!detailed || detailLod <= 0.02) { return billowed; }

  let detUvw = vec3<f32>(drifted.x, alt - baseM, drifted.y) / DETAIL_SCALE_M;
  let curl = textureSampleLevel(t_cloudDetail, s_linear_repeat_3d, detUvw * 0.45, 0.0).gba * 2.0 - 1.0;
  let curlAmp = 0.24 * mix(0.30, 1.0, hLocal);
  let erodeNoise = textureSampleLevel(t_cloudDetail, s_linear_repeat_3d, detUvw + curl * curlAmp, 0.0).r;
  let detailMod = mix(erodeNoise, 1.0 - erodeNoise, clamp(hLocal * 1.5, 0.0, 1.0));
  let erodeStrength = (0.52 + 0.28 * smoothstep(0.10, 0.70, hLocal)) * (1.0 - 0.58 * cover) * (1.0 - 0.30 * billowed) * detailLod;
  let eroded = remap_clamped(billowed, detailMod * erodeStrength, 1.0);
  return eroded * mix(smoothstep(0.0, 0.18, eroded), 1.0, overcastFill);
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

fn beer_powder(tau: f32, cosTheta: f32) -> f32 {
  let powder = 1.0 - exp(-2.0 * max(tau, 0.0));
  let fwd = smoothstep(0.15, 0.92, cosTheta);
  return mix(0.35 + 0.65 * powder, 1.0, fwd);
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

fn bayer_offset(slot: i32) -> vec2<i32> {
  if (slot == 0) { return vec2<i32>(0, 0); }
  if (slot == 1) { return vec2<i32>(1, 1); }
  if (slot == 2) { return vec2<i32>(1, 0); }
  return vec2<i32>(0, 1);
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

  let maxSpan = select(32000.0, 11000.0, span.x < 250.0);
  let tEnd = min(span.y, span.x + maxSpan);

  let fc = gl_frag_coord(pos);
  let temporal = u.u_pass.y > 0.5;
  let useChecker = temporal && span.x >= 220.0;
  var prevUv = uv;
  var prevValid = false;
  if (temporal) {
    let tReproj = clamp(span.x + 0.35 * min(tEnd - span.x, 4500.0), 40.0, 36000.0);
    let pReproj = eye + dir * tReproj;
    let prevClip = u.u_reproject * (u.u_viewProj * vec4<f32>(pReproj, 1.0));
    if (prevClip.w > 1e-4) {
      prevUv = ndc_to_wgpu_uv(prevClip.xy / prevClip.w);
      prevValid = all(prevUv >= vec2<f32>(0.0)) && all(prevUv <= vec2<f32>(1.0));
    }
    if (useChecker && prevValid) {
      let slot = i32(floor(u.u_pass.y - 0.5)) & 3;
      let sub = vec2<i32>(i32(fc.x) & 1, i32(fc.y) & 1);
      let marchThisPixel = all(sub == bayer_offset(slot));
      if (!marchThisPixel) {
        return textureSampleLevel(t_src0, s_linear_clamp, prevUv, 0.0);
      }
    }
  }

  let sunDir = normalize(u.u_cloudSun.xyz);
  let sunLux = u.u_cloudSun.w;
  let sunCol = u.u_cloudLight.rgb;
  let skyNits = u.u_cloudLight.w;
  let skyCol = u.u_cloudSky.rgb;

  let sunVis = smoothstep(-0.08, 0.04, sunDir.y);
  let cosTheta = dot(sunDir, dir);
  let ign = fract(52.9829189 * fract(dot(fc, vec2<f32>(0.06711056, 0.00583715))));
  let jitter = fract(ign + u.u_pass.x);

  let thickness = max(topM - baseM, 100.0);
  let baseLightStep = clamp(thickness * 0.048, 25.0, 88.0);
  var lightMults = array<f32, 6>(0.5, 1.1, 2.0, 3.3, 5.2, 8.4);

  var baseDarkScale = mix(0.28, 0.15, cover);
  if (u.u_cloudLayer.w > 2.5) { baseDarkScale *= 0.55; }
  let lowSun = smoothstep(0.32, -0.03, sunDir.y) * sunVis;
  let silverRimPhase = hg(0.89, cosTheta) * smoothstep(0.30, 0.96, cosTheta);

  var skyTopAmb: vec3<f32>;
  var skyBotAmb: vec3<f32>;
  if (u.u_skySh6.w > 0.5) {
    skyTopAmb = sky_sh_irradiance(vec3<f32>(0.0, 1.0, 0.0)) / PI;
    let horizAmb = sky_sh_irradiance(normalize(vec3<f32>(sunDir.x, 0.15, sunDir.z))) / PI;
    let groundAmb = sky_sh_irradiance(vec3<f32>(0.0, -1.0, 0.0)) / PI;
    skyTopAmb = mix(skyTopAmb, horizAmb, 0.22);
    skyBotAmb = mix(groundAmb * 0.85, horizAmb * 0.28, 0.35) * mix(1.0, 0.45, lowSun);
  } else {
    skyTopAmb = mix(vec3<f32>(1.0), skyCol, 0.30) * (skyNits * 1.15);
    skyBotAmb = mix(vec3<f32>(0.70, 0.76, 0.86), skyCol, 0.22) * (skyNits * 0.26 * mix(1.0, 0.45, lowSun));
  }

  let insideCloud = span.x < 220.0;
  var fineMode = insideCloud;
  let initStep = select(clamp(44.0 + span.x * 0.016, 44.0, 160.0), 18.0, insideCloud);
  var t = span.x + jitter * initStep;
  var emptyStreak: i32 = 0;

  var inScatter = vec3<f32>(0.0);
  var T = 1.0;
  var weightedDist = 0.0;
  var weightSum = 0.0;

  for (var i: i32 = 0; i < MAX_PRIMARY_STEPS; i++) {
    if (t >= tEnd || T < 0.015) { break; }

    if (!fineMode) {
      let coarseDt = clamp(42.0 + t * 0.017, 42.0, 240.0);
      let cp = eye + dir * t;
      let coarseRho = cloud_density(cp, eye, false, 0.0);
      if (coarseRho > 1e-4) {
        let enterFine = clamp(18.0 + t * 0.0062, 18.0, 130.0);
        t = max(span.x + jitter * enterFine, t - coarseDt + jitter * enterFine);
        fineMode = true;
        emptyStreak = 0;
        continue;
      }
      t += min(coarseDt, tEnd - t);
      continue;
    }

    let fineDt = select(
      clamp(18.0 + t * 0.0062, 18.0, 130.0),
      clamp(16.0 + t * 0.014, 16.0, 150.0),
      insideCloud
    );
    let stepLen = min(fineDt, tEnd - t);
    let p = eye + dir * (t + 0.5 * stepLen);
    let detailLod = 1.0 - smoothstep(10000.0, 26000.0, t);
    let rho = cloud_density(p, eye, true, detailLod);
    if (rho <= 1e-4) {
      emptyStreak += 1;
      if (!insideCloud && emptyStreak >= 4) { fineMode = false; }
      t += stepLen;
      continue;
    }
    emptyStreak = 0;

    let sigmaT = sigmaScale * rho;
    var tauSun = 0.0;
    var lightDist = 0.0;
    for (var j: i32 = 0; j < LIGHT_STEPS; j++) {
      let stepM = baseLightStep * lightMults[j];
      lightDist += stepM;
      let lp = p + sunDir * (lightDist - 0.5 * stepM);
      if (lp.y > topM + 250.0 || lp.y < baseM - 50.0) { break; }
      let useDet = j < 2 && detailLod > 0.35;
      tauSun += sigmaScale * cloud_density(lp, eye, useDet, detailLod * 0.5) * stepM;
    }

    let dh = p.xz - eye.xz;
    let alt = p.y - dot(dh, dh) / 1.2742e7;
    let h = clamp((alt - baseM) / thickness, 0.0, 1.0);

    let upStep = thickness * 0.24;
    let rhoUp = cloud_density(p + vec3<f32>(0.0, upStep, 0.0), eye, false, 0.0);
    let skyVis = exp(-sigmaScale * rhoUp * upStep * 0.55);

    let ms = multiple_scatter(tauSun, cosTheta);
    let powder = beer_powder(tauSun, cosTheta);
    let lightTerm = ms * powder;
    let silverRim = silverRimPhase * exp(-tauSun * 0.90) * (0.28 + 0.34 * lowSun);

    let direct = sunCol * (sunLux * sunVis * (lightTerm * 3.6 + silverRim * 2.8));
    let topWeight = pow(h, 0.68) * mix(0.32, 1.0, skyVis);
    let skyAmb = mix(skyBotAmb * (baseDarkScale / 0.24) * mix(0.45, 1.0, skyVis), skyTopAmb, topWeight);
    let sunsetTint = mix(sunCol, vec3<f32>(1.0, 0.42, 0.12), 0.55);
    let sunsetUnder = sunsetTint * (sunLux * 0.14 * lowSun * (1.0 - h * 0.78) * exp(-tauSun * 0.38));
    let source = direct + skyAmb + sunsetUnder;

    let stepT = exp(-sigmaT * stepLen);
    let integ = (1.0 - stepT) / max(sigmaT, 1e-6);
    inScatter += T * sigmaT * source * integ;
    weightedDist += (t + 0.5 * stepLen) * (T * (1.0 - stepT));
    weightSum += T * (1.0 - stepT);
    T *= stepT;
    t += stepLen;
  }

  if (T < 0.015) { T = 0.0; }

  if (weightSum > 1e-5) {
    let meanDist = weightedDist / weightSum;
    let aerial = exp(-meanDist / 40000.0);
    let ovHaze = smoothstep(0.76, 1.0, cover) * 0.85;
    let clearHaze = mix(vec3<f32>(0.60, 0.78, 0.96), sunCol * vec3<f32>(1.20, 0.68, 0.36), lowSun * 0.80);
    let horizonHaze = mix(clearHaze, vec3<f32>(0.72, 0.76, 0.82), ovHaze) * (skyNits * mix(0.90, 0.52, lowSun));
    inScatter = mix(horizonHaze * (1.0 - T), inScatter, aerial);
  }

  let fresh = vec4<f32>(inScatter * u_exposure(), T);
  if (temporal && prevValid) {
    let hist = textureSampleLevel(t_src0, s_linear_clamp, prevUv, 0.0);
    let lFresh = dot(max(fresh.rgb, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722));
    let lHist = dot(max(hist.rgb, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722));
    let diff = abs(lFresh - lHist) / max(max(lFresh, lHist), 0.05) + abs(fresh.a - hist.a) * 2.0;
    let blend = mix(0.22, 0.85, clamp(diff * 1.4, 0.0, 1.0));
    return mix(hist, fresh, blend);
  }
  return fresh;
}
