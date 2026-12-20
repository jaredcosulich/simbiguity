// Full physically based octahedral impostor fragment shader (WGSL port of impostor.frag).
@group(1) @binding(0) var t_albedo: texture_2d<f32>;
@group(1) @binding(2) var t_normal: texture_2d<f32>;
@group(1) @binding(3) var t_shadowMaps: texture_2d_array<f32>;
@group(1) @binding(5) var t_shadowCube0: texture_cube<f32>;
@group(1) @binding(6) var t_shadowCube1: texture_cube<f32>;
@group(1) @binding(7) var t_shadowCube2: texture_cube<f32>;
@group(1) @binding(8) var t_shadowCube3: texture_cube<f32>;
@group(1) @binding(10) var t_projMap: texture_2d<f32>;
@group(1) @binding(13) var t_probes: texture_2d<f32>;
@group(1) @binding(14) var t_skyIbl: texture_2d<f32>;
@group(1) @binding(15) var t_reflProbes: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const DIELECTRIC_F0: f32 = 0.04;
const MIN_ROUGHNESS: f32 = 0.045;
const MAX_LIGHTS: i32 = 8;
const MAX_FILTER_TEXELS: f32 = 24.0;
const MIN_FILTER_TEXELS: f32 = 1.5;
const BIAS_CONSTANT: f32 = 0.5;
const BIAS_SLOPE: f32 = 1.0;
const NORMAL_BIAS_BASE: f32 = 1.5;
const NORMAL_BIAS_SLOPE: f32 = 2.0;
const MAX_SLOPE: f32 = 4.0;
const NEAR: f32 = 0.02;
const NOTHING: f32 = 1.0e30;
const PCF_TAPS: i32 = 12;
const PROBE_INNER: f32 = 6.0;
const PROBE_TILE: f32 = 8.0;

const POISSON_12 = array<vec2<f32>, 12>(
  vec2<f32>( 0.204124,  0.000000), vec2<f32>(-0.260699,  0.238822), vec2<f32>( 0.039904, -0.454688), vec2<f32>( 0.328595,  0.428593),
  vec2<f32>(-0.603011, -0.106664), vec2<f32>( 0.571225, -0.363367), vec2<f32>(-0.191064,  0.710747), vec2<f32>(-0.364379, -0.701590),
  vec2<f32>( 0.790557,  0.288710), vec2<f32>(-0.822442,  0.339492), vec2<f32>( 0.396472, -0.847237), vec2<f32>( 0.292982,  0.934074),
);

