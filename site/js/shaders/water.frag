#version 300 es
// Dedicated flight-simulator ocean water fragment shader (Program::Ocean).
//
// Evaluates per-pixel multi-cascade wave slopes and LEAN/Toksvig normal
// variance from the half-float RGBA16F (or legacy RGBA8) cascade atlas,
// transferring attenuated distant cascade variance + Cox-Munk wind slope
// variance into GGX roughness for a shimmer-free horizon. Shades water with
// exact dielectric Fresnel (IOR 1.333) against the prefiltered Sky IBL and
// live reflection probes, backlit wave-crest subsurface scattering, Pope & Fry
// Beer-Lambert depth absorption near shore, and multi-scale textured foam
// driven by persistent/decaying Jacobian foam.
precision highp float;

const float PI = 3.14159265358979;
const float WATER_F0 = 0.02037; // ((1.333 - 1) / (1.333 + 1))^2
const vec3 SIGMA_A = vec3(0.430783, 0.072571, 0.040822); // Pope & Fry (1997)
const int MAX_LIGHTS = 8;

uniform vec4 u_color;
uniform vec4 u_surface;        // x roughness, y metallic, z transmission, w ior
uniform vec4 u_eye;
uniform float u_exposure;
uniform float u_ambient;
uniform float u_linearOut;
uniform vec4 u_lights[32];
uniform int u_lightCount;

uniform vec4 u_oceanCascade;   // xyz = 1/patch_size[0..3], w = 1/patch_size[3] (<1) or legacy N
uniform vec4 u_oceanScale;     // x = max_disp_xz, y = max_height, z = choppiness, w = foam_strength
uniform vec4 u_oceanWater;     // rgb = Beer-Lambert deep/lake water body, a = depth (m)
uniform vec4 u_weatherSurface; // xyzw = measured per-cascade slope variance E[sx^2 + sz^2]
uniform vec4 u_weatherSnow;    // x = shore_slope, y = shore_z, w = crest_sss
uniform vec4 u_weatherAnim;    // x = wind_speed, y = sim_time, z = wind_dir, w = flags

uniform vec4 u_skySh0;
uniform vec4 u_skySh1;
uniform vec4 u_skySh2;
uniform vec4 u_skySh3;
uniform vec4 u_skySh4;
uniform vec4 u_skySh5;
uniform vec4 u_skySh6;         // xyz c22, w active (>0.5)
uniform vec4 u_skyIblParams;   // x mip_count, y top_inner, z tile_size, w outdoor
uniform vec4 u_cloudShadow;    // xy anchor xz, z inv_span, w active (>0.5)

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

uniform mat4 u_shadowMat[4];
uniform vec4 u_shadowParams[4];
uniform mat4 u_shadowCascadeMat1;
uniform mat4 u_shadowCascadeMat2;
uniform vec4 u_shadowCascadeSplits;
uniform vec4 u_shadowCascadeTexels;
uniform vec4 u_shadowCascadeDir;
uniform highp sampler2DArray u_shadowMaps;
uniform sampler2D u_albedoMap;     // unit 0: 256^2 seamless cellular foam texture
uniform sampler2D u_metalRoughMap; // unit 1: fallback ORM map
uniform sampler2D u_normalMap;     // unit 2: fallback detail normal map
uniform sampler2D u_skyIbl;        // unit 5: prefiltered GGX sky mip pyramid
uniform sampler2D u_reflProbes;    // unit 6: live local reflection probes
uniform sampler2D u_heightMap;     // unit 11: 4N x 2N half-float (or 3N x 2N RGBA8) cascade atlas
uniform sampler2D u_projMap;       // unit 12: optional cloud shadow map

in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_tangent; // x = disp_y, y = vert_foam, z = dist, w = vert_var
in vec4 v_tint;
in vec2 v_uv2;     // exact world_xz in metres

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

int mod_pos(int a, int m) {
  int r = a % m;
  return r < 0 ? r + m : r;
}

float shore_curve(float x) {
  return 3.2 * sin(x * 0.042) + 1.4 * cos(x * 0.095);
}

