#version 300 es
// Volumetric clouds (Program::Clouds): quarter-resolution ray march between
// [base_m, top_m], porting crates/simbiguity-render/src/clouds.rs.
//
// Reads the tileable 3D Perlin-Worley volume (u_volume) and scene depth
// (u_src2), evaluates Schneider-Vos vertical profiles, two-lobe Henyey-Greenstein
// phase (strong forward silver lining), and Wrenninge 4-octave multiple
// scattering. Writes exposed in-scattered light (rgb) and transmittance (a).
precision highp float;
precision highp sampler3D;

const float PI = 3.14159265358979;
const float MACRO_SCALE_M = 3200.0;
const float DETAIL_FREQ = 3.5;
const float MAX_CLOUD_DIST = 42000.0;
const float PHASE_G_FWD = 0.8;
const float PHASE_G_BACK = -0.3;
const float PHASE_W = 0.75;
const int PRIMARY_STEPS = 20;
const int LIGHT_STEPS = 3;

uniform sampler3D u_volume;
uniform sampler2D u_src2;       // full-res scene depth
uniform sampler2D u_cloudCoverageMap; // optional 2D world coverage map (PROJECTOR_UNIT)
uniform mat4 u_invViewProj;
uniform vec4 u_eye;
uniform float u_exposure;
uniform vec4 u_pass;            // x: temporal jitter phase, zw: 1 / quarter size
uniform vec4 u_cloudLayer;      // base_m, top_m, cover, kind (0..3)
uniform vec4 u_cloudWind;       // wind_x, wind_z, time_s, extinction
uniform vec4 u_cloudSun;        // sun_dir.xyz, sun_lux
uniform vec4 u_cloudLight;      // sun_color.rgb, sky_nits
uniform vec4 u_cloudSky;        // sky_color.rgb, shadow_extent_m
uniform vec4 u_cloudCoverage;   // xmin, zmin, inv_dx, inv_dz (z <= 0 = off)

out vec4 o_color;

float smooth_band(float h, float lo0, float lo1, float hi0, float hi1) {
  return smoothstep(lo0, lo1, h) * (1.0 - smoothstep(hi0, hi1, h));
}

// clouds.rs `CloudType::height_gradient`.
float height_gradient(float kind, float h) {
  if (h < 0.0 || h > 1.0) return 0.0;
  if (kind < 0.5) {
    // Stratus: flat sheet
    return smooth_band(h, 0.0, 0.12, 0.72, 1.0);
  } else if (kind < 1.5) {
    // Stratocumulus: lumpy deck
    return smooth_band(h, 0.0, 0.12, 0.58, 1.0);
  } else if (kind < 2.5) {
    // Cumulus: crisp flat LCL base, rounded convective dome
    return smooth_band(h, 0.0, 0.10, 0.45, 0.96);
  } else {
    // Cumulonimbus: towering storm column + upper anvil spread
    float tower = smooth_band(h, 0.0, 0.07, 0.80, 1.0);
    float anvil = smooth_band(h, 0.70, 0.82, 0.90, 1.0) * 0.35;
    return min(tower + anvil, 1.0);
  }
}

float remap_clamped(float v, float inLo, float inHi) {
  return clamp((v - inLo) / max(inHi - inLo, 1e-4), 0.0, 1.0);
}

