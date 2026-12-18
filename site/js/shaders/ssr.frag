#version 300 es
// Puts the indirect light on the picture (crates/simbiguity-render/src/screen_gi.rs):
//
//   pixel = direct light
//         + diffuse indirect (from the probes) x ambient occlusion
//         + specular reflectance x reflected light x specular occlusion
//
// The reflected light comes from screen-space reflections: march the
// mirrored view ray through the depth image until it passes behind a
// surface, and take that surface's colour, blurred by roughness. Where the
// ray leaves the screen or finds nothing, the probes stand in (their
// irradiance in the mirror direction, / PI, as a soft environment).
precision highp float;

const float PI = 3.14159265358979;
const int MARCH = 32;
const int REFINE = 5;
const int CONTACT_STEPS = 8;
const int MAX_LIGHTS = 8;
const float PROBE_INNER = 6.0;
const float PROBE_TILE = 8.0;

uniform sampler2D u_src0;   // direct light (exposed)
uniform sampler2D u_src1;   // specular reflectance rgb, roughness a
uniform sampler2D u_src2;   // depth
uniform sampler2D u_src3;   // ambient occlusion (r) + GTAO bent normal (gba)
uniform sampler2D u_src4;   // diffuse indirect light (exposed)
uniform sampler2D u_skyIbl; // prefiltered GGX octahedral sky mip pyramid (unit 5)
uniform sampler2D u_reflProbes; // live local reflection-probe GGX pyramids (unit 6)
uniform mat4 u_invViewProj; // clip -> world
uniform mat4 u_viewProj;    // world -> clip
uniform vec4 u_eye;
uniform vec4 u_gi;          // y AO radius (0 = off), z march distance (m), w reflections on
uniform vec4 u_pass;        // zw: one pixel in uv
uniform vec4 u_contactShadow; // x distance (m), y thickness (m), z strength, w active
uniform vec4 u_skySh6;        // w active (>0.5)
uniform vec4 u_skyIblParams;  // x mip_count, y tile_inner, z tile_size, w outdoor
uniform vec4 u_lights[32];
uniform int u_lightCount;
uniform float u_exposure;   // nits -> pixel value
uniform float u_ambient;    // lux where no probe reaches
uniform vec4 u_probeOrigin;
uniform vec4 u_probeSpacing;
uniform vec4 u_probeCounts;
uniform sampler2D u_probes;
uniform vec4 u_bakedParams;     // x light_count, z refl_mips, w refl_inner
uniform vec4 u_bakedReflPos;    // xyz probe centre, w refl_tile
uniform vec4 u_bakedBoxMin;     // xyz room box min
uniform vec4 u_bakedBoxMax;     // xyz room box max
uniform vec4 u_bakedVolCounts;  // w lm_height (refl strip y-offset in u_bakedAtlas)
uniform vec4 u_bakedWeight0;
uniform vec4 u_bakedWeight1;
uniform vec4 u_bakedWeight2;
uniform vec4 u_bakedWeight3;
uniform vec4 u_bakedWeight4;
uniform vec4 u_bakedWeight5;
uniform vec4 u_bakedWeight6;
uniform vec4 u_bakedWeight7;
uniform highp sampler2DArray u_bakedAtlas;
uniform vec4 u_reflProbeParams; // x count, y mip_count, z top_inner, w probe_height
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
uniform vec4 u_weatherAnim; // x rain_strength, y time_s (for puddle ripple reflections)

out vec4 o_color;

