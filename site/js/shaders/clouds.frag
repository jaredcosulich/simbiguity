#version 300 es
// Volumetric clouds (Program::Clouds): half-resolution temporally reprojected
// ray march between [base_m, top_m], porting crates/simbiguity-render/src/clouds.rs.
//
// Combines a tileable 128³ Perlin-Worley base shape volume (u_volume) with a
// tileable 32³ high-frequency Worley erosion + divergence-free 3D curl volume
// (u_cloudDetail), shaped by optional 2D weather coverage + cloud-type maps
// (u_cloudCoverageMap). Evaluates Schneider-Vos vertical profiles, Beer-powder
// relief, Wrenninge 4-octave multiple scattering, dual-lobe Henyey-Greenstein
// silver linings, and prefiltered SH sky ambient (u_skySh0..6). Uses 2x2
// checkerboard temporal reprojection, adaptive step sizing, coarse empty-space
// skipping, and early transmittance exit.
precision highp float;
precision highp sampler3D;

const float PI = 3.14159265358979;
const float MACRO_SCALE_M = 5200.0;
const float SHAPE_VERTICAL_SCALE_M = 1500.0;
const float DETAIL_SCALE_M = 380.0;
const float MAX_CLOUD_DIST = 46000.0;
const float PHASE_G_FWD = 0.8;
const float PHASE_G_BACK = -0.3;
const float PHASE_W = 0.75;
const int MAX_PRIMARY_STEPS = 96;
const int LIGHT_STEPS = 6;

uniform sampler3D u_volume;           // 128^3 tileable Perlin-Worley base shape
uniform sampler3D u_cloudDetail;      // 32^3 RGBA8: R=Worley erosion, GBA=3D curl noise
uniform sampler2D u_src0;             // previous frame's half-res cloud history
uniform sampler2D u_src2;             // full-res scene depth
uniform sampler2D u_cloudCoverageMap; // optional 2D world weather map (coverage + cloud type)
uniform mat4 u_viewProj;
uniform mat4 u_invViewProj;
uniform mat4 u_reproject;             // current clip -> previous clip
uniform vec4 u_eye;
uniform float u_exposure;
uniform vec4 u_pass;                  // x: temporal jitter phase, y: checker mode (0=full, 1..4=2x2 slot), zw: 1 / half size
uniform vec4 u_cloudLayer;            // base_m, top_m, cover, kind (0..3)
uniform vec4 u_cloudWind;             // wind_x, wind_z, time_s, extinction
uniform vec4 u_cloudSun;              // sun_dir.xyz, sun_lux
uniform vec4 u_cloudLight;            // sun_color.rgb, sky_nits
uniform vec4 u_cloudSky;              // sky_color.rgb, shadow_extent_m
uniform vec4 u_cloudCoverage;         // xmin, zmin, inv_dx, inv_dz (z <= 0 = off)
uniform vec4 u_skySh0;
uniform vec4 u_skySh1;
uniform vec4 u_skySh2;
uniform vec4 u_skySh3;
uniform vec4 u_skySh4;
uniform vec4 u_skySh5;
uniform vec4 u_skySh6;                // xyz c22, w active (>0.5)

out vec4 o_color;

float smooth_band(float h, float lo0, float lo1, float hi0, float hi1) {
  return smoothstep(lo0, lo1, h) * (1.0 - smoothstep(hi0, hi1, h));
}

// clouds.rs `height_gradient_continuous`: smoothly interpolates Stratus(0) ->
// Stratocumulus(1) -> Cumulus(2) -> Cumulonimbus(3), exact at integers.
float height_gradient(float kind, float h) {
  if (h < 0.0 || h > 1.0) return 0.0;
  float k = clamp(kind, 0.0, 3.0);
  float g0 = smooth_band(h, 0.0, 0.12, 0.72, 1.0);
  float g1 = smooth_band(h, 0.0, 0.12, 0.58, 1.0);
  float g2 = smooth_band(h, 0.0, 0.10, 0.45, 0.96);
  float tower = smooth_band(h, 0.0, 0.07, 0.80, 1.0);
  float anvil = smooth_band(h, 0.70, 0.82, 0.90, 1.0) * 0.35;
  float g3 = min(tower + anvil, 1.0);
  if (k <= 1.0) return mix(g0, g1, k);
  if (k <= 2.0) return mix(g1, g2, k - 1.0);
  return mix(g2, g3, k - 2.0);
}

