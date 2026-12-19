#version 300 es
// Full physically based octahedral impostor fragment shader (Program::Impostor):
// samples the baked octahedral albedo + normal/depth atlases, reconstructs
// world-space normal and 3D depth-offset position, and evaluates full lighting
// (sky SH irradiance, irradiance probes, cascaded PCSS shadows, cloud shadows,
// GGX + sheen + Sky IBL / reflection probes, thin-leaf transmission, and GI/GTAO).
precision highp float;

const float PI = 3.14159265358979;
const float DIELECTRIC_F0 = 0.04;
const float MIN_ROUGHNESS = 0.045;
const int MAX_LIGHTS = 8;
const float MAX_FILTER_TEXELS = 24.0;
const float MIN_FILTER_TEXELS = 1.5;
const float BIAS_CONSTANT = 0.5;
const float BIAS_SLOPE = 1.0;
const float NORMAL_BIAS_BASE = 1.5;
const float NORMAL_BIAS_SLOPE = 2.0;
const float MAX_SLOPE = 4.0;
const float NEAR = 0.02;
const float NOTHING = 1.0e30;
const int PCF_TAPS = 12;
const float PROBE_INNER = 6.0;
const float PROBE_TILE = 8.0;
const vec2 POISSON_12[12] = vec2[12](
  vec2( 0.204124,  0.000000), vec2(-0.260699,  0.238822), vec2( 0.039904, -0.454688), vec2( 0.328595,  0.428593),
  vec2(-0.603011, -0.106664), vec2( 0.571225, -0.363367), vec2(-0.191064,  0.710747), vec2(-0.364379, -0.701590),
  vec2( 0.790557,  0.288710), vec2(-0.822442,  0.339492), vec2( 0.396472, -0.847237), vec2( 0.292982,  0.934074));

uniform sampler2D u_albedoMap;
uniform sampler2D u_normalMap; // octahedral normal (RGB) + normalized depth along view dir (A)
uniform vec4 u_impostor;       // x = grid, y = radius, z = has_normal_depth (>0.5), w = center_y_offset
uniform vec4 u_color;
uniform vec4 u_surface;
uniform vec4 u_sheen;
uniform vec4 u_eye;
uniform float u_exposure;
uniform float u_ambient;
uniform float u_linearOut;
uniform float u_transmissionDiffuse;
uniform vec4 u_foliage;
uniform vec4 u_gi;
uniform vec4 u_lights[32];
uniform int u_lightCount;

// Shadows (shared layout with pbr.frag).
uniform mat4 u_shadowMat[4];
uniform vec4 u_shadowParams[4];
uniform highp sampler2DArray u_shadowMaps;
uniform samplerCube u_shadowCube0;
uniform samplerCube u_shadowCube1;
uniform samplerCube u_shadowCube2;
uniform samplerCube u_shadowCube3;
uniform float u_shadowFrame;
uniform mat4 u_shadowCascadeMat1;
uniform mat4 u_shadowCascadeMat2;
uniform vec4 u_shadowCascadeSplits;
uniform vec4 u_shadowCascadeTexels;
uniform vec4 u_shadowCascadeDir;

// Cloud shadow map (unit 12).
uniform sampler2D u_projMap;
uniform vec4 u_cloudShadow;

// Sky SH + Sky IBL + live reflection probes.
uniform vec4 u_skySh0;
uniform vec4 u_skySh1;
uniform vec4 u_skySh2;
uniform vec4 u_skySh3;
uniform vec4 u_skySh4;
uniform vec4 u_skySh5;
uniform vec4 u_skySh6;
uniform vec4 u_skyIblParams;
uniform sampler2D u_skyIbl;
uniform sampler2D u_reflProbes;
uniform vec4 u_reflProbeParams;
uniform vec4 u_reflProbePos0;
uniform vec4 u_reflProbePos1;
uniform vec4 u_reflProbePos2;
uniform vec4 u_reflProbePos3;
uniform vec4 u_reflProbeMin0;
uniform vec4 u_reflProbeMin1;
uniform vec4 u_reflProbeMin2;
uniform vec4 u_reflProbeMin3;
uniform vec4 u_reflProbeMax0;
uniform vec4 u_reflProbeMax1;
uniform vec4 u_reflProbeMax2;
uniform vec4 u_reflProbeMax3;