struct FsIn {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(4) v_tint: vec4<f32>,
  @location(5) v_instRot: vec4<f32>,
  @location(6) v_viewRadius: vec4<f32>,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

fn qrot(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
  let t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

fn gl_mod(x: f32, y: f32) -> f32 {
  return x - y * floor(x / y);
}

fn oct_encode(d_in: vec3<f32>) -> vec2<f32> {
  let d = d_in / (abs(d_in.x) + abs(d_in.y) + abs(d_in.z));
  var p = d.xy;
  if (d.z < 0.0) {
    p = (1.0 - abs(p.yx)) * vec2<f32>(select(-1.0, 1.0, p.x >= 0.0), select(-1.0, 1.0, p.y >= 0.0));
  }
  return p;
}

fn probe_texel(i: f32, d: vec3<f32>, part: f32) -> vec4<f32> {
  let size = vec2<f32>(textureDimensions(t_probes));
  let cols = u.u_probeSpacing.w;
  var tile = vec2<f32>(gl_mod(i, cols), floor(i / cols)) * PROBE_TILE;
  tile.y += part * size.y * 0.5;
  let px = tile + 1.0 + (oct_encode(d) * 0.5 + 0.5) * PROBE_INNER;
  return textureSampleLevel(t_probes, s_linear_clamp, px / size, 0.0);
}

fn probe_covers(x: vec3<f32>) -> bool {
  if (u.u_probeCounts.w < 0.5) { return false; }
  let lo = u.u_probeOrigin.xyz - 0.5 * u.u_probeSpacing.xyz;
  let hi = u.u_probeOrigin.xyz + (u.u_probeCounts.xyz - 0.5) * u.u_probeSpacing.xyz;
  return all(x >= lo - vec3<f32>(1e-4)) && all(x <= hi + vec3<f32>(1e-4));
}

fn probe_irradiance(x: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
  let biased = x + n * u.u_probeOrigin.w;
  let counts = u.u_probeCounts.xyz;
  let c = clamp((biased - u.u_probeOrigin.xyz) / u.u_probeSpacing.xyz, vec3<f32>(0.0), counts - vec3<f32>(1.0));
  let base = clamp(floor(c), vec3<f32>(0.0), counts - vec3<f32>(2.0));
  let alpha = clamp(c - base, vec3<f32>(0.0), vec3<f32>(1.0));
  var sum = vec3<f32>(0.0);
  var total = 0.0;
  for (var k: i32 = 0; k < 8; k++) {
    let off = vec3<f32>(f32(k & 1), f32((k >> 1) & 1), f32((k >> 2) & 1));
    let g = base + off;
    let idx = g.x + counts.x * (g.y + counts.y * g.z);
    let probe = u.u_probeOrigin.xyz + g * u.u_probeSpacing.xyz;
    let tri = mix(vec3<f32>(1.0) - alpha, alpha, off);
    let toProbe = probe - x;
    let lt = length(toProbe);
    let dirTo = select(n, toProbe / lt, lt > 1e-9);
    let facing = (dot(dirTo, n) + 1.0) * 0.5;
    var w = facing * facing + 0.2;
    let fromProbe = biased - probe;
    let d = length(fromProbe);
    if (d > 1e-9) {
      let m = probe_texel(idx, fromProbe / d, 1.0).rg;
      if (d > m.x) {
        let variance = abs(m.y - m.x * m.x);
        let gap = d - m.x;
        let cheb = variance / max(variance + gap * gap, 1e-12);
        w *= max(cheb * cheb * cheb, 0.05);
      }
    }
    if (w < 0.2) { w = w * w * w / 0.04; }
    w = max(w * tri.x * tri.y * tri.z, 0.0);
    sum += w * probe_texel(idx, n, 0.0).rgb;
    total += w;
  }
  return select(vec3<f32>(0.0), sum / total, total > 1e-12);
}

fn sky_sh_irradiance(n: vec3<f32>) -> vec3<f32> {
  let n4 = vec4<f32>(n, 1.0);
  let x1 = vec3<f32>(dot(u.u_skySh0, n4), dot(u.u_skySh1, n4), dot(u.u_skySh2, n4));
  let vB = n.xyzz * n.yzzx;
  let x2 = vec3<f32>(dot(u.u_skySh3, vB), dot(u.u_skySh4, vB), dot(u.u_skySh5, vB));
  let vC = n.x * n.x - n.y * n.y;
  return max(x1 + x2 + u.u_skySh6.rgb * vC, vec3<f32>(0.0));
}

fn oct_pyramid_mip_rect(topInner: f32, mip: f32) -> vec3<f32> {
  if (mip < 0.5) { return vec3<f32>(0.0, 0.0, topInner); }
  let x0 = topInner + 2.0;
  var y0 = 0.0;
  for (var k: i32 = 1; k < 8; k++) {
    let fk = f32(k);
    let innerK = max(floor(topInner * exp2(-fk)), 4.0);
    if (fk < mip - 0.5) {
      y0 += innerK + 2.0;
    } else {
      return vec3<f32>(x0, y0, innerK);
    }
  }
  return vec3<f32>(x0, y0, 4.0);
}

fn sample_sky_ibl_mip(mip: f32, dir: vec3<f32>) -> vec3<f32> {
  let size = vec2<f32>(textureDimensions(t_skyIbl));
  let topInner = max(u.u_skyIblParams.y, 4.0);
  let rect = oct_pyramid_mip_rect(topInner, mip);
  let oct = oct_encode(normalize(dir)) * 0.5 + 0.5;
  let px = rect.xy + vec2<f32>(1.0) + oct * rect.z;
  return textureSampleLevel(t_skyIbl, s_linear_clamp, px / size, 0.0).rgb;
}

fn sample_sky_ibl(dir: vec3<f32>, rough: f32) -> vec3<f32> {
  let mMax = max(u.u_skyIblParams.x - 1.0, 0.0);
  let lod = clamp(rough, 0.0, 1.0) * mMax;
  let m0 = floor(lod);
  let m1 = min(m0 + 1.0, mMax);
  return mix(sample_sky_ibl_mip(m0, dir), sample_sky_ibl_mip(m1, dir), lod - m0);
}

fn box_parallax_dir(p: vec3<f32>, r: vec3<f32>, bmin: vec3<f32>, bmax: vec3<f32>, c: vec3<f32>) -> vec3<f32> {
  let safeR = vec3<f32>(
    select(r.x, select(-1e-6, 1e-6, r.x >= 0.0), abs(r.x) < 1e-6),
    select(r.y, select(-1e-6, 1e-6, r.y >= 0.0), abs(r.y) < 1e-6),
    select(r.z, select(-1e-6, 1e-6, r.z >= 0.0), abs(r.z) < 1e-6),
  );
  let invR = 1.0 / safeR;
  let t0 = (bmin - p) * invR;
  let t1 = (bmax - p) * invR;
  let tFar = max(t0, t1);
  let tHit = max(min(tFar.x, min(tFar.y, tFar.z)), 0.0);
  let hit = p + r * tHit;
  let toHit = hit - c;
  return select(r, normalize(toHit), dot(toHit, toHit) > 1e-12);
}

fn refl_probe_pos(i: i32) -> vec4<f32> {
  if (i == 0) { return u.u_reflProbePos0; }
  if (i == 1) { return u.u_reflProbePos1; }
  if (i == 2) { return u.u_reflProbePos2; }
  return u.u_reflProbePos3;
}
fn refl_probe_min(i: i32) -> vec4<f32> {
  if (i == 0) { return u.u_reflProbeMin0; }
  if (i == 1) { return u.u_reflProbeMin1; }
  if (i == 2) { return u.u_reflProbeMin2; }
  return u.u_reflProbeMin3;
}
fn refl_probe_max(i: i32) -> vec4<f32> {
  if (i == 0) { return u.u_reflProbeMax0; }
  if (i == 1) { return u.u_reflProbeMax1; }
  if (i == 2) { return u.u_reflProbeMax2; }
  return u.u_reflProbeMax3;
}

fn sample_refl_probe_pyramid(idx: i32, dir: vec3<f32>, rough: f32) -> vec3<f32> {
  let size = vec2<f32>(textureDimensions(t_reflProbes));
  let mMax = max(u.u_reflProbeParams.y - 1.0, 0.0);
  let topInner = max(u.u_reflProbeParams.z, 4.0);
  let yOff = f32(idx) * max(u.u_reflProbeParams.w, 6.0);
  let lod = clamp(rough, 0.0, 1.0) * mMax;
  let m0 = floor(lod);
  let m1 = min(m0 + 1.0, mMax);
  let oct = oct_encode(normalize(dir)) * 0.5 + 0.5;
  let r0 = oct_pyramid_mip_rect(topInner, m0);
  let r1 = oct_pyramid_mip_rect(topInner, m1);
  let uv0 = (vec2<f32>(r0.x, yOff + r0.y) + vec2<f32>(1.0) + oct * r0.z) / size;
  let uv1 = (vec2<f32>(r1.x, yOff + r1.y) + vec2<f32>(1.0) + oct * r1.z) / size;
  return mix(
    textureSampleLevel(t_reflProbes, s_linear_clamp, uv0, 0.0).rgb,
    textureSampleLevel(t_reflProbes, s_linear_clamp, uv1, 0.0).rgb,
    lod - m0,
  );
}

fn sample_live_refl_probes(p: vec3<f32>, rDir: vec3<f32>, rough: f32) -> vec4<f32> {
  let count = i32(u.u_reflProbeParams.x + 0.5);
  if (count <= 0) { return vec4<f32>(0.0); }
  let rUnit = normalize(rDir);
  var sum = vec3<f32>(0.0);
  var wSum = 0.0;
  var maxCov = 0.0;
  for (var i: i32 = 0; i < 4; i++) {
    if (i >= count) { break; }
    let bmin = refl_probe_min(i);
    if (bmin.w < 0.5) { continue; }
    let bmax = refl_probe_max(i);
    let pos = refl_probe_pos(i);
    let outV = max(max(bmin.xyz - p, p - bmax.xyz), vec3<f32>(0.0));
    let outer = 1.0 - smoothstep(0.0, max(pos.w, 1e-3), length(outV));
    if (outer <= 1e-4) { continue; }
    maxCov = max(maxCov, outer);
    let center = 0.5 * (bmin.xyz + bmax.xyz);
    let halfExt = max(0.5 * (bmax.xyz - bmin.xyz), vec3<f32>(1e-4));
    let rel = abs(p - center) / halfExt;
    let innerPrio = max(1.0 - max(rel.x, max(rel.y, rel.z)), 0.0) + 0.05;
    let w = outer * innerPrio;
    let dir = box_parallax_dir(p, rUnit, bmin.xyz, bmax.xyz, pos.xyz);
    sum += sample_refl_probe_pyramid(i, dir, rough) * w;
    wSum += w;
  }
  return select(vec4<f32>(0.0), vec4<f32>(sum / wSum, clamp(maxCov, 0.0, 1.0)), wSum > 1e-6);
}

fn env_brdf(f0: vec3<f32>, roughness: f32, nv: f32) -> vec3<f32> {
  let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
  let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
  let r = roughness * c0 + c1;
  let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
  let ab = vec2<f32>(-1.04, 1.04) * a004 + r.zw;
  return clamp(f0 * ab.x + ab.y, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn specular_occlusion(nv: f32, ao: f32, rough: f32) -> f32 {
  return clamp(pow(max(nv + ao, 1e-4), exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);
}

fn ggx_d(nh: f32, a: f32) -> f32 {
  let a2 = a * a;
  let d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / (PI * d * d);
}

fn visibility(nv: f32, nl: f32, a: f32) -> f32 {
  let a2 = a * a;
  let gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  let gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / (gv + gl);
}

fn schlick_f(f0: vec3<f32>, vh: f32) -> vec3<f32> {
  let x = clamp(1.0 - vh, 0.0, 1.0);
  let x5 = x * x * x * x * x;
  return f0 + (vec3<f32>(1.0) - f0) * x5;
}

fn charlie_d(nh: f32, sheenRough: f32) -> f32 {
  let a = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
  let invA = 1.0 / a;
  let sin2h = max(1.0 - nh * nh, 0.0);
  if (sin2h <= 0.0) { return 0.0; }
  return (2.0 + invA) * pow(sin2h, invA * 0.5) / (2.0 * PI);
}

fn neubelt_v(nv: f32, nl: f32) -> f32 {
  if (nv <= 0.0 || nl <= 0.0) { return 0.0; }
  let denom = 4.0 * (nl + nv - nl * nv);
  return select(0.0, 1.0 / denom, denom > 0.0);
}

fn sheen_albedo_approx(nx: f32, sheenRough: f32) -> f32 {
  let c = clamp(nx, 0.0, 1.0);
  let g = 1.0 - c;
  let r = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
  return (0.08 + 0.36 * g * g * g) * (0.4 + 0.6 * r);
}

fn range_window(d: f32, range: f32) -> f32 {
  if (range <= 0.0) { return 1.0; }
  let x = d / range;
  let w = clamp(1.0 - x * x * x * x, 0.0, 1.0);
  return w * w;
}

fn spot_cone(cosAngle: f32, cosOuter: f32, cosInner: f32) -> f32 {
  if (cosAngle <= cosOuter) { return 0.0; }
  let t = clamp((cosAngle - cosOuter) / max(cosInner - cosOuter, 1e-4), 0.0, 1.0);
  return t * t;
}

fn fetch_shadow_2d(s: i32, tc: vec2<i32>) -> f32 {
  let atlasH = i32(textureDimensions(t_shadowMaps).y);
  return textureLoad(t_shadowMaps, vec2<i32>(tc.x, atlasH - 1 - tc.y), s, 0).r;
}

fn sample_shadow_cube(s: i32, d_in: vec3<f32>) -> f32 {
  let ad = abs(d_in);
  let d = select(vec3<f32>(d_in.x, -d_in.y, d_in.z), vec3<f32>(d_in.x, d_in.y, -d_in.z), ad.y >= ad.x && ad.y >= ad.z);
  if (s == 0) { return textureSampleLevel(t_shadowCube0, s_nearest_clamp, d, 0.0).r; }
  if (s == 1) { return textureSampleLevel(t_shadowCube1, s_nearest_clamp, d, 0.0).r; }
  if (s == 2) { return textureSampleLevel(t_shadowCube2, s_nearest_clamp, d, 0.0).r; }
  return textureSampleLevel(t_shadowCube3, s_nearest_clamp, d, 0.0).r;
}

fn stored_2d(s: i32, mat: mat4x4<f32>, origin: vec2<i32>, dim: i32, q: vec3<f32>) -> f32 {
  let c = mat * vec4<f32>(q, 1.0);
  if (c.w <= 0.0) { return NOTHING; }
  let uv = c.xy / c.w * 0.5 + 0.5;
  if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) { return NOTHING; }
  let tc = clamp(vec2<i32>(floor(uv * f32(dim))), vec2<i32>(0), vec2<i32>(dim - 1)) + origin;
  return fetch_shadow_2d(s, tc);
}

fn compare_bilinear_2d(s: i32, uv: vec2<f32>, origin: vec2<i32>, dim: i32, refDist: f32) -> f32 {
  if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) { return 1.0; }
  let p = uv * f32(dim) - 0.5;
  let i0 = vec2<i32>(floor(p));
  let f = p - vec2<f32>(i0);
  let hi = vec2<i32>(dim - 1);
  let c0 = clamp(i0, vec2<i32>(0), hi) + origin;
  let c1 = clamp(i0 + vec2<i32>(1), vec2<i32>(0), hi) + origin;
  let b00 = select(1.0, 0.0, fetch_shadow_2d(s, vec2<i32>(c0.x, c0.y)) < refDist);
  let b10 = select(1.0, 0.0, fetch_shadow_2d(s, vec2<i32>(c1.x, c0.y)) < refDist);
  let b01 = select(1.0, 0.0, fetch_shadow_2d(s, vec2<i32>(c0.x, c1.y)) < refDist);
  let b11 = select(1.0, 0.0, fetch_shadow_2d(s, vec2<i32>(c1.x, c1.y)) < refDist);
  return mix(mix(b00, b10, f.x), mix(b01, b11, f.x), f.y);
}

fn slope_of(nl: f32) -> f32 {
  let c = clamp(nl, 0.05, 1.0);
  return min(sqrt(1.0 - c * c) / c, MAX_SLOPE);
}

fn penumbra_width(size: f32, receiver: f32, blocker: f32, sun: bool) -> f32 {
  let gap = max(receiver - blocker, 0.0);
  return select(size * gap / max(blocker, NEAR), size * gap, sun);
}

fn shadow_factor_slice(
  s: i32, kind: i32, mat: mat4x4<f32>, origin: vec2<i32>, dim: i32, texel: f32, size: f32,
  x: vec3<f32>, n: vec3<f32>, l: vec3<f32>, lp: vec3<f32>, rot: mat2x2<f32>,
) -> f32 {
  let sun = kind == 0;
  let nl = clamp(dot(n, l), 0.0, 1.0);
  let sinTheta = sqrt(max(1.0 - nl * nl, 0.0));
  let nOff = texel * (NORMAL_BIAS_BASE + NORMAL_BIAS_SLOPE * sinTheta);
  let p = x + n * nOff;
  let dr = select(length(p - lp), -dot(p, lp), sun);
  let dr2 = dr * dr;
  let pDist = dot(p - lp, -n);
  let bias = texel * (BIAS_CONSTANT + BIAS_SLOPE * slope_of(nl));
  let follow = 1.0 / max(nl, 1.0 / sqrt(1.0 + MAX_SLOPE * MAX_SLOPE));
  let ray = -l;
  let ta = normalize(cross(ray, select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(ray.y) < 0.99)));
  let tb = cross(ray, ta);

  let minRadius = MIN_FILTER_TEXELS * texel;
  let limit = MAX_FILTER_TEXELS * texel;
  let search = clamp(select(size * 3.0, size * 4.0, sun), minRadius, limit);
  let maxSearchDelta = MAX_SLOPE * search;
  let pDistPos = max(pDist, 1e-4);
  var sum = 0.0;
  var found = 0.0;
  for (var i: i32 = 0; i < PCF_TAPS; i++) {
    let o = rot * POISSON_12[i] * search;
    let off = ta * o.x + tb * o.y;
    let d = select(stored_2d(s, mat, origin, dim, p + off), sample_shadow_cube(s, (p + off) - lp), kind == 2);
    let offN = dot(off, n);
    let expected = select(
      clamp(pDistPos * sqrt(dr2 + dot(o, o)) / max(pDistPos - offN, 0.05 * dr), max(dr - maxSearchDelta, NEAR), dr + maxSearchDelta),
      dr + offN * follow,
      sun,
    );
    if (d < expected - bias) {
      sum += d;
      found += 1.0;
    }
  }
  if (found == 0.0) { return 1.0; }
  let radius = clamp(penumbra_width(size, dr, sum / found, sun), minRadius, limit);
  let maxPcfDelta = MAX_SLOPE * radius;
  var lit = 0.0;
  for (var i: i32 = 0; i < PCF_TAPS; i++) {
    let o = rot * POISSON_12[i] * radius;
    let off = ta * o.x + tb * o.y;
    let offN = dot(off, n);
    let expected = select(
      clamp(pDistPos * sqrt(dr2 + dot(o, o)) / max(pDistPos - offN, 0.05 * dr), max(dr - maxPcfDelta, NEAR), dr + maxPcfDelta),
      dr + offN * follow,
      sun,
    );
    let refDist = expected - bias;
    if (kind == 2) {
      lit += select(1.0, 0.0, sample_shadow_cube(s, (p + off) - lp) < refDist);
    } else {
      let c = mat * vec4<f32>(p + off, 1.0);
      lit += select(compare_bilinear_2d(s, c.xy / c.w * 0.5 + 0.5, origin, dim, refDist), 1.0, c.w <= 0.0);
    }
  }
  return lit / f32(PCF_TAPS);
}

fn shadow_factor(s: i32, x: vec3<f32>, n: vec3<f32>, l: vec3<f32>, lp_in: vec3<f32>, pos: vec4<f32>) -> f32 {
  let prm = u.u_shadowParams[s];
  let kind = i32(prm.z + 0.5);
  let sun = kind == 0;
  let lp = select(lp_in, normalize(lp_in), sun);
  let ignCoord = gl_frag_coord(pos) + 5.588238 * gl_mod(u_shadowFrame(), 16.0);
  let ang = 6.2831853 * fract(52.9829189 * fract(dot(ignCoord, vec2<f32>(0.06711056, 0.00583715))));
  let ca = cos(ang);
  let sa = sin(ang);
  let rot = mat2x2<f32>(vec2<f32>(ca, sa), vec2<f32>(-sa, ca));

  let cascaded = sun && u.u_shadowCascadeSplits.w > 0.5 && i32(u.u_shadowCascadeSplits.w - 0.5) == s;
  let q = select(i32(prm.w + 0.5), i32(u.u_shadowCascadeTexels.w + 0.5), cascaded);
  var baseCascade = 0;
  var blendW = 0.0;
  if (cascaded) {
    let viewDepth = dot(x - u.u_eye.xyz, u.u_shadowCascadeDir.xyz);
    let s0 = u.u_shadowCascadeSplits.x;
    let s1 = u.u_shadowCascadeSplits.y;
    let cNear = u.u_shadowCascadeDir.w;
    baseCascade = select(select(2, 1, viewDepth <= s1), 0, viewDepth <= s0);
    if (baseCascade == 0) {
      let band = max(0.1 * (s0 - cNear), 0.05);
      blendW = smoothstep(s0 - band, s0, viewDepth);
    } else if (baseCascade == 1) {
      let band = max(0.1 * (s1 - s0), 0.05);
      blendW = smoothstep(s1 - band, s1, viewDepth);
    }
  }

  var vis = 1.0;
  for (var passIdx: i32 = 0; passIdx < 2; passIdx++) {
    if (passIdx == 1 && blendW <= 0.0) { break; }
    let ci = select(0, select(baseCascade + 1, baseCascade, passIdx == 0), cascaded);
    var cm = u.u_shadowMat[s];
    var co = vec2<i32>(0, 0);
    var ct = select(prm.x * length(lp - x), prm.x, sun);
    if (cascaded) {
      if (ci == 0) {
        ct = u.u_shadowCascadeTexels.x;
      } else if (ci == 1) {
        cm = u.u_shadowCascadeMat1;
        co = vec2<i32>(q, 0);
        ct = u.u_shadowCascadeTexels.y;
      } else {
        cm = u.u_shadowCascadeMat2;
        co = vec2<i32>(0, q);
        ct = u.u_shadowCascadeTexels.z;
      }
    }
    let vPass = shadow_factor_slice(s, kind, cm, co, q, ct, prm.y, x, n, l, lp, rot);
    vis = select(mix(vis, vPass, blendW), vPass, passIdx == 0);
  }
  return vis;
}

fn srgb(c: vec3<f32>) -> vec3<f32> {
  let x = max(c, vec3<f32>(0.0));
  let lo = x * 12.92;
  let hi = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055;
  return mix(lo, hi, step(vec3<f32>(0.0031308), x));
}

const BAYER_4X4 = array<f32, 16>(
   0.0,  8.0,  2.0, 10.0,
  12.0,  4.0, 14.0,  6.0,
   3.0, 11.0,  1.0,  9.0,
  15.0,  7.0, 13.0,  5.0,
);

fn bayer4x4(coord: vec2<f32>) -> f32 {
  let x = u32(max(coord.x, 0.0)) & 3u;
  let y = u32(max(coord.y, 0.0)) & 3u;
  return (BAYER_4X4[(y << 2u) | x] + 0.5) / 16.0;
}

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let tex = textureSample(t_albedo, s_linear_repeat, in.v_uv);
  let cutoff = select(0.45, ud.u_foliage.x, ud.u_foliage.x > 0.0);
  if (tex.a < cutoff) { discard; }
  if (in.v_tint.a < 0.999) {
    let thr = bayer4x4(gl_frag_coord(in.pos));
    if (in.v_tint.a > 0.0) {
      if (thr >= in.v_tint.a) { discard; }
    } else if (in.v_tint.a < 0.0) {
      if (thr < -in.v_tint.a) { discard; }
    }
  }

  let hasNormalDepth = u.u_impostor.z > 0.5;
  var worldPos = in.v_world;
  var n = normalize(in.v_normal);
  var crownAo = 1.0;
  if (hasNormalDepth) {
    let nd = textureSampleLevel(t_normal, s_linear_clamp, in.v_uv, 0.0);
    let nObj = nd.rgb * 2.0 - 1.0;
    let nLen = length(nObj);
    if (nLen > 1e-4) {
      n = normalize(qrot(normalize(in.v_instRot), nObj / nLen));
    }
    let depthOff = (nd.a - 0.5) * 2.0 * in.v_viewRadius.w;
    worldPos = in.v_world + normalize(in.v_viewRadius.xyz) * depthOff;
    crownAo = mix(0.58, 1.0, clamp(nd.a, 0.0, 1.0));
  }

  let v = normalize(u.u_eye.xyz - worldPos);
  if (dot(n, v) < 0.0) { n = -n; }
  let nv = clamp(dot(n, v), 0.0, 1.0);

  let albedo = select(vec3<f32>(1.0), ud.u_color.rgb, hasNormalDepth) * tex.rgb * in.v_tint.rgb;
  let r = clamp(select(0.72, ud.u_surface.x, ud.u_surface.x > 0.0), MIN_ROUGHNESS, 1.0);
  let a = r * r;
  let td = clamp(u_transmissionDiffuse(), 0.0, 1.0);
  let f0 = vec3<f32>(DIELECTRIC_F0);

  let ambVal = u_ambient();
  let probed = probe_covers(worldPos);
  let useSkyIbl = u.u_skySh6.w > 0.5 && (!probed || u.u_skyIblParams.w > 0.5);
  let hasLiveRefl = u.u_reflProbeParams.x > 0.5;
  var irradiance = vec3<f32>(ambVal);
  var backIrradiance = vec3<f32>(ambVal);
  if (probed && u.u_skyIblParams.w < 0.5) {
    irradiance = probe_irradiance(worldPos, n);
    backIrradiance = probe_irradiance(worldPos, -n);
  } else if (useSkyIbl) {
    irradiance = sky_sh_irradiance(n);
    backIrradiance = sky_sh_irradiance(-n);
  }

  var spec = select(schlick_f(f0, nv), env_brdf(f0, r, nv), probed || useSkyIbl || hasLiveRefl);
  let transColor = clamp(albedo * vec3<f32>(1.14, 1.06, 0.70), vec3<f32>(0.0), vec3<f32>(1.0));
  var diffuseIndirect = ((vec3<f32>(1.0) - spec) * albedo * (1.0 - td) * irradiance + transColor * td * backIrradiance) * crownAo / PI;

  let sheenColor = clamp(ud.u_sheen.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
  let sheenMax = max(sheenColor.r, max(sheenColor.g, sheenColor.b));
  let sheenRough = clamp(select(0.6, ud.u_sheen.w, ud.u_sheen.w > 0.0), MIN_ROUGHNESS, 1.0);
  if (sheenMax > 0.0) {
    let eS = sheen_albedo_approx(nv, sheenRough);
    let atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    diffuseIndirect = diffuseIndirect * atten + sheenColor * eS * irradiance * crownAo / PI;
    spec *= atten;
  }

  let split = u.u_gi.x > 0.5;
  var specEnv = irradiance / PI;
  if (!split) {
    let reflDir = reflect(-v, n);
    let distantEnv = select(irradiance / PI, sample_sky_ibl(reflDir, r), useSkyIbl && u.u_skyIblParams.x > 0.5);
    if (hasLiveRefl) {
      let rp = sample_live_refl_probes(worldPos, reflDir, r);
      specEnv = mix(distantEnv, rp.rgb, rp.a * (1.0 - r * r));
    } else {
      specEnv = distantEnv;
    }
  }
  let specOcc = specular_occlusion(nv, crownAo, r);
  let impSpec = select(spec, spec * (0.08 + 0.18 * nv), ud.u_foliage.y > 0.0);
  let specIndirect = impSpec * specOcc * specEnv;
  var nits = select(diffuseIndirect + specIndirect, vec3<f32>(0.0), split);

  let lcCount = u_lightCount();
  for (var i: i32 = 0; i < MAX_LIGHTS; i++) {
    if (i >= lcCount) { break; }
    let p = u.u_lights[i * 4];
    let c = u.u_lights[i * 4 + 1];
    let s = u.u_lights[i * 4 + 2];
    let k = u.u_lights[i * 4 + 3];
    let lightKind = i32(p.w + 0.5);
    let slot = i32(k.z + 0.5) - 1;

    var l: vec3<f32>;
    var eBack: f32;
    if (lightKind == 0) {
      l = normalize(p.xyz);
      eBack = c.w;
      if (u.u_cloudShadow.w > 0.5) {
        let cuv = (worldPos.xz - u.u_cloudShadow.xy) * u.u_cloudShadow.z + 0.5;
        if (cuv.x >= 0.0 && cuv.y >= 0.0 && cuv.x <= 1.0 && cuv.y <= 1.0) {
          eBack *= textureSampleLevel(t_projMap, s_linear_clamp, cuv, 0.0).r;
        }
      }
    } else {
      let toLight = p.xyz - worldPos;
      let d2 = max(dot(toLight, toLight), 1e-8);
      let d = sqrt(d2);
      l = toLight / d;
      eBack = (c.w / d2) * range_window(d, s.w);
      if (lightKind == 2) { eBack *= spot_cone(dot(-l, s.xyz), k.x, k.y); }
    }

    let shadowN = select(-n, n, dot(n, l) >= 0.0);
    let shadowVis = select(1.0, shadow_factor(slot, worldPos, shadowN, l, p.xyz, in.pos), slot >= 0);

    let nl = dot(n, l);
    let front = max(nl, 0.0);
    var direct = vec3<f32>(0.0);
    if (front > 0.0 && nv > 0.0) {
      let h = normalize(v + l);
      let nh = clamp(dot(n, h), 0.0, 1.0);
      let vh = clamp(dot(v, h), 0.0, 1.0);
      let F = schlick_f(f0, vh);
      var diffLobe = (vec3<f32>(1.0) - F) * albedo * (1.0 - td) / PI;
      var specLobe = vec3<f32>(ggx_d(nh, a) * visibility(nv, front, a)) * F;
      if (sheenMax > 0.0) {
        let sv = charlie_d(nh, sheenRough) * neubelt_v(nv, front);
        let eS = max(sheen_albedo_approx(nv, sheenRough), sheen_albedo_approx(front, sheenRough));
        let atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
        diffLobe *= atten;
        specLobe = specLobe * atten + sheenColor * sv;
      }
      direct += (diffLobe + specLobe) * front;
    }
    if (td > 0.0) {
      let back = max(-nl, 0.0) * td;
      var backDiff = transColor * (back / PI);
      if (ud.u_foliage.y > 0.0) {
        let backH = normalize(l + n * 0.28);
        let fwd = pow(clamp(dot(v, -backH), 0.0, 1.0), 4.0);
        let backWrap = clamp((dot(-n, l) + 0.35) / 1.35, 0.0, 1.0);
        backDiff += transColor * td * (ud.u_foliage.y * (0.65 * fwd + 0.20 * backWrap) / PI);
      }
      direct += backDiff;
    }
    nits += direct * eBack * shadowVis * c.rgb;
  }

  let expVal = u_exposure();
  let light = min(nits * expVal, vec3<f32>(60000.0));
  var out: FragOut;
  out.o_color = vec4<f32>(select(srgb(light), light, u_linearOut() > 0.5), 1.0);
  out.o_emissive = vec4<f32>(0.0);
  out.o_surface = select(vec4<f32>(0.0), vec4<f32>(impSpec, r), split);
  out.o_indirect = select(vec4<f32>(0.0), vec4<f32>(diffuseIndirect * expVal, 1.0), split);
  return out;
}