float remap_clamped(float v, float inLo, float inHi) {
  return clamp((v - inLo) / max(inHi - inLo, 1e-4), 0.0, 1.0);
}

// ibl.rs `Sh9::pack_uniforms`: cosine-convolved prefiltered sky irradiance E(n) (lux).
vec3 sky_sh_irradiance(vec3 n) {
  vec4 n4 = vec4(n, 1.0);
  vec3 x1 = vec3(dot(u_skySh0, n4), dot(u_skySh1, n4), dot(u_skySh2, n4));
  vec4 vB = n.xyzz * n.yzzx;
  vec3 x2 = vec3(dot(u_skySh3, vB), dot(u_skySh4, vB), dot(u_skySh5, vB));
  float vC = n.x * n.x - n.y * n.y;
  return max(x1 + x2 + u_skySh6.rgb * vC, vec3(0.0));
}

// Two-level density: 128^3 base Perlin-Worley shape + 32^3 curl-distorted Worley
// erosion, modulated by optional 2D weather coverage + cloud-type map.
float cloud_density(vec3 p, vec3 eye, bool detailed, float detailLod) {
  float baseM = u_cloudLayer.x;
  float topM = u_cloudLayer.y;
  float cover = clamp(u_cloudLayer.z, 0.0, 1.0);
  if (cover <= 0.0 || topM <= baseM) return 0.0;

  // Earth curvature drop so distant cloud banks settle smoothly toward the horizon.
  vec2 dh = p.xz - eye.xz;
  float r2 = dot(dh, dh);
  float alt = p.y - r2 / 1.2742e7;

  float mapCov = 1.0;
  float effKind = u_cloudLayer.w;
  float heightScale = 1.0;
  if (u_cloudCoverage.z > 0.0 && u_cloudCoverage.w > 0.0) {
    vec2 covUv = (p.xz - u_cloudCoverage.xy) * u_cloudCoverage.zw;
    if (covUv.x < 0.0 || covUv.x > 1.0 || covUv.y < 0.0 || covUv.y > 1.0) return 0.0;
    vec4 wmap = texture(u_cloudCoverageMap, covUv);
    mapCov = wmap.r;
    if (mapCov <= 0.005) return 0.0;
    if (wmap.a < 0.9) {
      effKind = wmap.g * 3.0;
      heightScale = 0.5 + 0.5 * wmap.b;
    }
  }

  float effThick = max((topM - baseM) * heightScale, 100.0);
  float h = (alt - baseM) / effThick;
  if (h <= 0.0 || h >= 1.0) return 0.0;

  vec2 drifted = p.xz - u_cloudWind.xy * u_cloudWind.z;
  float u = drifted.x / MACRO_SCALE_M;
  float vShape = (alt - baseM) / SHAPE_VERTICAL_SCALE_M;
  float w = drifted.y / MACRO_SCALE_M;

  // Low-frequency rotated domain warp eliminates horizon grid repetition while
  // preserving the slice-equalised uniform coverage distribution.
  vec2 warpUv = vec2(u * 0.31 - w * 0.19, u * 0.19 + w * 0.31);
  float wx = texture(u_volume, vec3(warpUv.x + 0.17, 0.18, warpUv.y + 0.53)).r - 0.5;
  float wz = texture(u_volume, vec3(warpUv.x + 0.58, 0.72, warpUv.y + 0.26)).r - 0.5;
  vec2 cuw = vec2(u + wx * 0.36, w + wz * 0.36);
  float covNoise = texture(u_volume, vec3(cuw.x, 0.5, cuw.y)).r;

  float threshold = 1.0 - cover;
  float coverage = remap_clamped(covNoise, threshold - 0.03 * cover, min(threshold + 0.48, 1.0));
  // Full overcast decks stay continuous without punching spurious gaps.
  float overcastFill = smoothstep(0.88, 1.0, cover);
  coverage = mix(coverage, 0.50 + 0.50 * covNoise, overcastFill) * mapCov;
  if (coverage <= 0.0) return 0.0;

  // Physical updraft-width dome coupling: smooth local footprint (~350 m radius)
  // ensures only broad cloud cores build tall towers while narrow wisps stay as
  // low flat cumulus humilis puffs (preventing isolated narrow stalagmites).
  float cAvg = (
    covNoise * 2.0 +
    texture(u_volume, vec3(cuw.x + 0.068, 0.5, cuw.y)).r +
    texture(u_volume, vec3(cuw.x - 0.068, 0.5, cuw.y)).r +
    texture(u_volume, vec3(cuw.x, 0.5, cuw.y + 0.068)).r +
    texture(u_volume, vec3(cuw.x, 0.5, cuw.y - 0.068)).r
  ) / 6.0;
  float coreBroad = remap_clamped(cAvg, threshold - 0.02, min(threshold + 0.44, 1.0)) * mapCov;
  float domeCoupling = effKind <= 2.0
    ? mix(0.15, 0.96, clamp(effKind * 0.5, 0.0, 1.0))
    : mix(0.96, 0.45, clamp(effKind - 2.0, 0.0, 1.0));
  float localTop = mix(1.0, mix(0.14, 1.0, coreBroad), domeCoupling * (1.0 - overcastFill));
  float hLocal = h / max(localTop, 0.05);
  if (hLocal >= 1.0) return 0.0;

  float grad = height_gradient(effKind, hLocal);
  if (grad <= 0.0) return 0.0;

  float shape = texture(u_volume, vec3(drifted.x / 2400.0 + 0.13, vShape + 0.07, drifted.y / 2400.0 + 0.29)).r;
  float billowStrength = mix(0.26, 0.72, smoothstep(0.08, 0.62, hLocal)) * (1.0 - 0.55 * cover);
  float billowed = remap_clamped(coverage * grad, (1.0 - shape) * billowStrength, 1.0);
  if (billowed <= 0.0) return 0.0;

  if (!detailed || detailLod <= 0.02) return billowed;

  // High-frequency 32^3 Worley erosion distorted by divergence-free 3D curl noise.
  vec3 detUvw = vec3(drifted.x, alt - baseM, drifted.y) / DETAIL_SCALE_M;
  vec3 curl = texture(u_cloudDetail, detUvw * 0.45).gba * 2.0 - 1.0;
  float curlAmp = 0.24 * mix(0.30, 1.0, hLocal);
  float erodeNoise = texture(u_cloudDetail, detUvw + curl * curlAmp).r;
  // Wispy filaments near cloud base, crisp inverted-Worley cauliflower tufts aloft.
  float detailMod = mix(erodeNoise, 1.0 - erodeNoise, clamp(hLocal * 1.5, 0.0, 1.0));
  float erodeStrength = (0.52 + 0.28 * smoothstep(0.10, 0.70, hLocal)) * (1.0 - 0.58 * cover) * (1.0 - 0.30 * billowed) * detailLod;
  float eroded = remap_clamped(billowed, detailMod * erodeStrength, 1.0);
  // Soft wispy outer boundary catches translucent silver linings without hard shells.
  return eroded * mix(smoothstep(0.0, 0.18, eroded), 1.0, overcastFill);
}