vec2 oct_encode(vec3 d) {
  d /= abs(d.x) + abs(d.y) + abs(d.z);
  vec2 p = d.xy;
  if (d.z < 0.0) p = (1.0 - abs(p.yx)) * vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
  return p;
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

vec3 sky_sh_irradiance(vec3 n) {
  vec4 v = vec4(n, 1.0);
  vec3 l01 = vec3(dot(u_skySh0, v), dot(u_skySh1, v), dot(u_skySh2, v));
  vec4 vb = n.xyzz * n.yzzx;
  vec3 l2 = vec3(dot(u_skySh3, vb), dot(u_skySh4, vb), dot(u_skySh5, vb));
  float vc = n.x * n.x - n.y * n.y;
  return max(l01 + l2 + u_skySh6.rgb * vc, vec3(0.0));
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

float fetch_water_shadow(int s, ivec2 tc) {
  return texelFetch(u_shadowMaps, ivec3(tc, s), 0).r;
}

float compare_water_shadow_2d(int s, vec2 uv, ivec2 origin, int dim, float refDist) {
  if (any(lessThan(uv, vec2(0.002))) || any(greaterThan(uv, vec2(0.998)))) return 1.0;
  vec2 p = uv * float(dim) - 0.5;
  ivec2 i0 = ivec2(floor(p));
  vec2 f = p - vec2(i0);
  ivec2 hi = ivec2(dim - 1);
  ivec2 c0 = clamp(i0, ivec2(0), hi) + origin;
  ivec2 c1 = clamp(i0 + ivec2(1), ivec2(0), hi) + origin;
  float b00 = fetch_water_shadow(s, ivec2(c0.x, c0.y)) < refDist ? 0.0 : 1.0;
  float b10 = fetch_water_shadow(s, ivec2(c1.x, c0.y)) < refDist ? 0.0 : 1.0;
  float b01 = fetch_water_shadow(s, ivec2(c0.x, c1.y)) < refDist ? 0.0 : 1.0;
  float b11 = fetch_water_shadow(s, ivec2(c1.x, c1.y)) < refDist ? 0.0 : 1.0;
  return mix(mix(b00, b10, f.x), mix(b01, b11, f.x), f.y);
}

// Exact linear-distance sun shadow lookup matching shadow.rs & pbr.frag
// (supports both single sun map and 3-cascade 2x2 quadrant shadow maps).
float water_shadow_sun(int slot, vec3 worldP, vec3 n, vec3 l) {
  if (slot < 0 || slot >= 4) return 1.0;
  vec4 prm = u_shadowParams[slot];
  if (prm.w < 1.0) return 1.0;
  bool cascaded = u_shadowCascadeSplits.w > 0.5 && int(u_shadowCascadeSplits.w - 0.5) == slot;
  int dim = cascaded ? int(u_shadowCascadeTexels.w + 0.5) : int(prm.w + 0.5);
  int ci = 0;
  if (cascaded) {
    float viewDepth = dot(worldP - u_eye.xyz, u_shadowCascadeDir.xyz);
    ci = viewDepth <= u_shadowCascadeSplits.x ? 0 : (viewDepth <= u_shadowCascadeSplits.y ? 1 : 2);
  }
  mat4 cm = (!cascaded || ci == 0) ? u_shadowMat[slot] : (ci == 1 ? u_shadowCascadeMat1 : u_shadowCascadeMat2);
  ivec2 origin = (!cascaded || ci == 0) ? ivec2(0, 0) : (ci == 1 ? ivec2(dim, 0) : ivec2(0, dim));
  float texel = cascaded
    ? (ci == 0 ? u_shadowCascadeTexels.x : (ci == 1 ? u_shadowCascadeTexels.y : u_shadowCascadeTexels.z))
    : prm.x;
  float nl = clamp(dot(n, l), 0.0, 1.0);
  float sinTheta = sqrt(max(1.0 - nl * nl, 0.0));
  vec3 p = worldP + n * (texel * (1.8 + 2.2 * sinTheta));
  float dr = -dot(p, l);
  float slope = min(sinTheta / max(nl, 0.08), 4.0);
  float bias = texel * (1.0 + 1.4 * slope);
  vec4 clip = cm * vec4(p, 1.0);
  if (clip.w <= 0.0) return 1.0;
  vec2 uv = clip.xy / clip.w * 0.5 + 0.5;
  return compare_water_shadow_2d(slot, uv, origin, dim, dr - bias);
}

float ggx_d(float nh, float a) {
  float a2 = a * a;
  float d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / (PI * max(d * d, 1e-7));
}

float smith_v(float nv, float nl, float a) {
  float a2 = a * a;
  float gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  float gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / max(gv + gl, 1e-6);
}

float schlick_fresnel(float f0, float cosTheta) {
  float m = clamp(1.0 - cosTheta, 0.0, 1.0);
  float m2 = m * m;
  return f0 + (1.0 - f0) * m2 * m2 * m;
}

// Per-pixel bilinear fetch of half-float cascade slope (sx, sz), second moment s2,
// persistent foam (top half a) and instantaneous crest foam (bottom half a).
void sample_cascade_px_f16(
  vec2 world_xz,
  int cascade,
  float inv_size,
  float n_f,
  int n_i,
  out vec2 slope,
  out float lean_var,
  out float pers_foam,
  out float inst_foam
) {
  vec2 uv = fract(world_xz * inv_size);
  vec2 f = uv * n_f;
  int x0 = mod_pos(int(floor(f.x)), n_i);
  int z0 = mod_pos(int(floor(f.y)), n_i);
  int x1 = (x0 + 1) % n_i;
  int z1 = (z0 + 1) % n_i;
  float tx = fract(f.x);
  float tz = fract(f.y);
  int x_off = cascade * n_i;

  vec4 s00 = texelFetch(u_heightMap, ivec2(x_off + x0, n_i + z0), 0);
  vec4 s10 = texelFetch(u_heightMap, ivec2(x_off + x1, n_i + z0), 0);
  vec4 s01 = texelFetch(u_heightMap, ivec2(x_off + x0, n_i + z1), 0);
  vec4 s11 = texelFetch(u_heightMap, ivec2(x_off + x1, n_i + z1), 0);
  vec4 sf = mix(mix(s00, s10, tx), mix(s01, s11, tx), tz);

  float p00 = texelFetch(u_heightMap, ivec2(x_off + x0, z0), 0).a;
  float p10 = texelFetch(u_heightMap, ivec2(x_off + x1, z0), 0).a;
  float p01 = texelFetch(u_heightMap, ivec2(x_off + x0, z1), 0).a;
  float p11 = texelFetch(u_heightMap, ivec2(x_off + x1, z1), 0).a;

  slope = sf.xy;
  lean_var = max(sf.z - dot(sf.xy, sf.xy), 0.0);
  pers_foam = mix(mix(p00, p10, tx), mix(p01, p11, tx), tz);
  inst_foam = sf.a;
}

float srgb_ch(float c) {
  c = max(c, 0.0);
  return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

vec3 srgb(vec3 c) {
  return vec3(srgb_ch(c.r), srgb_ch(c.g), srgb_ch(c.b));
}

void main() {
  vec3 toEye = u_eye.xyz - v_world;
  float dist = length(toEye);
  vec3 v = toEye / max(dist, 1e-4);

  int flags = int(u_weatherAnim.w + 0.5);
  bool is_float = (flags & 1) != 0;
  bool has_foam_tex = (flags & 2) != 0;
  float wind_speed = u_weatherAnim.x;
  float sim_time = u_weatherAnim.y;
  float wind_dir = u_weatherAnim.z;
  float shore_slope = u_weatherSnow.x;
  float shore_z = u_weatherSnow.y;
  float crest_sss_str = u_weatherSnow.w > 0.0 ? u_weatherSnow.w : 0.85;

  vec2 world_xz = v_uv2;
  float fp = clamp(max(length(dFdx(world_xz)), length(dFdy(world_xz))), 0.001, 400.0);

  vec2 total_slope = vec2(0.0);
  float lean_var = 0.0;
  float distant_var = 0.0;
  float foam_pers = 0.0;
  float foam_inst = 0.0;

  if (is_float) {
    ivec2 dims = textureSize(u_heightMap, 0);
    int n_i = max(dims.y / 2, 4);
    int num_c = clamp(dims.x / n_i, 1, 4);
    float n_f = float(n_i);
    bool has_c4 = num_c >= 4 && u_oceanCascade.w > 0.0 && u_oceanCascade.w < 1.0;

    float inv_s[4];
    inv_s[0] = u_oceanCascade.x;
    inv_s[1] = u_oceanCascade.y;
    inv_s[2] = u_oceanCascade.z;
    inv_s[3] = has_c4 ? u_oceanCascade.w : 0.0;

    float cell0 = 1.0 / max(inv_s[0] * n_f, 1e-5);
    float cell1 = 1.0 / max(inv_s[1] * n_f, 1e-5);
    float cell2 = 1.0 / max(inv_s[2] * n_f, 1e-5);
    float cell3 = has_c4 ? (1.0 / max(inv_s[3] * n_f, 1e-5)) : 1.0;

    float w[4];
    w[0] = smoothstep(3800.0, 750.0, dist) * smoothstep(cell0 * 3.8, cell0 * 0.9, fp);
    w[1] = (num_c >= 2) ? (smoothstep(1050.0, 200.0, dist) * smoothstep(cell1 * 3.4, cell1 * 0.85, fp)) : 0.0;
    w[2] = (num_c >= 3) ? (smoothstep(320.0, 60.0, dist) * smoothstep(cell2 * 3.0, cell2 * 0.8, fp)) : 0.0;
    w[3] = has_c4 ? (smoothstep(105.0, 18.0, dist) * smoothstep(cell3 * 2.8, cell3 * 0.75, fp)) : 0.0;

    float c_var[4];
    c_var[0] = u_weatherSurface.x;
    c_var[1] = u_weatherSurface.y;
    c_var[2] = u_weatherSurface.z;
    c_var[3] = u_weatherSurface.w;

    for (int ci = 0; ci < 4; ci++) {
      if (ci >= num_c) break;
      float wc = w[ci];
      if (wc > 0.002 && inv_s[ci] > 0.0) {
        vec2 sc;
        float vc, pc, ic;
        sample_cascade_px_f16(world_xz, ci, inv_s[ci], n_f, n_i, sc, vc, pc, ic);
        total_slope += sc * wc;
        lean_var += vc * wc;
        foam_pers += pc * wc;
        foam_inst += ic * wc;
      }
      // Transfer unresolved cascade slope variance into microfacet roughness.
      distant_var += (1.0 - wc) * c_var[ci];
    }

    // Subtle high-frequency wind-capillary micro-ripples up close (smoothly filtered out before aliasing).
    float cap_fade = smoothstep(38.0, 6.0, dist) * smoothstep(0.18, 0.03, fp) * clamp(wind_speed / 12.0, 0.15, 1.0);
    if (cap_fade > 0.002) {
      float cw = cos(wind_dir);
      float sw = sin(wind_dir);
      vec2 wuv = vec2(world_xz.x * cw + world_xz.y * sw, -world_xz.x * sw + world_xz.y * cw);
      float ph1 = wuv.x * 7.2 + wuv.y * 2.3 - sim_time * 3.1;
      float ph2 = wuv.x * 11.4 - wuv.y * 5.8 - sim_time * 4.2;
      vec2 cap_s = vec2(cos(ph1) * 0.022 + cos(ph2) * 0.015, sin(ph1) * 0.016 - sin(ph2) * 0.014);
      total_slope += cap_s * cap_fade;
    }
  } else {
    // Legacy RGBA8 3-cascade ocean (e.g. hurricane tropical sea): use vertex normal + detail normal.
    vec3 vn = normalize(v_normal);
    total_slope = vn.xz / max(vn.y, 0.14);
    float det_fade = smoothstep(220.0, 25.0, dist);
    vec3 dn = texture(u_normalMap, v_uv).xyz * 2.0 - 1.0;
    total_slope += dn.xy * (0.45 * det_fade);
    distant_var = (1.0 - det_fade) * 0.06;
    foam_pers = v_tangent.y;
    foam_inst = v_tangent.y;
  }

  // Coastal beach shoaling depth and shoreline wave softening.
  float local_depth = u_oceanWater.a;
  float shore_foam = 0.0;
  if (shore_slope > 0.0) {
    float c_off = shore_curve(world_xz.x);
    float raw_d = (world_xz.y - shore_z + c_off) * shore_slope;
    float spit_end = smoothstep(-32.0, -82.0, world_xz.x);
    float back_open = smoothstep(-1.4, -3.4, raw_d);
    float open_sea = clamp(max(spit_end, back_open), 0.0, 1.0);
    local_depth = mix(max(0.02, raw_d), max(u_oceanWater.a, 18.0), open_sea);
    float shore_damp = smoothstep(0.0, 1.6, local_depth);
    total_slope *= mix(0.22, 1.0, shore_damp);
    // Gentle lacy swash line right where shallow water laps onto wet sand.
    float swash_band = smoothstep(-0.08, 0.05, raw_d) * (1.0 - smoothstep(0.05, 0.68, raw_d)) * (1.0 - spit_end);
    float swash_wave = 0.68 + 0.32 * sin(world_xz.x * 0.42 + sim_time * 1.4)
                     + 0.14 * cos(world_xz.x * 0.95 - sim_time * 0.9);
    shore_foam = clamp(swash_band * swash_wave * 1.05, 0.0, 1.0);
  }

  vec3 n = normalize(vec3(total_slope.x, 1.0, total_slope.y));
  if (dot(n, v) < 0.02) {
    n = normalize(mix(n, vec3(0.0, 1.0, 0.0), clamp(0.06 - dot(n, v), 0.0, 0.5)));
  }
  float nv = clamp(dot(n, v), 0.005, 1.0);

  // LEAN + Toksvig + screen-space normal derivative + Cox-Munk horizon anti-aliasing.
  vec3 dndx = dFdx(n);
  vec3 dndy = dFdy(n);
  float deriv_var = clamp(0.32 * (dot(dndx, dndx) + dot(dndy, dndy)), 0.0, 0.35);
  float cox_munk = 0.003 + 0.00512 * max(wind_speed, 2.0);
  float horiz_blend = clamp(smoothstep(90.0, 1350.0, dist) + (1.0 - smoothstep(0.02, 0.22, nv)) * 0.55, 0.0, 1.0);
  float total_var = clamp(
    lean_var * 0.65 + distant_var * 0.62 + deriv_var + cox_munk * horiz_blend,
    0.0,
    0.68
  );
  float base_r = clamp(u_surface.x, 0.032, 0.35);
  float a_base = base_r * base_r;
  float alpha_water = clamp(sqrt(a_base * a_base + 1.85 * total_var), 0.0018, 0.82);
  float r_water = sqrt(alpha_water);

  // Textured multi-scale persistent & decaying whitecap foam with wind-aligned streaks.
  float foam_raw = clamp(foam_pers * u_oceanScale.w, 0.0, 1.4);
  float foam_core_raw = clamp(foam_inst * u_oceanScale.w, 0.0, 1.4);
  float foam_mask = 0.0;
  float foam_relief = 0.5;

  if (has_foam_tex) {
    float cw = cos(wind_dir);
    float sw = sin(wind_dir);
    vec2 wind_xz = vec2(world_xz.x * cw + world_xz.y * sw, -world_xz.x * sw + world_xz.y * cw);
    vec2 macro_uv = vec2(wind_xz.x * 0.045 - sim_time * 0.008, wind_xz.y * 0.085);
    vec2 micro_uv = world_xz * 0.34 + total_slope * 0.10;
    vec4 f_macro = texture(u_albedoMap, macro_uv);
    vec4 f_micro = texture(u_albedoMap, micro_uv);

    float web = f_macro.r * 0.52 + f_micro.r * 0.48;
    float streak_w = smoothstep(9.0, 16.0, wind_speed);
    float pattern = mix(web, max(web, f_macro.b * 0.72 + f_micro.r * 0.28), streak_w * 0.55);

    // Distance AA on fine foam texture so distant foam never sparkles or aliases.
    float foam_aa = smoothstep(35.0, 420.0, dist);
    float lacy = smoothstep(
      clamp(0.76 - foam_raw * 0.88, 0.04, 0.78),
      clamp(0.94 - foam_raw * 0.65, 0.24, 0.96),
      pattern
    ) * smoothstep(0.03, 0.20, foam_raw);
    float core = smoothstep(0.10, 0.55, foam_core_raw * (0.62 + 0.72 * f_micro.g));
    float near_foam = max(lacy, core);
    float far_foam = smoothstep(0.10, 0.68, foam_raw) * 0.78;
    foam_mask = clamp(mix(near_foam, far_foam, foam_aa), 0.0, 1.0);

    if (shore_foam > 0.01) {
      float swash_tex = smoothstep(0.20, 0.68, f_micro.r * 0.58 + f_macro.g * 0.42 + shore_foam * 0.62);
      foam_mask = clamp(max(foam_mask, shore_foam * swash_tex), 0.0, 1.0);
    }
    foam_relief = f_micro.a;
  } else {
    foam_mask = clamp(smoothstep(0.08, 0.58, foam_raw) + shore_foam, 0.0, 1.0);
  }

  // Locate dominant directional sun light for crest SSS, depth seabed light & sun glitter.
  vec3 sun_dir = vec3(0.0, 0.35, -0.93);
  vec3 sun_col = vec3(1.0, 0.9, 0.78);
  float sun_lux = 0.0;
  int sun_slot = -1;
  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 lp = u_lights[i * 4];
    vec4 lc = u_lights[i * 4 + 1];
    vec4 lk = u_lights[i * 4 + 3];
    if (int(lp.w + 0.5) == 0 && lc.w > sun_lux) {
      sun_dir = normalize(lp.xyz);
      sun_col = lc.rgb;
      sun_lux = lc.w;
      sun_slot = int(lk.z + 0.5) - 1;
    }
  }

  // Depth-based Pope & Fry Beer-Lambert water absorption colour.
  vec3 water_body = u_oceanWater.rgb;
  if (shore_slope > 0.0) {
    float sun_y = max(sun_dir.y, 0.22);
    float path_m = local_depth * (1.0 / max(nv, 0.32) + 1.0 / sun_y);
    vec3 trans = exp(-SIGMA_A * path_m);
    // Sunlit sandy seabed with gentle shallow-water caustic shimmer.
    float caust_fade = (1.0 - smoothstep(0.3, 4.5, local_depth)) * smoothstep(220.0, 12.0, dist);
    float caust = 0.5 + 0.5 * sin(world_xz.x * 2.1 + world_xz.y * 1.7 + sim_time * 1.8)
                            * cos(world_xz.x * 1.5 - world_xz.y * 2.4 - sim_time * 1.4);
    vec3 sand_bed = vec3(0.68, 0.59, 0.43) * (1.0 + 0.26 * caust * caust_fade);
    vec3 shallow_scatter = vec3(0.015, 0.19, 0.23);
    vec3 deep_body = vec3(0.008, 0.052, 0.115);
    float bed_vis = exp(-local_depth * 0.10);
    vec3 refracted = sand_bed * trans + shallow_scatter * (1.0 - trans) * 0.55;
    water_body = mix(deep_body, refracted, bed_vis);
  }

  // Sky IBL diffuse irradiance + prefiltered GGX specular environment (+ live reflection probes).
  bool use_sky_ibl = u_skySh6.w > 0.5;
  vec3 irradiance = use_sky_ibl ? sky_sh_irradiance(n) : vec3(u_ambient);
  vec3 refl_dir = reflect(-v, n);
  // Prevent downward-grazing wave-face reflection rays from dipping into black below the horizon.
  vec3 sky_refl_dir = normalize(vec3(refl_dir.x, max(refl_dir.y, 0.003), refl_dir.z));
  vec3 env_refl = (use_sky_ibl && u_skyIblParams.x > 0.5)
    ? sample_sky_ibl(sky_refl_dir, r_water)
    : (irradiance / PI);
  if (u_reflProbeParams.x > 0.5) {
    vec4 rp = sample_live_refl_probes(v_world, refl_dir, r_water);
    env_refl = mix(env_refl, rp.rgb, rp.a * (1.0 - r_water * r_water));
  }

  // Exact dielectric water Fresnel attenuated smoothly under opaque whitecap foam.
  float fresnel = schlick_fresnel(WATER_F0, nv) * (1.0 - foam_mask * 0.88);
  vec3 spec_indirect = env_refl * fresnel;

  // Subsurface water body + diffuse sky scatter.
  vec3 diff_indirect = (1.0 - fresnel) * water_body * irradiance / PI;

  // Direct sunlight: water body bounce, backlit thin-crest subsurface scattering,
  // and energy-conserving GGX sun glitter path.
  vec3 nits = diff_indirect + spec_indirect;
  vec3 foam_col = vec3(0.91, 0.94, 0.98) * (0.86 + 0.18 * foam_relief);
  vec3 foam_nits = foam_col * irradiance / PI;

  float cloud_vis = 1.0;
  if (u_cloudShadow.w > 0.5) {
    vec2 cuv = (v_world.xz - u_cloudShadow.xy) * u_cloudShadow.z + 0.5;
    if (all(greaterThanEqual(cuv, vec2(0.0))) && all(lessThanEqual(cuv, vec2(1.0)))) {
      cloud_vis = textureLod(u_projMap, cuv, 0.0).r;
    }
  }

  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 lp = u_lights[i * 4];
    vec4 lc = u_lights[i * 4 + 1];
    vec4 lk = u_lights[i * 4 + 3];
    int kind = int(lp.w + 0.5);
    int slot = int(lk.z + 0.5) - 1;
    vec3 l;
    float e_in;
    if (kind == 0) {
      l = normalize(lp.xyz);
      e_in = lc.w * cloud_vis;
    } else {
      vec3 toL = lp.xyz - v_world;
      float d2 = max(dot(toL, toL), 1e-4);
      l = toL * inversesqrt(d2);
      e_in = lc.w / d2;
    }
    float vis = (kind == 0 && slot >= 0) ? water_shadow_sun(slot, v_world, n, l) : 1.0;
    float nl = max(dot(n, l), 0.0);
    vec3 e_l = lc.rgb * (e_in * vis);

    // Direct water body scattering + GGX specular sun highlight.
    if (nl > 0.0) {
      vec3 h = normalize(v + l);
      float nh = clamp(dot(n, h), 0.0, 1.0);
      float vh = clamp(dot(v, h), 0.0, 1.0);
      float f_vh = schlick_fresnel(WATER_F0, vh);
      float spec_lobe = ggx_d(nh, alpha_water) * smith_v(nv, nl, alpha_water) * f_vh;
      // Gently limit extreme sub-pixel specular spikes at the horizon for temporal stability.
      float spec_cap = mix(120.0, 14.0, horiz_blend);
      spec_lobe = min(spec_lobe, spec_cap);
      nits += ((1.0 - f_vh) * water_body / PI + vec3(spec_lobe)) * (nl * e_l);

      // Matte frothy foam diffuse + broad micro-rough specular.
      float f_spec = ggx_d(nh, 0.62) * smith_v(nv, nl, 0.62) * 0.04;
      foam_nits += (foam_col / PI + vec3(f_spec)) * (nl * e_l);
    }

    // Subsurface scattering through thin sunlit wave crests (especially vivid at low sun).
    if (kind == 0 && crest_sss_str > 0.0) {
      float crest_h = smoothstep(0.18, 0.90, v_tangent.x);
      float steep = smoothstep(0.04, 0.32, 1.0 - n.y);
      float crest_thin = clamp(crest_h * (0.30 + 1.20 * steep), 0.0, 1.40);
      // Forward scatter when viewing toward a low sun shining through a rising crest.
      vec3 back_h = normalize(l + n * 0.68);
      float fwd = pow(clamp(dot(v, -back_h), 0.0, 1.0), 2.1);
      float low_sun_boost = 1.0 + 2.4 * (1.0 - smoothstep(0.02, 0.34, l.y));
      float wrap_sun = clamp(dot(n, l) * 0.45 + 0.55, 0.0, 1.0);
      float grazing = pow(1.0 - nv, 2.0) * 0.30;
      vec3 sss_col = mix(
        vec3(0.015, 0.44, 0.36),
        vec3(0.055, 0.60, 0.50),
        clamp(1.0 - local_depth / 12.0, 0.0, 1.0)
      );
      float sss_phase = fwd * 4.4 * low_sun_boost + grazing * 0.32 + wrap_sun * 0.16;
      // Attenuate SSS smoothly toward the horizon so distant sea stays calm and natural.
      float sss_dist = smoothstep(230.0, 16.0, dist);
      float transmit = 1.0 - fresnel * 0.55;
      nits += sss_col * (crest_thin * sss_phase * crest_sss_str * sss_dist * transmit / PI) * e_l;
    }
  }

  vec3 final_nits = mix(nits, foam_nits, foam_mask);
  vec3 light = min(final_nits * u_exposure, vec3(60000.0));
  o_color = vec4(u_linearOut > 0.5 ? light : srgb(light), 1.0);
  o_emissive = vec4(0.0, 0.0, 0.0, 1.0);
  // Zero o_surface/o_indirect so depth-buffer SSR never streaks buoy reflections
  // or overrides per-pixel 4-cascade normals with coarse mesh depth normals.
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