float ssr_hash12(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

vec3 ssr_puddle_ripple_normal(vec2 xz, float timeS, float rainStr) {
  if (rainStr <= 0.0) return vec3(0.0, 1.0, 0.0);
  vec2 g = xz * 2.4;
  vec2 ig = floor(g);
  vec2 dh = vec2(0.0);
  for (int dz = -1; dz <= 1; dz++) {
    for (int dx = -1; dx <= 1; dx++) {
      vec2 cell = ig + vec2(float(dx), float(dz));
      float h1 = ssr_hash12(cell + vec2(13.7, 7.3));
      float h2 = ssr_hash12(cell + vec2(29.1, 41.9));
      float h3 = ssr_hash12(cell + vec2(53.3, 19.7));
      vec2 center = cell + vec2(0.2 + 0.6 * h1, 0.2 + 0.6 * h2);
      vec2 off = g - center;
      float dist = length(off);
      float age = fract(timeS * (0.75 + 0.55 * h3) + h3);
      float radius = age * 0.55;
      float delta = dist - radius;
      float env = exp(-delta * delta * 95.0) * (1.0 - age) * (1.0 - age);
      float waveGrad = (42.0 * cos(delta * 42.0) - 190.0 * delta * sin(delta * 42.0)) * env * 0.0045 * rainStr;
      if (dist > 1e-4) {
        dh += waveGrad * (off / dist);
      }
    }
  }
  return normalize(vec3(-dh.x, 1.0, -dh.y));
}

vec3 world_at(vec2 uv) {
  float depth = textureLod(u_src2, uv, 0.0).r;
  vec4 w = u_invViewProj * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
  return w.xyz / w.w;
}

vec3 normal_at(vec2 uv, vec3 p) {
  vec2 px = u_pass.zw;
  vec3 r = world_at(uv + vec2(px.x, 0.0)) - p;
  vec3 l = p - world_at(uv - vec2(px.x, 0.0));
  vec3 u = world_at(uv + vec2(0.0, px.y)) - p;
  vec3 d = p - world_at(uv - vec2(0.0, px.y));
  vec3 n = normalize(cross(dot(r, r) < dot(l, l) ? r : l, dot(u, u) < dot(d, d) ? u : d));
  return dot(n, u_eye.xyz - p) < 0.0 ? -n : n;
}

// --- The probes, as in pbr.frag (probes.rs `Probes::irradiance`). ---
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
// --- end of the probes ---

// ibl_pyramid.rs `oct_pyramid_mip_rect`: returns vec3(x0, y0, inner).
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

// ibl.rs `SkyIbl::sample_prefiltered`: trilinear octahedral sky pyramid lookup.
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

vec3 baked_weight(int k) {
  if (k == 0) return u_bakedWeight0.rgb;
  if (k == 1) return u_bakedWeight1.rgb;
  if (k == 2) return u_bakedWeight2.rgb;
  if (k == 3) return u_bakedWeight3.rgb;
  if (k == 4) return u_bakedWeight4.rgb;
  if (k == 5) return u_bakedWeight5.rgb;
  if (k == 6) return u_bakedWeight6.rgb;
  return u_bakedWeight7.rgb;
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

// reflection_probes.rs `ReflectionProbes::sample`: returns vec4(radiance.rgb, coverage).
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

vec3 baked_reflection(vec3 p, vec3 rDir, float rough) {
  vec3 dir = box_parallax_dir(p, normalize(rDir), u_bakedBoxMin.xyz, u_bakedBoxMax.xyz, u_bakedReflPos.xyz);
  float mMax = max(u_bakedParams.z - 1.0, 0.0);
  float lod = clamp(rough, 0.0, 1.0) * mMax;
  float m0 = floor(lod);
  float m1 = min(m0 + 1.0, mMax);
  float frac = lod - m0;
  vec2 size = vec2(textureSize(u_bakedAtlas, 0).xy);
  float inner = max(u_bakedParams.w, 2.0);
  float tile = max(u_bakedReflPos.w, inner + 2.0);
  float reflY0 = u_bakedVolCounts.w;
  vec2 oct = oct_encode(dir) * 0.5 + 0.5;
  vec2 uv0 = vec2(m0 * tile + 1.0 + oct.x * inner, reflY0 + 1.0 + oct.y * inner) / size;
  vec2 uv1 = vec2(m1 * tile + 1.0 + oct.x * inner, reflY0 + 1.0 + oct.y * inner) / size;
  vec3 sum = vec3(0.0);
  int count = int(u_bakedParams.x + 0.5);
  for (int k = 0; k < MAX_LIGHTS; k++) {
    if (k >= count) break;
    vec3 w = baked_weight(k);
    if (w.r <= 0.0 && w.g <= 0.0 && w.b <= 0.0) continue;
    vec3 c0 = textureLod(u_bakedAtlas, vec3(uv0, float(k)), 0.0).rgb;
    vec3 c1 = textureLod(u_bakedAtlas, vec3(uv1, float(k)), 0.0).rgb;
    sum += w * mix(c0, c1, frac);
  }
  return sum;
}

// screen_gi.rs `contact_shadow_visibility`: short fixed-step screen-space ray
// march toward the dominant shadow-casting light, grounding objects at seams.
float contact_shadow_ray(vec3 p, vec3 n, vec3 lDir, float jitter) {
  float maxDist = max(u_contactShadow.x, 0.02);
  float thickness = max(u_contactShadow.y, 0.01);
  vec3 o = p + n * 0.005;
  vec4 c0 = u_viewProj * vec4(o, 1.0);
  vec4 c1 = u_viewProj * vec4(o + lDir * maxDist, 1.0);
  float vis = 1.0;
  for (int i = 0; i < CONTACT_STEPS; i++) {
    float frac = (float(i) + 0.35 + 0.65 * jitter) / float(CONTACT_STEPS);
    vec4 c = mix(c0, c1, frac);
    if (c.w <= 0.0) break;
    float invW = 1.0 / c.w;
    vec2 quv = c.xy * invW * 0.5 + 0.5;
    if (any(lessThan(quv, vec2(0.0))) || any(greaterThan(quv, vec2(1.0)))) break;
    float zd = textureLod(u_src2, quv, 0.0).r;
    if (zd >= 1.0) continue;
    float rayDepth = c.z * invW * 0.5 + 0.5;
    if (rayDepth > zd + 1e-5) {
      float t = maxDist * frac;
      vec3 q = o + lDir * t;
      float behind = length(q - u_eye.xyz) - length(world_at(quv) - u_eye.xyz);
      if (behind > 0.004 && behind < thickness + 0.15 * t) {
        vec2 edge = min(quv, 1.0 - quv);
        float screenFade = smoothstep(0.0, 0.04, min(edge.x, edge.y));
        float endFade = smoothstep(1.0, 0.65, frac);
        vis = min(vis, 1.0 - u_contactShadow.z * screenFade * endFade);
        if (vis <= 0.05) break;
      }
    }
  }
  return vis;
}

float contact_shadow_factor(vec3 p, vec3 n, float jitter) {
  if (u_contactShadow.w < 0.5 || u_lightCount <= 0) return 1.0;
  float bestW = 0.0;
  vec3 bestDir = vec3(0.0);
  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 lp = u_lights[i * 4];
    vec4 lc = u_lights[i * 4 + 1];
    vec4 lk = u_lights[i * 4 + 3];
    // Only march toward lights that cast shadows (slot + 1 > 0).
    if (lk.z < 0.5) continue;
    vec3 lDir;
    float w;
    if (lp.w < 0.5) {
      lDir = normalize(lp.xyz);
      w = lc.w;
    } else {
      vec3 toL = lp.xyz - p;
      float d2 = max(dot(toL, toL), 1e-4);
      lDir = toL * inversesqrt(d2);
      w = lc.w / d2;
    }
    float nl = dot(n, lDir);
    if (nl <= 0.02 || w <= 0.0) continue;
    w *= nl;
    if (w > bestW) {
      bestW = w;
      bestDir = lDir;
    }
  }
  return bestW > 0.0 ? contact_shadow_ray(p, n, bestDir, jitter) : 1.0;
}

// What the surface at uv sends toward us: its direct light plus its
// occluded diffuse indirect light.
vec3 lit_at(vec2 uv) {
  float ao = u_gi.y > 0.0 ? textureLod(u_src3, uv, 0.0).r : 1.0;
  return textureLod(u_src0, uv, 0.0).rgb + textureLod(u_src4, uv, 0.0).rgb * ao;
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec4 light = textureLod(u_src0, uv, 0.0);
  vec4 surface = textureLod(u_src1, uv, 0.0);
  float depth = textureLod(u_src2, uv, 0.0).r;
  vec4 aoData = u_gi.y > 0.0 ? textureLod(u_src3, uv, 0.0) : vec4(1.0, 0.0, 0.0, 0.0);
  float ao = aoData.r;
  vec3 bentN = aoData.gba;
  if (depth >= 1.0) {
    o_color = vec4(light.rgb + textureLod(u_src4, uv, 0.0).rgb * ao, light.a);
    return;
  }
  vec3 p = world_at(uv);
  vec3 n = normal_at(uv, p);
  float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
  vec4 t4 = textureLod(u_src4, uv, 0.0);
  bool selfShaded = surface.a <= 0.0 && t4.a <= 0.0;
  float contactVis = selfShaded ? 1.0 : contact_shadow_factor(p, n, jitter);
  vec3 color = light.rgb * contactVis + t4.rgb * ao;
  if (max(surface.r, max(surface.g, surface.b)) <= 0.0) {
    o_color = vec4(color, light.a);
    return;
  }
  vec3 v = normalize(u_eye.xyz - p);
  float rough = surface.a;
  vec3 nRefl = n;
  if (u_weatherAnim.x > 0.0 && rough < 0.045 && n.y > 0.90) {
    float rippleW = (1.0 - smoothstep(0.02, 0.045, rough)) * smoothstep(0.90, 0.98, n.y);
    vec3 ripN = ssr_puddle_ripple_normal(p.xz, u_weatherAnim.y, u_weatherAnim.x);
    nRefl = normalize(mix(n, ripN, rippleW));
  }
  float nv = clamp(dot(nRefl, v), 0.0, 1.0);
  vec3 r = reflect(-v, nRefl);

  // Three-tier specular environment stand-in:
  //   1. SSR (screen-space ray march with roughness- and view-facing-aware fade)
  //   2. Local reflection probes (baked or live box-parallax GGX pyramids)
  //   3. High-resolution 256^2 prefiltered GGX sky IBL (or irradiance fallback)
  bool useBakedRefl = u_bakedParams.x > 0.5 && u_bakedParams.z > 0.5;
  bool useSkyIbl = u_skySh6.w > 0.5 && u_skyIblParams.x > 0.5 && (u_skyIblParams.w > 0.5 || !probe_covers(p));
  vec3 distantEnv;
  if (useSkyIbl) {
    distantEnv = sample_sky_ibl(r, rough) * u_exposure;
  } else {
    vec3 e = probe_covers(p) ? probe_irradiance(p, r) : vec3(u_ambient);
    distantEnv = e / PI * u_exposure;
  }
  vec3 reflected;
  if (useBakedRefl) {
    reflected = baked_reflection(p, r, rough) * u_exposure;
  } else if (u_reflProbeParams.x > 0.5) {
    vec4 rp = sample_live_refl_probes(p, r, rough);
    float metalEst = smoothstep(0.15, 0.5, max(surface.r, max(surface.g, surface.b)));
    float rpWeight = rp.a * (1.0 - rough * rough * (1.0 - metalEst));
    reflected = mix(distantEnv, rp.rgb * u_exposure, rpWeight);
  } else {
    reflected = distantEnv;
  }

  // Smooth roughness-aware and back-facing fade from SSR into local probes/sky.
  float ssrFade = (1.0 - smoothstep(0.20, 0.65, rough)) * (1.0 - smoothstep(0.75, 0.98, dot(r, v)));
  if (u_gi.w > 0.5 && ssrFade > 1e-3) {
    float far = u_gi.z;
    vec3 o = p + n * 0.02;
    vec4 rc0 = u_viewProj * vec4(o, 1.0);
    vec4 rc1 = u_viewProj * vec4(o + r * far, 1.0);
    float before = 0.0;
    float hitT = -1.0;
    for (int i = 0; i < MARCH; i++) {
      // Steps grow with distance: fine near the surface, coarse far away.
      float s = (float(i) + jitter) / float(MARCH);
      float frac = s * s;
      float t = far * frac;
      vec4 c = mix(rc0, rc1, frac);
      if (c.w <= 0.0) break;
      float invW = 1.0 / c.w;
      vec2 quv = c.xy * invW * 0.5 + 0.5;
      if (any(lessThan(quv, vec2(0.0))) || any(greaterThan(quv, vec2(1.0)))) break;
      float zd = textureLod(u_src2, quv, 0.0).r;
      if (zd < 1.0 && (c.z * invW * 0.5 + 0.5) > zd) {
        vec3 q = o + r * t;
        float behind = length(q - u_eye.xyz) - length(world_at(quv) - u_eye.xyz);
        if (behind > 0.0 && behind < 0.15 + 0.08 * t) {
          // Bisect between the last step in front and this one.
          float lo = before;
          float hi = t;
          for (int k = 0; k < REFINE; k++) {
            float mid = 0.5 * (lo + hi);
            vec4 mc = mix(rc0, rc1, mid / far);
            vec2 muv = mc.xy / mc.w * 0.5 + 0.5;
            vec3 m = o + r * mid;
            if (length(m - u_eye.xyz) > length(world_at(muv) - u_eye.xyz)) hi = mid; else lo = mid;
          }
          hitT = hi;
          break;
        }
      }
      before = t;
    }
    if (hitT > 0.0) {
      vec4 hc = u_viewProj * vec4(o + r * hitT, 1.0);
      vec2 huv = hc.xy / hc.w * 0.5 + 0.5;
      // Rougher surfaces, and longer rays, blur what they reflect.
      vec2 blur = rough * hitT * 0.06 / max(hc.w, 1e-3) * vec2(u_pass.z / u_pass.w, 1.0);
      vec3 seen = lit_at(huv) * 0.4
        + (lit_at(huv + vec2(blur.x, 0.0)) + lit_at(huv - vec2(blur.x, 0.0))
         + lit_at(huv + vec2(0.0, blur.y)) + lit_at(huv - vec2(0.0, blur.y))) * 0.15;
      // Trust the hit less near the screen's edge, near the march's end,
      // and on rougher or back-facing surfaces.
      vec2 edge = min(huv, 1.0 - huv);
      float trust = smoothstep(0.0, 0.08, min(edge.x, edge.y))
        * (1.0 - smoothstep(0.7 * far, far, hitT))
        * ssrFade;
      reflected = mix(reflected, seen, trust);
    }
  }

  // Specular occlusion (Lagarde) + geometric horizon + GTAO bent-normal horizon occlusion.
  float so = clamp(pow(max(nv + ao, 1e-4), exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);
  float horiz = clamp(1.0 + 1.3 * dot(r, n), 0.0, 1.0);
  horiz *= horiz;
  float bnLen = length(bentN);
  float bnOcc = 1.0;
  if (u_gi.y > 0.0 && bnLen > 0.01) {
    float cosCone = 1.0 - clamp(ao, 0.0, 1.0);
    float width = 0.15 + 0.35 * clamp(rough, 0.0, 1.0);
    bnOcc = mix(0.25, 1.0, smoothstep(cosCone - width, cosCone, dot(r, bentN / bnLen)));
  }
  color += surface.rgb * reflected * so * horiz * bnOcc;
  o_color = vec4(min(color, vec3(60000.0)), light.a);
}