// media.rs `henyey_greenstein`.
float hg(float g, float c) {
  float g2 = g * g;
  float d = 1.0 + g2 - 2.0 * g * clamp(c, -1.0, 1.0);
  return (1.0 - g2) / (4.0 * PI * d * sqrt(max(d, 1e-12)));
}

// clouds.rs `phase_two_lobe`.
float phase_two_lobe(float c, float gFwd, float gBack) {
  return PHASE_W * hg(gFwd, c) + (1.0 - PHASE_W) * hg(gBack, c);
}

// clouds.rs `multiple_scatter_octaves` (Wrenninge 2013, 4 octaves).
float multiple_scatter(float tau, float cosTheta) {
  float sum = 0.0;
  float amp = 1.0;
  float ext = 1.0;
  float ecc = 1.0;
  for (int n = 0; n < 4; n++) {
    sum += amp * exp(-tau * ext) * phase_two_lobe(cosTheta, PHASE_G_FWD * ecc, PHASE_G_BACK * ecc);
    amp *= 0.5;
    ext *= 0.5;
    ecc *= 0.5;
  }
  return sum;
}

// clouds.rs `beer_powder`: crisp inner turret relief away from the sun,
// relaxed into blazing silver linings in forward scattering.
float beer_powder(float tau, float cosTheta) {
  float powder = 1.0 - exp(-2.0 * max(tau, 0.0));
  float fwd = smoothstep(0.15, 0.92, cosTheta);
  return mix(0.35 + 0.65 * powder, 1.0, fwd);
}