// clouds.rs `CloudLayer::density_at` (macro only when `detailed == false`).
float cloud_density(vec3 p, vec3 eye, bool detailed) {
  float baseM = u_cloudLayer.x;
  float topM = u_cloudLayer.y;
  float cover = clamp(u_cloudLayer.z, 0.0, 1.0);
  if (cover <= 0.0 || topM <= baseM) return 0.0;

  // Gentle Earth curvature drop at long horizontal distances so distant clouds
  // settle toward the horizon naturally.
  vec2 dh = p.xz - eye.xz;
  float r2 = dot(dh, dh);
  float alt = p.y - r2 / 1.2742e7;
  float h = (alt - baseM) / (topM - baseM);
  if (h <= 0.0 || h >= 1.0) return 0.0;

  float grad = height_gradient(u_cloudLayer.w, h);
  if (grad <= 0.0) return 0.0;

  float mapCov = 1.0;
  if (u_cloudCoverage.z > 0.0 && u_cloudCoverage.w > 0.0) {
    vec2 covUv = (p.xz - u_cloudCoverage.xy) * u_cloudCoverage.zw;
    if (covUv.x < 0.0 || covUv.x > 1.0 || covUv.y < 0.0 || covUv.y > 1.0) return 0.0;
    mapCov = texture(u_cloudCoverageMap, covUv).r;
    if (mapCov <= 0.005) return 0.0;
  }

  vec2 drifted = p.xz - u_cloudWind.xy * u_cloudWind.z;
  float u = drifted.x / MACRO_SCALE_M;
  float v = h * 0.45;
  float w = drifted.y / MACRO_SCALE_M;

  // Horizontal 2D cloud-coverage mask matching clouds.rs `density_at`.
  float covNoise = texture(u_volume, vec3(u, 0.5, w)).r;
  float threshold = 1.0 - cover;
  float coverage = remap_clamped(covNoise, threshold - 0.02 * cover, min(threshold + 0.30, 1.0)) * mapCov;
  if (coverage <= 0.0) return 0.0;

  float shape = texture(u_volume, vec3(u * 1.6 + 0.13, v, w * 1.6 + 0.29)).r;
  float billowStrength = 0.28 * (1.0 - 0.65 * cover);
  float billowed = remap_clamped(coverage * grad, (1.0 - shape) * billowStrength, 1.0);
  if (billowed <= 0.0) return 0.0;

  if (!detailed) return billowed;
  vec3 uvw = vec3(u, v, w);
  float detail = texture(u_volume, uvw * DETAIL_FREQ + vec3(0.17, 0.31, 0.53)).r;
  float erodeStrength = 0.18 * (1.0 - 0.75 * cover);
  return remap_clamped(billowed, detail * erodeStrength, 1.0);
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

  // Allow slightly wider vertical band to account for horizon curvature drop.
  vec2 span = intersect_slab(eye, dir, baseM, topM + 250.0, maxDist);
  if (span.y <= span.x) {
    o_color = vec4(0.0, 0.0, 0.0, 1.0);
    return;
  }

  vec3 sunDir = normalize(u_cloudSun.xyz);
  float sunLux = u_cloudSun.w;
  vec3 sunCol = u_cloudLight.rgb;
  float skyNits = u_cloudLight.w;
  vec3 skyCol = u_cloudSky.rgb;

  // Sunset / low-sun grazing light still hits elevated cloud bases even near
  // the horizon; fade smoothly below -5 degrees.
  float sunVis = smoothstep(-0.08, 0.04, sunDir.y);
  float cosTheta = dot(sunDir, dir);

  // Interleaved gradient noise + temporal TAA phase jitter.
  float ign = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
  float jitter = fract(ign + u_pass.x);

  // Cap horizontal march span when looking nearly level inside the cloud layer
  // so nearby cloud puffs keep fine step resolution with zero slice banding.
  float maxSpan = span.x < 200.0 ? 10000.0 : 28000.0;
  float tEnd = min(span.y, span.x + maxSpan);
  float dt = (tEnd - span.x) / float(PRIMARY_STEPS);
  float thickness = max(topM - baseM, 100.0);
  float lightStep = max(thickness * 0.26, 60.0);
  // Keep light march climbing gently when the sun is near the horizon so
  // sunset rays illuminate cloud bases from below and flanks.
  vec3 lightDir = sunDir;

  vec3 inScatter = vec3(0.0);
  float T = 1.0;
  float weightedDist = 0.0;
  float weightSum = 0.0;

  for (int i = 0; i < PRIMARY_STEPS; i++) {
    if (T < 0.01) break;
    float t = span.x + (float(i) + jitter) * dt;
    vec3 p = eye + dir * t;
    float rho = cloud_density(p, eye, true);
    if (rho <= 1e-4) continue;

    float sigmaT = sigmaScale * rho;

    // Light march toward the sun (macro shape only: 2x faster with identical soft shadows).
    float tauSun = 0.0;
    for (int j = 0; j < LIGHT_STEPS; j++) {
      float lt = (float(j) + 0.5) * lightStep;
      vec3 lp = p + lightDir * lt;
      if (lp.y > topM + 250.0 || lp.y < baseM - 50.0) break;
      tauSun += sigmaScale * cloud_density(lp, eye, false) * lightStep;
    }

    float ms = multiple_scatter(tauSun, cosTheta);
    // Subtle Beer-powder sugar effect gives cumulus lobes crisp inner shading.
    float powder = 1.0 - 0.32 * exp(-2.0 * tauSun);
    float lightTerm = ms * mix(1.0, powder, 0.55);

    // Height inside the cloud layer for vertical ambient gradient (bright tops,
    // heavier storm/overcast bases).
    vec2 dh = p.xz - eye.xz;
    float alt = p.y - dot(dh, dh) / 1.2742e7;
    float h = clamp((alt - baseM) / thickness, 0.0, 1.0);

    // Direct sunlight scattered by droplets (multiplied by 4*PI/PI normalisation
    // implicit in phase_two_lobe per steradian * lux = cd/m^2).
    vec3 direct = sunCol * (sunLux * sunVis * lightTerm * 3.4);

    // Diffuse sky illumination from above + warm ground/horizon bounce below.
    float baseDark = mix(0.28, 0.14, cover);
    // Extra darkness at the base of towering cumulonimbus storm clouds.
    if (u_cloudLayer.w > 2.5) baseDark *= 0.60;
    vec3 skyAmb = mix(vec3(baseDark), vec3(1.15), pow(h, 0.72)) * mix(vec3(1.0), skyCol, 0.30) * skyNits;
    // Warm sunset glow under cloud bases when sun is low.
    float lowSun = smoothstep(0.28, -0.02, sunDir.y) * sunVis;
    vec3 sunsetUnder = sunCol * (sunLux * 0.085 * lowSun * (1.0 - h) * exp(-tauSun * 0.20));

    vec3 source = direct + skyAmb + sunsetUnder;

    float stepT = exp(-sigmaT * dt);
    float integ = (1.0 - stepT) / max(sigmaT, 1e-6);
    vec3 contrib = T * sigmaT * source * integ;
    inScatter += contrib;
    weightedDist += t * (T * (1.0 - stepT));
    weightSum += T * (1.0 - stepT);
    T *= stepT;
  }

  // Aerial perspective: fade very distant clouds gently toward horizon haze.
  if (weightSum > 1e-5) {
    float meanDist = weightedDist / weightSum;
    float aerial = exp(-meanDist / 32000.0);
    vec3 horizonHaze = mix(skyCol, vec3(0.85, 0.90, 0.97), 0.55) * skyNits * (1.0 - 0.55 * cover);
    inScatter = mix(horizonHaze * (1.0 - T), inScatter, aerial);
  }

  o_color = vec4(inScatter * u_exposure, T);
}
