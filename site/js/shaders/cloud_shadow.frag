#version 300 es
// 2D volumetric cloud shadow map (Program::CloudShadow): projects Beer-Lambert
// cloud transmittance onto the ground around the camera for Program::Pbr's
// sunlight term (clouds.rs `sun_shadow_at`).
precision highp float;
precision highp sampler3D;

const float MACRO_SCALE_M = 5200.0;
const float SHAPE_VERTICAL_SCALE_M = 1500.0;
const int SHADOW_STEPS = 6;

uniform sampler3D u_volume;
uniform sampler2D u_cloudCoverageMap;
uniform vec4 u_pass;            // zw: 1 / shadow map size
uniform vec4 u_cloudLayer;      // base_m, top_m, cover, kind
uniform vec4 u_cloudWind;       // wind_x, wind_z, time_s, extinction
uniform vec4 u_cloudSun;        // sun_dir.xyz, sun_lux
uniform vec4 u_cloudShadow;     // anchor_x, anchor_z, inv_span, active
uniform vec4 u_cloudCoverage;   // xmin, zmin, inv_dx, inv_dz (z <= 0 = off)

out vec4 o_color;

float smooth_band(float h, float lo0, float lo1, float hi0, float hi1) {
  return smoothstep(lo0, lo1, h) * (1.0 - smoothstep(hi0, hi1, h));
}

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

float cloud_density(vec3 p) {
  float baseM = u_cloudLayer.x;
  float topM = u_cloudLayer.y;
  float cover = clamp(u_cloudLayer.z, 0.0, 1.0);
  if (cover <= 0.0 || topM <= baseM) return 0.0;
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
  float h = (p.y - baseM) / effThick;
  if (h <= 0.0 || h >= 1.0) return 0.0;
  vec2 drifted = p.xz - u_cloudWind.xy * u_cloudWind.z;
  float u = drifted.x / MACRO_SCALE_M;
  float vShape = (p.y - baseM) / SHAPE_VERTICAL_SCALE_M;
  float w = drifted.y / MACRO_SCALE_M;
  vec2 warpUv = vec2(u * 0.31 - w * 0.19, u * 0.19 + w * 0.31);
  float wx = texture(u_volume, vec3(warpUv.x + 0.17, 0.18, warpUv.y + 0.53)).r - 0.5;
  float wz = texture(u_volume, vec3(warpUv.x + 0.58, 0.72, warpUv.y + 0.26)).r - 0.5;
  vec2 cuw = vec2(u + wx * 0.36, w + wz * 0.36);
  float covNoise = texture(u_volume, vec3(cuw.x, 0.5, cuw.y)).r;
  float threshold = 1.0 - cover;
  float coverage = remap_clamped(covNoise, threshold - 0.03 * cover, min(threshold + 0.48, 1.0));
  float overcastFill = smoothstep(0.88, 1.0, cover);
  coverage = mix(coverage, 0.50 + 0.50 * covNoise, overcastFill) * mapCov;
  if (coverage <= 0.0) return 0.0;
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
  return remap_clamped(coverage * grad, (1.0 - shape) * billowStrength, 1.0);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  float span = 1.0 / max(u_cloudShadow.z, 1e-6);
  vec2 worldXZ = u_cloudShadow.xy + (uv - 0.5) * span;

  float baseM = u_cloudLayer.x;
  float topM = u_cloudLayer.y;
  float sigmaScale = u_cloudWind.w;
  vec3 sun = normalize(u_cloudSun.xyz);
  if (sun.y < 0.2) sun = normalize(vec3(sun.x, 0.2, sun.z));

  float t0 = baseM / sun.y;
  float t1 = topM / sun.y;
  float dt = (t1 - t0) / float(SHADOW_STEPS);
  vec3 origin = vec3(worldXZ.x, 0.0, worldXZ.y);

  float tau = 0.0;
  for (int i = 0; i < SHADOW_STEPS; i++) {
    vec3 p = origin + sun * (t0 + (float(i) + 0.5) * dt);
    tau += sigmaScale * cloud_density(p) * dt;
  }
  // Keep a small floor of 0.12 so cloud shadows look realistic against sunlit
  // ground without crushing outdoor terrain to pitch black.
  float trans = mix(0.12, 1.0, exp(-tau));
  o_color = vec4(trans, trans, trans, 1.0);
}