vec2 intersect_slab(vec3 eye, vec3 dir, float baseM, float topM, float maxDist) {
  if (abs(dir.y) < 1e-5) {
    if (eye.y >= baseM && eye.y <= topM) return vec2(0.0, maxDist);
    return vec2(1.0, 0.0);
  }
  float ta = (baseM - eye.y) / dir.y;
  float tb = (topM - eye.y) / dir.y;
  float tEnter = max(min(ta, tb), 0.0);
  float tExit = min(max(ta, tb), maxDist);
  return vec2(tEnter, tExit);
}

// 2x2 Bayer checkerboard offset for subpixel slot 0..3.
ivec2 bayer_offset(int slot) {
  if (slot == 0) return ivec2(0, 0);
  if (slot == 1) return ivec2(1, 1);
  if (slot == 2) return ivec2(1, 0);
  return ivec2(0, 1);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  float depth = texture(u_src2, uv).r;
  vec3 eye = u_eye.xyz;

  vec4 farW = u_invViewProj * vec4(uv * 2.0 - 1.0, 1.0, 1.0);
  vec3 dir = normalize(farW.xyz / farW.w - eye);

  float maxDist = MAX_CLOUD_DIST;
  if (depth < 1.0) {
    vec4 hitW = u_invViewProj * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
    maxDist = min(length(hitW.xyz / hitW.w - eye), MAX_CLOUD_DIST);
  }

  float baseM = u_cloudLayer.x;
  float topM = u_cloudLayer.y;
  float cover = clamp(u_cloudLayer.z, 0.0, 1.0);
  float sigmaScale = u_cloudWind.w;
  if (cover <= 0.0 || sigmaScale <= 0.0) {
    o_color = vec4(0.0, 0.0, 0.0, 1.0);
    return;
  }

  // Allow slightly wider vertical band to account for Earth curvature drop.
  vec2 span = intersect_slab(eye, dir, baseM, topM + 250.0, maxDist);
  if (span.y <= span.x) {
    o_color = vec4(0.0, 0.0, 0.0, 1.0);
    return;
  }

  float maxSpan = span.x < 250.0 ? 11000.0 : 32000.0;
  float tEnd = min(span.y, span.x + maxSpan);

  // Temporal reprojection with 2x2 checkerboard updates (u_pass.y = 1..4).
  // Disable pixel-skipping when inside/near cloud (span.x < 220m) so close
  // billowing fog stays silky smooth with zero 2x2 stipple.
  bool temporal = u_pass.y > 0.5;
  bool useChecker = temporal && span.x >= 220.0;
  vec2 prevUv = uv;
  bool prevValid = false;
  if (temporal) {
    float tReproj = clamp(span.x + 0.35 * min(tEnd - span.x, 4500.0), 40.0, 36000.0);
    vec3 pReproj = eye + dir * tReproj;
    vec4 prevClip = u_reproject * (u_viewProj * vec4(pReproj, 1.0));
    if (prevClip.w > 1e-4) {
      prevUv = prevClip.xy / prevClip.w * 0.5 + 0.5;
      prevValid = all(greaterThanEqual(prevUv, vec2(0.0))) && all(lessThanEqual(prevUv, vec2(1.0)));
    }
    if (useChecker && prevValid) {
      int slot = int(floor(u_pass.y - 0.5)) & 3;
      ivec2 sub = ivec2(gl_FragCoord.xy) & 1;
      bool marchThisPixel = all(equal(sub, bayer_offset(slot)));
      if (!marchThisPixel) {
        o_color = texture(u_src0, prevUv);
        return;
      }
    }
  }

  vec3 sunDir = normalize(u_cloudSun.xyz);
  float sunLux = u_cloudSun.w;
  vec3 sunCol = u_cloudLight.rgb;
  float skyNits = u_cloudLight.w;
  vec3 skyCol = u_cloudSky.rgb;

  // Sunset / low-sun grazing light still hits elevated cloud bases near horizon.
  float sunVis = smoothstep(-0.08, 0.04, sunDir.y);
  float cosTheta = dot(sunDir, dir);

  // Interleaved gradient noise + Halton temporal start jitter.
  float ign = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
  float jitter = fract(ign + u_pass.x);

  float thickness = max(topM - baseM, 100.0);
  float baseLightStep = clamp(thickness * 0.048, 25.0, 88.0);
  float lightMults[LIGHT_STEPS];
  lightMults[0] = 0.5;
  lightMults[1] = 1.1;
  lightMults[2] = 2.0;
  lightMults[3] = 3.3;
  lightMults[4] = 5.2;
  lightMults[5] = 8.4;

  float baseDarkScale = mix(0.28, 0.15, cover);
  if (u_cloudLayer.w > 2.5) baseDarkScale *= 0.55;
  float lowSun = smoothstep(0.32, -0.03, sunDir.y) * sunVis;
  float silverRimPhase = hg(0.89, cosTheta) * smoothstep(0.30, 0.96, cosTheta);

  // Prefiltered sky ambient from SkyIbl SH (top sky, horizon fill, ground bounce).
  vec3 skyTopAmb;
  vec3 skyBotAmb;
  if (u_skySh6.w > 0.5) {
    skyTopAmb = sky_sh_irradiance(vec3(0.0, 1.0, 0.0)) / PI;
    vec3 horizAmb = sky_sh_irradiance(normalize(vec3(sunDir.x, 0.15, sunDir.z))) / PI;
    vec3 groundAmb = sky_sh_irradiance(vec3(0.0, -1.0, 0.0)) / PI;
    skyTopAmb = mix(skyTopAmb, horizAmb, 0.22);
    skyBotAmb = mix(groundAmb * 0.85, horizAmb * 0.28, 0.35) * mix(1.0, 0.45, lowSun);
  } else {
    skyTopAmb = mix(vec3(1.0), skyCol, 0.30) * (skyNits * 1.15);
    skyBotAmb = mix(vec3(0.70, 0.76, 0.86), skyCol, 0.22) * (skyNits * 0.26 * mix(1.0, 0.45, lowSun));
  }

  // Distance-proportional adaptive stepping with coarse empty-space skip and
  // early transmittance exit: small steps near camera/inside cloud eliminate
  // step-shell banding and IGN stipple while covering the full horizon.
  bool insideCloud = span.x < 220.0;
  bool fineMode = insideCloud;
  float initStep = insideCloud ? 18.0 : clamp(44.0 + span.x * 0.016, 44.0, 160.0);
  float t = span.x + jitter * initStep;
  int emptyStreak = 0;

  vec3 inScatter = vec3(0.0);
  float T = 1.0;
  float weightedDist = 0.0;
  float weightSum = 0.0;

  for (int i = 0; i < MAX_PRIMARY_STEPS; i++) {
    if (t >= tEnd || T < 0.015) break;

    if (!fineMode) {
      float coarseDt = clamp(42.0 + t * 0.017, 42.0, 240.0);
      vec3 cp = eye + dir * t;
      float coarseRho = cloud_density(cp, eye, false, 0.0);
      if (coarseRho > 1e-4) {
        float enterFine = clamp(18.0 + t * 0.0062, 18.0, 130.0);
        // Preserve sub-step jitter even when stepping back to slab entry so
        // near cloud walls never exhibit concentric step-shell ringing.
        t = max(span.x + jitter * enterFine, t - coarseDt + jitter * enterFine);
        fineMode = true;
        emptyStreak = 0;
        continue;
      }
      t += min(coarseDt, tEnd - t);
      continue;
    }

    float fineDt = insideCloud
      ? clamp(16.0 + t * 0.014, 16.0, 150.0)
      : clamp(18.0 + t * 0.0062, 18.0, 130.0);
    float stepLen = min(fineDt, tEnd - t);
    vec3 p = eye + dir * (t + 0.5 * stepLen);
    float detailLod = 1.0 - smoothstep(10000.0, 26000.0, t);
    float rho = cloud_density(p, eye, true, detailLod);
    if (rho <= 1e-4) {
      emptyStreak += 1;
      if (!insideCloud && emptyStreak >= 4) fineMode = false;
      t += stepLen;
      continue;
    }
    emptyStreak = 0;

    float sigmaT = sigmaScale * rho;

    // 6-step exponentially spaced light march toward the sun: near steps carve
    // crisp billowing self-shadows; far steps darken deep bases and storm cores.
    float tauSun = 0.0;
    float lightDist = 0.0;
    for (int j = 0; j < LIGHT_STEPS; j++) {
      float stepM = baseLightStep * lightMults[j];
      lightDist += stepM;
      vec3 lp = p + sunDir * (lightDist - 0.5 * stepM);
      if (lp.y > topM + 250.0 || lp.y < baseM - 50.0) break;
      bool useDet = j < 2 && detailLod > 0.35;
      tauSun += sigmaScale * cloud_density(lp, eye, useDet, detailLod * 0.5) * stepM;
    }

    // Height inside the cloud layer for vertical sky-ambient occlusion.
    vec2 dh = p.xz - eye.xz;
    float alt = p.y - dot(dh, dh) / 1.2742e7;
    float h = clamp((alt - baseM) / thickness, 0.0, 1.0);

    // Quick upward sky-occlusion check so thick undersides stay brooding and real.
    float upStep = thickness * 0.24;
    float rhoUp = cloud_density(p + vec3(0.0, upStep, 0.0), eye, false, 0.0);
    float skyVis = exp(-sigmaScale * rhoUp * upStep * 0.55);

    float ms = multiple_scatter(tauSun, cosTheta);
    float powder = beer_powder(tauSun, cosTheta);
    float lightTerm = ms * powder;
    // Blazing forward-scattered silver lining around thin backlit cloud rims.
    float silverRim = silverRimPhase * exp(-tauSun * 0.90) * (0.28 + 0.34 * lowSun);

    vec3 direct = sunCol * (sunLux * sunVis * (lightTerm * 3.6 + silverRim * 2.8));

    // Prefiltered sky dome light on tops + occluded dark bases + warm ground bounce.
    float topWeight = pow(h, 0.68) * mix(0.32, 1.0, skyVis);
    vec3 skyAmb = mix(skyBotAmb * (baseDarkScale / 0.24) * mix(0.45, 1.0, skyVis), skyTopAmb, topWeight);

    // Vivid sunset orange-gold illumination on sun-grazed undersides and flanks.
    vec3 sunsetTint = mix(sunCol, vec3(1.0, 0.42, 0.12), 0.55);
    vec3 sunsetUnder = sunsetTint * (sunLux * 0.14 * lowSun * (1.0 - h * 0.78) * exp(-tauSun * 0.38));

    vec3 source = direct + skyAmb + sunsetUnder;

    float stepT = exp(-sigmaT * stepLen);
    float integ = (1.0 - stepT) / max(sigmaT, 1e-6);
    vec3 contrib = T * sigmaT * source * integ;
    inScatter += contrib;
    weightedDist += (t + 0.5 * stepLen) * (T * (1.0 - stepT));
    weightSum += T * (1.0 - stepT);
    T *= stepT;
    t += stepLen;
  }

  if (T < 0.015) T = 0.0;

  // Aerial perspective: dissolve distant horizon cloud banks smoothly into sky haze.
  if (weightSum > 1e-5) {
    float meanDist = weightedDist / weightSum;
    float aerial = exp(-meanDist / 40000.0);
    float ovHaze = smoothstep(0.76, 1.0, cover) * 0.85;
    vec3 clearHaze = mix(vec3(0.60, 0.78, 0.96), sunCol * vec3(1.20, 0.68, 0.36), lowSun * 0.80);
    vec3 horizonHaze = mix(clearHaze, vec3(0.72, 0.76, 0.82), ovHaze) * (skyNits * mix(0.90, 0.52, lowSun));
    inScatter = mix(horizonHaze * (1.0 - T), inScatter, aerial);
  }

  vec4 fresh = vec4(inScatter * u_exposure, T);
  if (temporal && prevValid) {
    vec4 hist = texture(u_src0, prevUv);
    float lFresh = dot(max(fresh.rgb, vec3(0.0)), vec3(0.2126, 0.7152, 0.0722));
    float lHist = dot(max(hist.rgb, vec3(0.0)), vec3(0.2126, 0.7152, 0.0722));
    float diff = abs(lFresh - lHist) / max(max(lFresh, lHist), 0.05) + abs(fresh.a - hist.a) * 2.0;
    float blend = mix(0.22, 0.85, clamp(diff * 1.4, 0.0, 1.0));
    o_color = mix(hist, fresh, blend);
  } else {
    o_color = fresh;
  }
}