// Irradiance probes (unit 15).
uniform vec4 u_probeOrigin;
uniform vec4 u_probeSpacing;
uniform vec4 u_probeCounts;
uniform sampler2D u_probes;

in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_tint;
in vec4 v_instRot;
in vec4 v_viewRadius;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

vec3 qrot(vec4 q, vec3 v) {
  vec3 t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

vec2 oct_encode(vec3 d) {
  d /= abs(d.x) + abs(d.y) + abs(d.z);
  vec2 p = d.xy;
  if (d.z < 0.0) p = (1.0 - abs(p.yx)) * vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
  return p;
}

vec4 probe_texel(float i, vec3 d, float part) {
  vec2 size = vec2(textureSize(u_probes, 0));
  float cols = u_probeSpacing.w;
  vec2 tile = vec2(mod(i, cols), floor(i / cols)) * PROBE_TILE;
  tile.y += part * size.y * 0.5;
  vec2 px = tile + 1.0 + (oct_encode(d) * 0.5 + 0.5) * PROBE_INNER;
  return textureLod(u_probes, px / size, 0.0);
}

bool probe_covers(vec3 x) {
  if (u_probeCounts.w < 0.5) return false;
  vec3 lo = u_probeOrigin.xyz - 0.5 * u_probeSpacing.xyz;
  vec3 hi = u_probeOrigin.xyz + (u_probeCounts.xyz - 0.5) * u_probeSpacing.xyz;
  return all(greaterThanEqual(x, lo - 1e-4)) && all(lessThanEqual(x, hi + 1e-4));
}

vec3 probe_irradiance(vec3 x, vec3 n) {
  vec3 biased = x + n * u_probeOrigin.w;
  vec3 counts = u_probeCounts.xyz;
  vec3 c = clamp((biased - u_probeOrigin.xyz) / u_probeSpacing.xyz, vec3(0.0), counts - 1.0);
  vec3 base = clamp(floor(c), vec3(0.0), counts - 2.0);
  vec3 alpha = clamp(c - base, 0.0, 1.0);
  vec3 sum = vec3(0.0);
  float total = 0.0;
  for (int k = 0; k < 8; k++) {
    vec3 off = vec3(float(k & 1), float((k >> 1) & 1), float((k >> 2) & 1));
    vec3 g = base + off;
    float idx = g.x + counts.x * (g.y + counts.y * g.z);
    vec3 probe = u_probeOrigin.xyz + g * u_probeSpacing.xyz;
    vec3 tri = mix(1.0 - alpha, alpha, off);
    vec3 toProbe = probe - x;
    float lt = length(toProbe);
    vec3 dirTo = lt > 1e-9 ? toProbe / lt : n;
    float facing = (dot(dirTo, n) + 1.0) * 0.5;
    float w = facing * facing + 0.2;
    vec3 fromProbe = biased - probe;
    float d = length(fromProbe);
    if (d > 1e-9) {
      vec2 m = probe_texel(idx, fromProbe / d, 1.0).rg;
      if (d > m.x) {
        float variance = abs(m.y - m.x * m.x);
        float gap = d - m.x;
        float cheb = variance / max(variance + gap * gap, 1e-12);
        w *= max(cheb * cheb * cheb, 0.05);
      }
    }
    if (w < 0.2) w = w * w * w / 0.04;
    w = max(w * tri.x * tri.y * tri.z, 0.0);
    sum += w * probe_texel(idx, n, 0.0).rgb;
    total += w;
  }
  return total > 1e-12 ? sum / total : vec3(0.0);
}

vec3 sky_sh_irradiance(vec3 n) {
  vec4 n4 = vec4(n, 1.0);
  vec3 x1 = vec3(dot(u_skySh0, n4), dot(u_skySh1, n4), dot(u_skySh2, n4));
  vec4 vB = n.xyzz * n.yzzx;
  vec3 x2 = vec3(dot(u_skySh3, vB), dot(u_skySh4, vB), dot(u_skySh5, vB));
  float vC = n.x * n.x - n.y * n.y;
  return max(x1 + x2 + u_skySh6.rgb * vC, vec3(0.0));
}

vec3 oct_pyramid_mip_rect(float topInner, float mip) {
  if (mip < 0.5) return vec3(0.0, 0.0, topInner);
  float x0 = topInner + 2.0;
  float y0 = 0.0;
  for (int k = 1; k < 8; k++) {
    float fk = float(k);
    float innerK = max(floor(topInner * exp2(-fk)), 4.0);
    if (fk < mip - 0.5) {
      y0 += innerK + 2.0;
    } else {
      return vec3(x0, y0, innerK);
    }
  }
  return vec3(x0, y0, 4.0);
}

vec3 sample_sky_ibl_mip(float mip, vec3 dir) {
  vec2 size = vec2(textureSize(u_skyIbl, 0));
  float topInner = max(u_skyIblParams.y, 4.0);
  vec3 rect = oct_pyramid_mip_rect(topInner, mip);
  vec2 oct = oct_encode(normalize(dir)) * 0.5 + 0.5;
  vec2 px = rect.xy + vec2(1.0) + oct * rect.z;
  return textureLod(u_skyIbl, px / size, 0.0).rgb;
}

vec3 sample_sky_ibl(vec3 dir, float rough) {
  float mMax = max(u_skyIblParams.x - 1.0, 0.0);
  float lod = clamp(rough, 0.0, 1.0) * mMax;
  float m0 = floor(lod);
  float m1 = min(m0 + 1.0, mMax);
  return mix(sample_sky_ibl_mip(m0, dir), sample_sky_ibl_mip(m1, dir), lod - m0);
}

vec3 box_parallax_dir(vec3 p, vec3 r, vec3 bmin, vec3 bmax, vec3 c) {
  vec3 safeR = vec3(
    abs(r.x) < 1e-6 ? (r.x >= 0.0 ? 1e-6 : -1e-6) : r.x,
    abs(r.y) < 1e-6 ? (r.y >= 0.0 ? 1e-6 : -1e-6) : r.y,
    abs(r.z) < 1e-6 ? (r.z >= 0.0 ? 1e-6 : -1e-6) : r.z
  );
  vec3 invR = 1.0 / safeR;
  vec3 t0 = (bmin - p) * invR;
  vec3 t1 = (bmax - p) * invR;
  vec3 tFar = max(t0, t1);
  float tHit = max(min(tFar.x, min(tFar.y, tFar.z)), 0.0);
  vec3 hit = p + r * tHit;
  vec3 toHit = hit - c;
  return dot(toHit, toHit) > 1e-12 ? normalize(toHit) : r;
}

vec4 refl_probe_pos(int i) {
  if (i == 0) return u_reflProbePos0;
  if (i == 1) return u_reflProbePos1;
  if (i == 2) return u_reflProbePos2;
  return u_reflProbePos3;
}
vec4 refl_probe_min(int i) {
  if (i == 0) return u_reflProbeMin0;
  if (i == 1) return u_reflProbeMin1;
  if (i == 2) return u_reflProbeMin2;
  return u_reflProbeMin3;
}
vec4 refl_probe_max(int i) {
  if (i == 0) return u_reflProbeMax0;
  if (i == 1) return u_reflProbeMax1;
  if (i == 2) return u_reflProbeMax2;
  return u_reflProbeMax3;
}

vec3 sample_refl_probe_pyramid(int idx, vec3 dir, float rough) {
  vec2 size = vec2(textureSize(u_reflProbes, 0));
  float mMax = max(u_reflProbeParams.y - 1.0, 0.0);
  float topInner = max(u_reflProbeParams.z, 4.0);
  float yOff = float(idx) * max(u_reflProbeParams.w, 6.0);
  float lod = clamp(rough, 0.0, 1.0) * mMax;
  float m0 = floor(lod);
  float m1 = min(m0 + 1.0, mMax);
  vec2 oct = oct_encode(normalize(dir)) * 0.5 + 0.5;
  vec3 r0 = oct_pyramid_mip_rect(topInner, m0);
  vec3 r1 = oct_pyramid_mip_rect(topInner, m1);
  vec2 uv0 = (vec2(r0.x, yOff + r0.y) + vec2(1.0) + oct * r0.z) / size;
  vec2 uv1 = (vec2(r1.x, yOff + r1.y) + vec2(1.0) + oct * r1.z) / size;
  return mix(textureLod(u_reflProbes, uv0, 0.0).rgb, textureLod(u_reflProbes, uv1, 0.0).rgb, lod - m0);
}

vec4 sample_live_refl_probes(vec3 p, vec3 rDir, float rough) {
  int count = int(u_reflProbeParams.x + 0.5);
  if (count <= 0) return vec4(0.0);
  vec3 rUnit = normalize(rDir);
  vec3 sum = vec3(0.0);
  float wSum = 0.0;
  float maxCov = 0.0;
  for (int i = 0; i < 4; i++) {
    if (i >= count) break;
    vec4 bmin = refl_probe_min(i);
    if (bmin.w < 0.5) continue;
    vec4 bmax = refl_probe_max(i);
    vec4 pos = refl_probe_pos(i);
    vec3 outV = max(max(bmin.xyz - p, p - bmax.xyz), vec3(0.0));
    float outer = 1.0 - smoothstep(0.0, max(pos.w, 1e-3), length(outV));
    if (outer <= 1e-4) continue;
    maxCov = max(maxCov, outer);
    vec3 center = 0.5 * (bmin.xyz + bmax.xyz);
    vec3 halfExt = max(0.5 * (bmax.xyz - bmin.xyz), vec3(1e-4));
    vec3 rel = abs(p - center) / halfExt;
    float innerPrio = max(1.0 - max(rel.x, max(rel.y, rel.z)), 0.0) + 0.05;
    float w = outer * innerPrio;
    vec3 dir = box_parallax_dir(p, rUnit, bmin.xyz, bmax.xyz, pos.xyz);
    sum += sample_refl_probe_pyramid(i, dir, rough) * w;
    wSum += w;
  }
  return wSum > 1e-6 ? vec4(sum / wSum, clamp(maxCov, 0.0, 1.0)) : vec4(0.0);
}

vec3 env_brdf(vec3 f0, float roughness, float nv) {
  const vec4 c0 = vec4(-1.0, -0.0275, -0.572, 0.022);
  const vec4 c1 = vec4(1.0, 0.0425, 1.04, -0.04);
  vec4 r = roughness * c0 + c1;
  float a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
  vec2 ab = vec2(-1.04, 1.04) * a004 + r.zw;
  return clamp(f0 * ab.x + ab.y, 0.0, 1.0);
}

float specular_occlusion(float nv, float ao, float rough) {
  return clamp(pow(max(nv + ao, 1e-4), exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);
}

float ggx_d(float nh, float a) {
  float a2 = a * a;
  float d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / (PI * d * d);
}

float visibility(float nv, float nl, float a) {
  float a2 = a * a;
  float gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  float gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / (gv + gl);
}

vec3 schlick_f(vec3 f0, float vh) {
  float x = clamp(1.0 - vh, 0.0, 1.0);
  float x5 = x * x * x * x * x;
  return f0 + (1.0 - f0) * x5;
}

float charlie_d(float nh, float sheenRough) {
  float a = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
  float invA = 1.0 / a;
  float sin2h = max(1.0 - nh * nh, 0.0);
  if (sin2h <= 0.0) return 0.0;
  return (2.0 + invA) * pow(sin2h, invA * 0.5) / (2.0 * PI);
}

float neubelt_v(float nv, float nl) {
  if (nv <= 0.0 || nl <= 0.0) return 0.0;
  float denom = 4.0 * (nl + nv - nl * nv);
  return denom > 0.0 ? 1.0 / denom : 0.0;
}

float sheen_albedo_approx(float nx, float sheenRough) {
  float c = clamp(nx, 0.0, 1.0);
  float g = 1.0 - c;
  float r = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
  return (0.08 + 0.36 * g * g * g) * (0.4 + 0.6 * r);
}

float range_window(float d, float range) {
  if (range <= 0.0) return 1.0;
  float x = d / range;
  float w = clamp(1.0 - x * x * x * x, 0.0, 1.0);
  return w * w;
}

float spot_cone(float cosAngle, float cosOuter, float cosInner) {
  if (cosAngle <= cosOuter) return 0.0;
  float t = clamp((cosAngle - cosOuter) / max(cosInner - cosOuter, 1e-4), 0.0, 1.0);
  return t * t;
}

float fetch_shadow_2d(int s, ivec2 tc) {
  return texelFetch(u_shadowMaps, ivec3(tc, s), 0).r;
}

float sample_shadow_cube(int s, vec3 d) {
  if (s == 0) return textureLod(u_shadowCube0, d, 0.0).r;
  if (s == 1) return textureLod(u_shadowCube1, d, 0.0).r;
  if (s == 2) return textureLod(u_shadowCube2, d, 0.0).r;
  return textureLod(u_shadowCube3, d, 0.0).r;
}

float stored_2d(int s, mat4 mat, ivec2 origin, int dim, vec3 q) {
  vec4 c = mat * vec4(q, 1.0);
  if (c.w <= 0.0) return NOTHING;
  vec2 uv = c.xy / c.w * 0.5 + 0.5;
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return NOTHING;
  ivec2 tc = clamp(ivec2(floor(uv * float(dim))), ivec2(0), ivec2(dim - 1)) + origin;
  return fetch_shadow_2d(s, tc);
}

float compare_bilinear_2d(int s, vec2 uv, ivec2 origin, int dim, float refDist) {
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return 1.0;
  vec2 p = uv * float(dim) - 0.5;
  ivec2 i0 = ivec2(floor(p));
  vec2 f = p - vec2(i0);
  ivec2 hi = ivec2(dim - 1);
  ivec2 c0 = clamp(i0, ivec2(0), hi) + origin;
  ivec2 c1 = clamp(i0 + ivec2(1), ivec2(0), hi) + origin;
  float b00 = fetch_shadow_2d(s, ivec2(c0.x, c0.y)) < refDist ? 0.0 : 1.0;
  float b10 = fetch_shadow_2d(s, ivec2(c1.x, c0.y)) < refDist ? 0.0 : 1.0;
  float b01 = fetch_shadow_2d(s, ivec2(c0.x, c1.y)) < refDist ? 0.0 : 1.0;
  float b11 = fetch_shadow_2d(s, ivec2(c1.x, c1.y)) < refDist ? 0.0 : 1.0;
  return mix(mix(b00, b10, f.x), mix(b01, b11, f.x), f.y);
}

float slope_of(float nl) {
  float c = clamp(nl, 0.05, 1.0);
  return min(sqrt(1.0 - c * c) / c, MAX_SLOPE);
}

float penumbra_width(float size, float receiver, float blocker, bool sun) {
  float gap = max(receiver - blocker, 0.0);
  return sun ? size * gap : size * gap / max(blocker, NEAR);
}

float shadow_factor_slice(
  int s, int kind, mat4 mat, ivec2 origin, int dim, float texel, float size,
  vec3 x, vec3 n, vec3 l, vec3 lp, mat2 rot
) {
  bool sun = kind == 0;
  float nl = clamp(dot(n, l), 0.0, 1.0);
  float sinTheta = sqrt(max(1.0 - nl * nl, 0.0));
  float nOff = texel * (NORMAL_BIAS_BASE + NORMAL_BIAS_SLOPE * sinTheta);
  vec3 p = x + n * nOff;
  float dr = sun ? -dot(p, lp) : length(p - lp);
  float dr2 = dr * dr;
  float pDist = dot(p - lp, -n);
  float bias = texel * (BIAS_CONSTANT + BIAS_SLOPE * slope_of(nl));
  float follow = 1.0 / max(nl, 1.0 / sqrt(1.0 + MAX_SLOPE * MAX_SLOPE));
  vec3 ray = -l;
  vec3 ta = normalize(cross(ray, abs(ray.y) < 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
  vec3 tb = cross(ray, ta);

  float minRadius = MIN_FILTER_TEXELS * texel;
  float limit = MAX_FILTER_TEXELS * texel;
  float search = clamp(sun ? size * 4.0 : size * 3.0, minRadius, limit);
  float maxSearchDelta = MAX_SLOPE * search;
  float pDistPos = max(pDist, 1e-4);
  float sum = 0.0;
  float found = 0.0;
  for (int i = 0; i < PCF_TAPS; i++) {
    vec2 o = rot * POISSON_12[i] * search;
    vec3 off = ta * o.x + tb * o.y;
    float d = kind == 2 ? sample_shadow_cube(s, (p + off) - lp) : stored_2d(s, mat, origin, dim, p + off);
    float offN = dot(off, n);
    float expected = sun
      ? (dr + offN * follow)
      : clamp(pDistPos * sqrt(dr2 + dot(o, o)) / max(pDistPos - offN, 0.05 * dr), max(dr - maxSearchDelta, NEAR), dr + maxSearchDelta);
    if (d < expected - bias) {
      sum += d;
      found += 1.0;
    }
  }
  if (found == 0.0) return 1.0;
  float radius = clamp(penumbra_width(size, dr, sum / found, sun), minRadius, limit);
  float maxPcfDelta = MAX_SLOPE * radius;
  float lit = 0.0;
  for (int i = 0; i < PCF_TAPS; i++) {
    vec2 o = rot * POISSON_12[i] * radius;
    vec3 off = ta * o.x + tb * o.y;
    float offN = dot(off, n);
    float expected = sun
      ? (dr + offN * follow)
      : clamp(pDistPos * sqrt(dr2 + dot(o, o)) / max(pDistPos - offN, 0.05 * dr), max(dr - maxPcfDelta, NEAR), dr + maxPcfDelta);
    float refDist = expected - bias;
    if (kind == 2) {
      lit += sample_shadow_cube(s, (p + off) - lp) < refDist ? 0.0 : 1.0;
    } else {
      vec4 c = mat * vec4(p + off, 1.0);
      lit += c.w <= 0.0 ? 1.0 : compare_bilinear_2d(s, c.xy / c.w * 0.5 + 0.5, origin, dim, refDist);
    }
  }
  return lit / float(PCF_TAPS);
}

float shadow_factor(int s, vec3 x, vec3 n, vec3 l, vec3 lp) {
  vec4 prm = u_shadowParams[s];
  int kind = int(prm.z + 0.5);
  bool sun = kind == 0;
  if (sun) lp = normalize(lp);
  vec2 ignCoord = gl_FragCoord.xy + 5.588238 * mod(u_shadowFrame, 16.0);
  float ang = 6.2831853 * fract(52.9829189 * fract(dot(ignCoord, vec2(0.06711056, 0.00583715))));
  mat2 rot = mat2(cos(ang), sin(ang), -sin(ang), cos(ang));

  bool cascaded = sun && u_shadowCascadeSplits.w > 0.5 && int(u_shadowCascadeSplits.w - 0.5) == s;
  int q = cascaded ? int(u_shadowCascadeTexels.w + 0.5) : int(prm.w + 0.5);
  int baseCascade = 0;
  float blendW = 0.0;
  if (cascaded) {
    float viewDepth = dot(x - u_eye.xyz, u_shadowCascadeDir.xyz);
    float s0 = u_shadowCascadeSplits.x;
    float s1 = u_shadowCascadeSplits.y;
    float cNear = u_shadowCascadeDir.w;
    baseCascade = viewDepth <= s0 ? 0 : (viewDepth <= s1 ? 1 : 2);
    if (baseCascade == 0) {
      float band = max(0.1 * (s0 - cNear), 0.05);
      blendW = smoothstep(s0 - band, s0, viewDepth);
    } else if (baseCascade == 1) {
      float band = max(0.1 * (s1 - s0), 0.05);
      blendW = smoothstep(s1 - band, s1, viewDepth);
    }
  }

  float vis = 1.0;
  for (int pass = 0; pass < 2; pass++) {
    if (pass == 1 && blendW <= 0.0) break;
    int ci = cascaded ? (pass == 0 ? baseCascade : baseCascade + 1) : 0;
    mat4 cm = (!cascaded || ci == 0) ? u_shadowMat[s] : (ci == 1 ? u_shadowCascadeMat1 : u_shadowCascadeMat2);
    ivec2 co = (!cascaded || ci == 0) ? ivec2(0, 0) : (ci == 1 ? ivec2(q, 0) : ivec2(0, q));
    float ct = cascaded
      ? (ci == 0 ? u_shadowCascadeTexels.x : (ci == 1 ? u_shadowCascadeTexels.y : u_shadowCascadeTexels.z))
      : (sun ? prm.x : prm.x * length(lp - x));
    float vPass = shadow_factor_slice(s, kind, cm, co, q, ct, prm.y, x, n, l, lp, rot);
    vis = pass == 0 ? vPass : mix(vis, vPass, blendW);
  }
  return vis;
}

vec3 srgb(vec3 c) {
  vec3 x = max(c, vec3(0.0));
  vec3 lo = x * 12.92;
  vec3 hi = 1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055;
  return mix(lo, hi, greaterThan(x, vec3(0.0031308)));
}

float bayer4x4(vec2 coord) {
  int x = int(coord.x) & 3;
  int y = int(coord.y) & 3;
  const float tbl[16] = float[16](
     0.0,  8.0,  2.0, 10.0,
    12.0,  4.0, 14.0,  6.0,
     3.0, 11.0,  1.0,  9.0,
    15.0,  7.0, 13.0,  5.0
  );
  return (tbl[(y << 2) | x] + 0.5) / 16.0;
}

void main() {
  vec4 tex = texture(u_albedoMap, v_uv);
  float cutoff = u_foliage.x > 0.0 ? u_foliage.x : 0.45;
  if (tex.a < cutoff) discard;
  if (v_tint.a < 0.999) {
    float thr = bayer4x4(gl_FragCoord.xy);
    if (v_tint.a > 0.0) {
      if (thr >= v_tint.a) discard;
    } else if (v_tint.a < 0.0) {
      if (thr < -v_tint.a) discard;
    }
  }

  bool hasNormalDepth = u_impostor.z > 0.5;
  vec3 worldPos = v_world;
  vec3 n = normalize(v_normal);
  float crownAo = 1.0;
  if (hasNormalDepth) {
    vec4 nd = texture(u_normalMap, v_uv);
    vec3 nObj = nd.rgb * 2.0 - 1.0;
    float nLen = length(nObj);
    if (nLen > 1e-4) {
      n = normalize(qrot(normalize(v_instRot), nObj / nLen));
    }
    float depthOff = (nd.a - 0.5) * 2.0 * v_viewRadius.w;
    worldPos = v_world + normalize(v_viewRadius.xyz) * depthOff;
    crownAo = mix(0.58, 1.0, clamp(nd.a, 0.0, 1.0));
  }

  vec3 v = normalize(u_eye.xyz - worldPos);
  if (dot(n, v) < 0.0) n = -n;
  float nv = clamp(dot(n, v), 0.0, 1.0);

  vec3 albedo = (hasNormalDepth ? u_color.rgb : vec3(1.0)) * tex.rgb * v_tint.rgb;
  float r = clamp(u_surface.x > 0.0 ? u_surface.x : 0.72, MIN_ROUGHNESS, 1.0);
  float a = r * r;
  float td = clamp(u_transmissionDiffuse, 0.0, 1.0);
  vec3 f0 = vec3(DIELECTRIC_F0);

  bool probed = probe_covers(worldPos);
  bool useSkyIbl = u_skySh6.w > 0.5 && (!probed || u_skyIblParams.w > 0.5);
  bool hasLiveRefl = u_reflProbeParams.x > 0.5;
  vec3 irradiance = (probed && u_skyIblParams.w < 0.5)
    ? probe_irradiance(worldPos, n)
    : (useSkyIbl ? sky_sh_irradiance(n) : vec3(u_ambient));
  vec3 backIrradiance = (probed && u_skyIblParams.w < 0.5)
    ? probe_irradiance(worldPos, -n)
    : (useSkyIbl ? sky_sh_irradiance(-n) : vec3(u_ambient));

  vec3 spec = (probed || useSkyIbl || hasLiveRefl) ? env_brdf(f0, r, nv) : schlick_f(f0, nv);
  vec3 transColor = clamp(albedo * vec3(1.14, 1.06, 0.70), vec3(0.0), vec3(1.0));
  vec3 diffuseIndirect = ((1.0 - spec) * albedo * (1.0 - td) * irradiance + transColor * td * backIrradiance) * crownAo / PI;

  vec3 sheenColor = clamp(u_sheen.rgb, 0.0, 1.0);
  float sheenMax = max(sheenColor.r, max(sheenColor.g, sheenColor.b));
  float sheenRough = clamp(u_sheen.w > 0.0 ? u_sheen.w : 0.6, MIN_ROUGHNESS, 1.0);
  if (sheenMax > 0.0) {
    float eS = sheen_albedo_approx(nv, sheenRough);
    float atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    diffuseIndirect = diffuseIndirect * atten + sheenColor * eS * irradiance * crownAo / PI;
    spec *= atten;
  }

  bool split = u_gi.x > 0.5;
  vec3 specEnv = irradiance / PI;
  if (!split) {
    vec3 reflDir = reflect(-v, n);
    vec3 distantEnv = (useSkyIbl && u_skyIblParams.x > 0.5) ? sample_sky_ibl(reflDir, r) : (irradiance / PI);
    if (hasLiveRefl) {
      vec4 rp = sample_live_refl_probes(worldPos, reflDir, r);
      specEnv = mix(distantEnv, rp.rgb, rp.a * (1.0 - r * r));
    } else {
      specEnv = distantEnv;
    }
  }
  float specOcc = specular_occlusion(nv, crownAo, r);
  vec3 impSpec = u_foliage.y > 0.0 ? (spec * (0.08 + 0.18 * nv)) : spec;
  vec3 specIndirect = impSpec * specOcc * specEnv;
  vec3 nits = split ? vec3(0.0) : (diffuseIndirect + specIndirect);

  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 p = u_lights[i * 4];
    vec4 c = u_lights[i * 4 + 1];
    vec4 s = u_lights[i * 4 + 2];
    vec4 k = u_lights[i * 4 + 3];
    int lightKind = int(p.w + 0.5);
    int slot = int(k.z + 0.5) - 1;

    vec3 l;
    float eBack;
    if (lightKind == 0) {
      l = normalize(p.xyz);
      eBack = c.w;
      if (u_cloudShadow.w > 0.5) {
        vec2 cuv = (worldPos.xz - u_cloudShadow.xy) * u_cloudShadow.z + 0.5;
        if (all(greaterThanEqual(cuv, vec2(0.0))) && all(lessThanEqual(cuv, vec2(1.0)))) {
          eBack *= textureLod(u_projMap, cuv, 0.0).r;
        }
      }
    } else {
      vec3 toLight = p.xyz - worldPos;
      float d2 = max(dot(toLight, toLight), 1e-8);
      float d = sqrt(d2);
      l = toLight / d;
      eBack = (c.w / d2) * range_window(d, s.w);
      if (lightKind == 2) eBack *= spot_cone(dot(-l, s.xyz), k.x, k.y);
    }

    vec3 shadowN = dot(n, l) >= 0.0 ? n : -n;
    float shadowVis = slot >= 0 ? shadow_factor(slot, worldPos, shadowN, l, p.xyz) : 1.0;

    float nl = dot(n, l);
    float front = max(nl, 0.0);
    vec3 direct = vec3(0.0);
    if (front > 0.0 && nv > 0.0) {
      vec3 h = normalize(v + l);
      float nh = clamp(dot(n, h), 0.0, 1.0);
      float vh = clamp(dot(v, h), 0.0, 1.0);
      vec3 F = schlick_f(f0, vh);
      vec3 diffLobe = (1.0 - F) * albedo * (1.0 - td) / PI;
      vec3 specLobe = vec3(ggx_d(nh, a) * visibility(nv, front, a)) * F;
      if (sheenMax > 0.0) {
        float sv = charlie_d(nh, sheenRough) * neubelt_v(nv, front);
        float eS = max(sheen_albedo_approx(nv, sheenRough), sheen_albedo_approx(front, sheenRough));
        float atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
        diffLobe *= atten;
        specLobe = specLobe * atten + sheenColor * sv;
      }
      direct += (diffLobe + specLobe) * front;
    }
    if (td > 0.0) {
      float back = max(-nl, 0.0) * td;
      vec3 backDiff = transColor * (back / PI);
      if (u_foliage.y > 0.0) {
        vec3 backH = normalize(l + n * 0.28);
        float fwd = pow(clamp(dot(v, -backH), 0.0, 1.0), 4.0);
        float backWrap = clamp((dot(-n, l) + 0.35) / 1.35, 0.0, 1.0);
        backDiff += transColor * td * (u_foliage.y * (0.65 * fwd + 0.20 * backWrap) / PI);
      }
      direct += backDiff;
    }
    nits += direct * eBack * shadowVis * c.rgb;
  }

  vec3 light = min(nits * u_exposure, vec3(60000.0));
  o_color = vec4(u_linearOut > 0.5 ? light : srgb(light), 1.0);
  o_emissive = vec4(0.0);
  o_surface = split ? vec4(impSpec, r) : vec4(0.0);
  o_indirect = split ? vec4(diffuseIndirect * u_exposure, 1.0) : vec4(0.0);
}
