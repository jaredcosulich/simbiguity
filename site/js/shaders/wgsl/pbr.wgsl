// Physically based shading in real light units (WGSL port of site/js/shaders/pbr.frag).
// Mirrors crates/simbiguity-render/src/{brdf,brdf_layers,brdf_fresnel,shadow_filter,shadow_cascades,ltc,probes,bake,ibl,photometry,projector,screen_gi,subsurface}.rs.

@group(1) @binding(0) var t_albedo: texture_2d<f32>;
@group(1) @binding(1) var t_metalRough: texture_2d<f32>;
@group(1) @binding(2) var t_normal: texture_2d<f32>;
@group(1) @binding(3) var t_shadowMaps: texture_2d_array<f32>;
@group(1) @binding(4) var t_bakedAtlas: texture_2d_array<f32>;
@group(1) @binding(5) var t_shadowCube0: texture_cube<f32>;
@group(1) @binding(6) var t_shadowCube1: texture_cube<f32>;
@group(1) @binding(7) var t_shadowCube2: texture_cube<f32>;
@group(1) @binding(8) var t_shadowCube3: texture_cube<f32>;
@group(1) @binding(9) var t_heightMap: texture_2d<f32>;
@group(1) @binding(10) var t_projMap: texture_2d<f32>;
@group(1) @binding(11) var t_essLut: texture_2d<f32>;
@group(1) @binding(12) var t_fresnelLut: texture_2d<f32>;
@group(1) @binding(13) var t_probes: texture_2d<f32>;
@group(1) @binding(14) var t_skyIbl: texture_2d<f32>;
@group(1) @binding(15) var t_reflProbes: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const DIELECTRIC_F0: f32 = 0.04;
const MIN_ROUGHNESS: f32 = 0.045;
const SPECULAR_AA_VARIANCE: f32 = 0.25;
const SPECULAR_AA_THRESHOLD: f32 = 0.25;
const TOKSVIG_MAX_VARIANCE: f32 = 0.5;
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
const POM_STEPS: i32 = 8;
const PROBE_INNER: f32 = 6.0;
const PROBE_TILE: f32 = 8.0;

const POISSON_12 = array<vec2<f32>, 12>(
  vec2<f32>( 0.204124,  0.000000), vec2<f32>(-0.260699,  0.238822), vec2<f32>( 0.039904, -0.454688), vec2<f32>( 0.328595,  0.428593),
  vec2<f32>(-0.603011, -0.106664), vec2<f32>( 0.571225, -0.363367), vec2<f32>(-0.191064,  0.710747), vec2<f32>(-0.364379, -0.701590),
  vec2<f32>( 0.790557,  0.288710), vec2<f32>(-0.822442,  0.339492), vec2<f32>( 0.396472, -0.847237), vec2<f32>( 0.292982,  0.934074),
);

struct FsIn {
  @builtin(position) pos: vec4<f32>,
  @builtin(front_facing) front_facing: bool,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(3) v_tangent: vec4<f32>,
  @location(4) v_tint: vec4<f32>,
  @location(5) v_uv2: vec2<f32>,
  @location(6) v_wear: vec4<f32>,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

struct SplitLobes {
  diff: vec3<f32>,
  spec: vec3<f32>,
};

struct MappedNorm {
  n: vec3<f32>,
  len: f32,
};

struct SurfaceSample {
  alb: vec3<f32>,
  alpha: f32,
  mr: vec4<f32>,
  rawN: vec3<f32>,
  normalLen: f32,
  height: f32,
};

const PLANKS_PER_TILE: f32 = 13.0;
const PLANK_GROOVE_V: f32 = 17.0 / 512.0;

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
  let c = clamp((biased - u.u_probeOrigin.xyz) / u.u_probeSpacing.xyz, vec3<f32>(0.0), counts - 1.0);
  let base = clamp(floor(c), vec3<f32>(0.0), counts - 2.0);
  let alpha = clamp(c - base, vec3<f32>(0.0), vec3<f32>(1.0));
  var sum = vec3<f32>(0.0);
  var total = 0.0;
  for (var k: i32 = 0; k < 8; k++) {
    let off = vec3<f32>(f32(k & 1), f32((k >> 1) & 1), f32((k >> 2) & 1));
    let g = base + off;
    let idx = g.x + counts.x * (g.y + counts.y * g.z);
    let probe = u.u_probeOrigin.xyz + g * u.u_probeSpacing.xyz;
    let tri = mix(1.0 - alpha, alpha, off);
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

fn baked_weight(k: i32) -> vec3<f32> {
  if (k == 0) { return u.u_bakedWeight0.rgb; }
  if (k == 1) { return u.u_bakedWeight1.rgb; }
  if (k == 2) { return u.u_bakedWeight2.rgb; }
  if (k == 3) { return u.u_bakedWeight3.rgb; }
  if (k == 4) { return u.u_bakedWeight4.rgb; }
  if (k == 5) { return u.u_bakedWeight5.rgb; }
  if (k == 6) { return u.u_bakedWeight6.rgb; }
  return u.u_bakedWeight7.rgb;
}

fn charlie_directional_albedo(nv: f32, sheenRough: f32) -> f32 {
  let c = clamp(nv, 0.0, 1.0);
  let r = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
  let s = r / (r + 0.25);
  let g = 1.0 - c;
  let g3 = g * g * g;
  return clamp((-0.1296 + 0.3354 * s) + (0.1606 + 0.1137 * s) * g + (1.2315 - 1.3157 * s) * g3, 0.0, 1.0);
}

fn baked_lightmap_irradiance(uv2: vec2<f32>) -> vec3<f32> {
  let atlasSize = vec2<f32>(textureDimensions(t_bakedAtlas));
  let lmSize = vec2<f32>(max(u.u_bakedVolSpacing.w, 1.0), max(u.u_bakedVolCounts.w, 1.0));
  let px = clamp(uv2 * lmSize, vec2<f32>(0.5), lmSize - 0.5);
  let atlasUv = px / atlasSize;
  var sum = vec3<f32>(0.0);
  let count = i32(ud.u_bakedParams.x + 0.5);
  for (var k: i32 = 0; k < MAX_LIGHTS; k++) {
    if (k >= count) { break; }
    let w = baked_weight(k);
    if (w.r <= 0.0 && w.g <= 0.0 && w.b <= 0.0) { continue; }
    sum += w * textureSampleLevel(t_bakedAtlas, s_linear_clamp, atlasUv, k, 0.0).rgb;
  }
  return sum;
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

fn baked_reflection(p: vec3<f32>, rDir: vec3<f32>, rough: f32) -> vec3<f32> {
  let dir = box_parallax_dir(p, normalize(rDir), u.u_bakedBoxMin.xyz, u.u_bakedBoxMax.xyz, u.u_bakedReflPos.xyz);
  let mMax = max(ud.u_bakedParams.z - 1.0, 0.0);
  let lod = clamp(rough, 0.0, 1.0) * mMax;
  let m0 = floor(lod);
  let m1 = min(m0 + 1.0, mMax);
  let frac = lod - m0;
  let size = vec2<f32>(textureDimensions(t_bakedAtlas));
  let inner = max(ud.u_bakedParams.w, 2.0);
  let tile = max(u.u_bakedReflPos.w, inner + 2.0);
  let reflY0 = u.u_bakedVolCounts.w;
  let oct = oct_encode(dir) * 0.5 + 0.5;
  let uv0 = vec2<f32>(m0 * tile + 1.0 + oct.x * inner, reflY0 + 1.0 + oct.y * inner) / size;
  let uv1 = vec2<f32>(m1 * tile + 1.0 + oct.x * inner, reflY0 + 1.0 + oct.y * inner) / size;
  var sum = vec3<f32>(0.0);
  let count = i32(ud.u_bakedParams.x + 0.5);
  for (var k: i32 = 0; k < MAX_LIGHTS; k++) {
    if (k >= count) { break; }
    let w = baked_weight(k);
    if (w.r <= 0.0 && w.g <= 0.0 && w.b <= 0.0) { continue; }
    let c0 = textureSampleLevel(t_bakedAtlas, s_linear_clamp, uv0, k, 0.0).rgb;
    let c1 = textureSampleLevel(t_bakedAtlas, s_linear_clamp, uv1, k, 0.0).rgb;
    sum += w * mix(c0, c1, frac);
  }
  return sum;
}

fn baked_vol_texel(layer: i32, idx: f32, d: vec3<f32>, part: f32) -> vec4<f32> {
  let size = vec2<f32>(textureDimensions(t_bakedAtlas));
  let cols = max(u.u_bakedBoxMax.w, 1.0);
  let volY0 = u.u_bakedVolCounts.w + max(u.u_bakedReflPos.w, 4.0);
  let volHalfH = max(u.u_bakedVolCounts.z, 1.0) * PROBE_TILE;
  var tile = vec2<f32>(gl_mod(idx, cols), floor(idx / cols)) * PROBE_TILE;
  tile.y += volY0 + part * volHalfH;
  let px = tile + 1.0 + (oct_encode(d) * 0.5 + 0.5) * PROBE_INNER;
  return textureSampleLevel(t_bakedAtlas, s_linear_clamp, px / size, layer, 0.0);
}

fn baked_volume_irradiance(x: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
  let biased = x + n * u.u_bakedVolOrigin.w;
  let counts = u.u_bakedVolCounts.xyz;
  let c = clamp((biased - u.u_bakedVolOrigin.xyz) / u.u_bakedVolSpacing.xyz, vec3<f32>(0.0), max(counts - 1.0, vec3<f32>(0.0)));
  let base = clamp(floor(c), vec3<f32>(0.0), max(counts - 2.0, vec3<f32>(0.0)));
  let alpha = clamp(c - base, vec3<f32>(0.0), vec3<f32>(1.0));
  let lightCount = i32(ud.u_bakedParams.x + 0.5);
  var sum = vec3<f32>(0.0);
  var total = 0.0;
  for (var corner: i32 = 0; corner < 8; corner++) {
    let off = vec3<f32>(f32(corner & 1), f32((corner >> 1) & 1), f32((corner >> 2) & 1));
    let g = min(base + off, max(counts - 1.0, vec3<f32>(0.0)));
    let idx = g.x + counts.x * (g.y + counts.y * g.z);
    let probe = u.u_bakedVolOrigin.xyz + g * u.u_bakedVolSpacing.xyz;
    let tri = mix(1.0 - alpha, alpha, off);
    let toProbe = probe - x;
    let lt = length(toProbe);
    let dirTo = select(n, toProbe / lt, lt > 1e-9);
    let facing = (dot(dirTo, n) + 1.0) * 0.5;
    var w = facing * facing + 0.2;
    let fromProbe = biased - probe;
    let d = length(fromProbe);
    if (d > 1e-9) {
      let m = baked_vol_texel(0, idx, fromProbe / d, 1.0).rg;
      if (d > m.x) {
        let variance = abs(m.y - m.x * m.x);
        let gap = d - m.x;
        let cheb = variance / max(variance + gap * gap, 1e-12);
        w *= max(cheb * cheb * cheb, 0.05);
      }
    }
    if (w < 0.2) { w = w * w * w / 0.04; }
    w = max(w * tri.x * tri.y * tri.z, 0.0);
    if (w <= 0.0) { continue; }
    var mixed = vec3<f32>(0.0);
    for (var l: i32 = 0; l < MAX_LIGHTS; l++) {
      if (l >= lightCount) { break; }
      let lw = baked_weight(l);
      if (lw.r <= 0.0 && lw.g <= 0.0 && lw.b <= 0.0) { continue; }
      mixed += lw * baked_vol_texel(l, idx, n, 0.0).rgb;
    }
    sum += w * mixed;
    total += w;
  }
  return select(vec3<f32>(0.0), sum / total, total > 1e-12);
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
  let c0 = textureSampleLevel(t_reflProbes, s_linear_clamp, uv0, 0.0).rgb;
  let c1 = textureSampleLevel(t_reflProbes, s_linear_clamp, uv1, 0.0).rgb;
  return mix(c0, c1, lod - m0);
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

fn env_brdf_multiscatter(f0: vec3<f32>, roughness: f32, nv: f32) -> vec3<f32> {
  let single = env_brdf(f0, roughness, nv);
  let eSs = env_brdf(vec3<f32>(1.0), roughness, nv).x;
  let eMs = max(1.0 - eSs, 0.0);
  let fAvg = f0 + (1.0 - f0) / 21.0;
  let fMs = (eSs * fAvg) / max(vec3<f32>(1.0) - fAvg * eMs, vec3<f32>(1e-4));
  return clamp(single + fMs * eMs, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn horizon_occlusion(rn: f32) -> f32 {
  let h = clamp(1.0 + 1.3 * rn, 0.0, 1.0);
  return h * h;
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
  return f0 + (1.0 - f0) * x5;
}

fn clearcoat_lobe(nv: f32, nl: f32, nh: f32, vh: f32, coat: f32, coatRough: f32) -> vec2<f32> {
  let c = clamp(coat, 0.0, 1.0);
  if (c <= 0.0 || nv <= 0.0 || nl <= 0.0) { return vec2<f32>(0.0); }
  let r = clamp(coatRough, MIN_ROUGHNESS, 1.0);
  let a = r * r;
  let d = ggx_d(nh, a);
  let v = visibility(nv, nl, a);
  let f = schlick_f(vec3<f32>(DIELECTRIC_F0), vh).x * c;
  return vec2<f32>(d * v * f, f);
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

fn aniso_alphas(a: f32, aniso: f32) -> vec2<f32> {
  let k = clamp(aniso, -1.0, 1.0);
  let fl = MIN_ROUGHNESS * MIN_ROUGHNESS;
  return vec2<f32>(max(a * (1.0 + k), fl), max(a * (1.0 - k), fl));
}

fn ggx_d_aniso(nh: f32, th: f32, bh: f32, at: f32, ab: f32) -> f32 {
  let a2 = at * ab;
  let x = ab * th;
  let y = at * bh;
  let z = a2 * nh;
  let d = x * x + y * y + z * z;
  return select(0.0, (a2 * a2 * a2) / (PI * d * d), d > 0.0);
}

fn smith_v_aniso(nv: f32, nl: f32, tv: f32, bv: f32, tl: f32, bl: f32, at: f32, ab: f32) -> f32 {
  let atv = at * tv;
  let abv = ab * bv;
  let atl = at * tl;
  let abl = ab * bl;
  let gv = nl * sqrt(atv * atv + abv * abv + nv * nv);
  let gl = nv * sqrt(atl * atl + abl * abl + nl * nl);
  let denom = gv + gl;
  return select(0.0, 0.5 / denom, denom > 0.0);
}

fn sample_ess_lut(nv: f32, rough: f32) -> f32 {
  if (u.u_lightLutParams.w > 0.5) {
    let s = max(u.u_lightLutParams.x, 2.0);
    let totalH = max(u.u_lightLutParams.y, s);
    let uu = (s + clamp(rough, 0.0, 1.0) * (s - 1.0) + 0.5) / (2.0 * s);
    let vv = (sqrt(max(1.0 - clamp(nv, 0.0, 1.0), 0.0)) * (s - 1.0) + 0.5) / totalH;
    return max(textureSampleLevel(t_essLut, s_linear_clamp, vec2<f32>(uu, vv), 0.0).r, 1e-4);
  }
  let uv = (vec2<f32>(clamp(nv, 0.0, 1.0), clamp(rough, 0.0, 1.0)) * 31.0 + 0.5) / 32.0;
  return max(textureSampleLevel(t_essLut, s_linear_clamp, uv, 0.0).r, 1e-4);
}

fn sky_sh_irradiance(n: vec3<f32>) -> vec3<f32> {
  let n4 = vec4<f32>(n, 1.0);
  let x1 = vec3<f32>(dot(u.u_skySh0, n4), dot(u.u_skySh1, n4), dot(u.u_skySh2, n4));
  let vB = n.xyzz * n.yzzx;
  let x2 = vec3<f32>(dot(u.u_skySh3, vB), dot(u.u_skySh4, vB), dot(u.u_skySh5, vB));
  let vC = n.x * n.x - n.y * n.y;
  return max(x1 + x2 + u.u_skySh6.rgb * vC, vec3<f32>(0.0));
}

fn sample_ies_profile(iesWord: f32, fromLight: vec3<f32>, axis: vec3<f32>) -> f32 {
  if (iesWord < 0.5 || u.u_lightLutParams.w < 0.5 || u.u_lightLutParams.z < 0.5) { return 1.0; }
  let rowIdx = clamp(floor(iesWord - 0.5), 0.0, u.u_lightLutParams.z - 1.0);
  let s = max(u.u_lightLutParams.x, 2.0);
  let totalH = max(u.u_lightLutParams.y, s + 1.0);
  let width = 2.0 * s;
  let cosT = clamp(dot(fromLight, normalize(axis)), -1.0, 1.0);
  let thetaFrac = acos(cosT) / PI;
  let uu = (thetaFrac * (width - 1.0) + 0.5) / width;
  let vv = (s + rowIdx + 0.5) / totalH;
  return max(textureSampleLevel(t_essLut, s_linear_clamp, vec2<f32>(uu, vv), 0.0).r, 0.0);
}

fn ltc_edge(a: vec3<f32>, b: vec3<f32>) -> f32 {
  let x = clamp(dot(a, b), -1.0, 1.0);
  let y = abs(x);
  let num = 0.8543985 + (0.4965155 + 0.0145206 * y) * y;
  let den = 3.4175940 + (4.1616724 + y) * y;
  let v = num / den;
  let ts = select(0.5 * inverseSqrt(max(1.0 - x * x, 1e-7)) - v, v, x > 0.0);
  return cross(a, b).z * ts;
}

fn ltc_quad_form_factor(q0: vec3<f32>, q1: vec3<f32>, q2: vec3<f32>, q3: vec3<f32>, twoSided: bool) -> f32 {
  var cfg: i32 = 0;
  if (q0.z > 0.0) { cfg += 1; }
  if (q1.z > 0.0) { cfg += 2; }
  if (q2.z > 0.0) { cfg += 4; }
  if (q3.z > 0.0) { cfg += 8; }
  if (cfg == 0) { return 0.0; }

  var l0 = q0;
  var l1 = q1;
  var l2 = q2;
  var l3 = q3;
  var l4 = q3;
  var n: i32 = 4;

  if (cfg == 1) {
    n = 3;
    l1 = -q1.z * q0 + q0.z * q1;
    l2 = -q3.z * q0 + q0.z * q3;
  } else if (cfg == 2) {
    n = 3;
    l0 = -q0.z * q1 + q1.z * q0;
    l2 = -q2.z * q1 + q1.z * q2;
  } else if (cfg == 3) {
    n = 4;
    l2 = -q2.z * q1 + q1.z * q2;
    l3 = -q3.z * q0 + q0.z * q3;
  } else if (cfg == 4) {
    n = 3;
    l0 = -q3.z * q2 + q2.z * q3;
    l1 = -q1.z * q2 + q2.z * q1;
  } else if (cfg == 5) {
    n = 0;
  } else if (cfg == 6) {
    n = 4;
    l0 = -q0.z * q1 + q1.z * q0;
    l3 = -q3.z * q2 + q2.z * q3;
  } else if (cfg == 7) {
    n = 5;
    l4 = -q3.z * q0 + q0.z * q3;
    l3 = -q3.z * q2 + q2.z * q3;
  } else if (cfg == 8) {
    n = 3;
    l0 = -q0.z * q3 + q3.z * q0;
    l1 = -q2.z * q3 + q3.z * q2;
    l2 = q3;
  } else if (cfg == 9) {
    n = 4;
    l1 = -q1.z * q0 + q0.z * q1;
    l2 = -q2.z * q3 + q3.z * q2;
  } else if (cfg == 10) {
    n = 0;
  } else if (cfg == 11) {
    n = 5;
    l4 = l3;
    l3 = -q2.z * q3 + q3.z * q2;
    l2 = -q2.z * q1 + q1.z * q2;
  } else if (cfg == 12) {
    n = 4;
    l1 = -q1.z * q2 + q2.z * q1;
    l0 = -q0.z * q3 + q3.z * q0;
  } else if (cfg == 13) {
    n = 5;
    l4 = l3;
    l3 = l2;
    l2 = -q1.z * q2 + q2.z * q1;
    l1 = -q1.z * q0 + q0.z * q1;
  } else if (cfg == 14) {
    n = 5;
    l4 = -q0.z * q3 + q3.z * q0;
    l0 = -q0.z * q1 + q1.z * q0;
  }
  if (n < 3) { return 0.0; }

  l0 = normalize(l0);
  l1 = normalize(l1);
  l2 = normalize(l2);
  var sum = ltc_edge(l0, l1) + ltc_edge(l1, l2);
  if (n == 3) {
    sum += ltc_edge(l2, l0);
  } else if (n == 4) {
    l3 = normalize(l3);
    sum += ltc_edge(l2, l3) + ltc_edge(l3, l0);
  } else {
    l3 = normalize(l3);
    l4 = normalize(l4);
    sum += ltc_edge(l2, l3) + ltc_edge(l3, l4) + ltc_edge(l4, l0);
  }
  let f = select(max(sum, 0.0), abs(sum), twoSided);
  return clamp(f, 0.0, 1.0);
}

fn eval_ltc_quad(
  x: vec3<f32>, n: vec3<f32>, v: vec3<f32>, center: vec3<f32>, halfR: vec3<f32>, halfU: vec3<f32>,
  radiance: f32, color: vec3<f32>, f0: vec3<f32>, r: f32, metallic: f32, transmission: f32,
  twoSided: bool,
) -> SplitLobes {
  var out = SplitLobes(vec3<f32>(0.0), vec3<f32>(0.0));
  let nv = dot(n, v);
  if (nv <= 0.0 || radiance <= 0.0) { return out; }
  let lightN = cross(halfR, halfU);
  if (!twoSided && dot(x - center, lightN) <= 0.0) { return out; }

  let t1Raw = v - n * nv;
  let t1 = select(
    normalize(cross(n, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.x) < 0.9))),
    normalize(t1Raw),
    dot(t1Raw, t1Raw) > 1e-10,
  );
  let t2 = cross(n, t1);

  let p0 = center - halfR - halfU - x;
  let p1 = center - halfR + halfU - x;
  let p2 = center + halfR + halfU - x;
  let p3 = center + halfR - halfU - x;

  let l0 = vec3<f32>(dot(p0, t1), dot(p0, t2), dot(p0, n));
  let l1 = vec3<f32>(dot(p1, t1), dot(p1, t2), dot(p1, n));
  let l2 = vec3<f32>(dot(p2, t1), dot(p2, t2), dot(p2, n));
  let l3 = vec3<f32>(dot(p3, t1), dot(p3, t2), dot(p3, n));

  let hasSpec = u.u_lightLutParams.w > 0.5;
  var mInv = vec4<f32>(1.0, 0.0, 0.0, 1.0);
  var amp = vec4<f32>(0.0);
  if (hasSpec) {
    let s = max(u.u_lightLutParams.x, 2.0);
    let totalH = max(u.u_lightLutParams.y, s);
    let uu = clamp(r, 0.0, 1.0) * (s - 1.0) + 0.5;
    let vv = (sqrt(max(1.0 - clamp(nv, 0.0, 1.0), 0.0)) * (s - 1.0) + 0.5) / totalH;
    mInv = textureSampleLevel(t_essLut, s_linear_clamp, vec2<f32>(uu / (2.0 * s), vv), 0.0);
    amp = textureSampleLevel(t_essLut, s_linear_clamp, vec2<f32>((s + uu) / (2.0 * s), vv), 0.0);
  }
  let fv = schlick_f(f0, nv);
  let diffAlb = (1.0 - fv) * color * (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(u_transmissionDiffuse(), 0.0, 1.0));
  let specScale = f0 * (amp.r - amp.g) + amp.g;

  let passes = select(1, 2, hasSpec);
  for (var pidx: i32 = 0; pidx < 2; pidx++) {
    if (pidx >= passes) { break; }
    let q0 = select(vec3<f32>(mInv.x * l0.x + mInv.y * l0.z, l0.y, mInv.z * l0.x + mInv.w * l0.z), l0, pidx == 0);
    let q1 = select(vec3<f32>(mInv.x * l1.x + mInv.y * l1.z, l1.y, mInv.z * l1.x + mInv.w * l1.z), l1, pidx == 0);
    let q2 = select(vec3<f32>(mInv.x * l2.x + mInv.y * l2.z, l2.y, mInv.z * l2.x + mInv.w * l2.z), l2, pidx == 0);
    let q3 = select(vec3<f32>(mInv.x * l3.x + mInv.y * l3.z, l3.y, mInv.z * l3.x + mInv.w * l3.z), l3, pidx == 0);
    let ff = ltc_quad_form_factor(q0, q1, q2, q3, select(true, twoSided, pidx == 0));
    if (pidx == 0) {
      out.diff = diffAlb * (radiance * ff);
    } else {
      out.spec = specScale * (radiance * ff);
    }
  }
  return out;
}

fn sphere_light_form_factor(cosT: f32, d: f32, radius: f32) -> f32 {
  let h = d / max(radius, 1e-6);
  if (cosT * h >= 1.0) {
    let s = min(radius / d, 1.0);
    return s * s * max(cosT, 0.0);
  }
  if (cosT * h <= -1.0) { return 0.0; }
  let x = sqrt(max(h * h - 1.0, 0.0));
  let sinT = sqrt(max(1.0 - cosT * cosT, 0.0));
  let y = clamp(-x * cosT / max(sinT, 1e-6), -1.0, 1.0);
  let root = sqrt(max(1.0 - y * y, 0.0));
  let t1 = cosT * acos(y) - x * sinT * root;
  let t2 = atan2(sinT * root, max(x, 1e-6));
  return clamp((t1 / (h * h) + t2) / PI, 0.0, 1.0);
}

fn multiscatter_scale(f0: vec3<f32>, ess: f32) -> vec3<f32> {
  let e = clamp(ess, 1e-4, 1.0);
  return 1.0 + f0 * (1.0 / e - 1.0);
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

fn projected(lp: vec3<f32>, axis: vec3<f32>, tw: f32, th: f32, blur: f32, x: vec3<f32>) -> vec3<f32> {
  let right = normalize(cross(axis, vec3<f32>(0.0, 1.0, 0.0)));
  let up = cross(right, axis);
  let q = x - lp;
  let z = dot(q, axis);
  if (z <= 0.0) { return vec3<f32>(0.0); }
  let uv = 0.5 + 0.5 * vec2<f32>(dot(q, right) / (z * tw), dot(q, up) / (z * th));
  if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) { return vec3<f32>(0.0); }
  if (blur <= 0.0) { return textureSampleLevel(t_projMap, s_linear_repeat, uv, 0.0).rgb; }
  let r = vec2<f32>(blur, blur * tw / th);
  var sum = textureSampleLevel(t_projMap, s_linear_repeat, uv, 0.0).rgb;
  for (var k: i32 = 0; k < 6; k++) {
    let a = f32(k) * 1.0471976;
    let d = vec2<f32>(cos(a), sin(a));
    sum += textureSampleLevel(t_projMap, s_linear_repeat, uv + d * r * 0.5, 0.0).rgb;
    sum += textureSampleLevel(t_projMap, s_linear_repeat, uv + vec2<f32>(cos(a + 0.5236), sin(a + 0.5236)) * r, 0.0).rgb;
  }
  return sum / 13.0;
}

fn dielectric_f0(ior: f32) -> f32 {
  let n = select(1.5, ior, ior > 1.0);
  let r = (n - 1.0) / (n + 1.0);
  return r * r;
}

fn sample_fresnel_lut(cosTheta: f32, filmV: f32) -> vec3<f32> {
  let sz = vec2<f32>(textureDimensions(t_fresnelLut));
  let uu = (clamp(cosTheta, 0.0, 1.0) * (sz.x - 1.0) + 0.5) / sz.x;
  let vv = select(0.5, (clamp(filmV, 0.0, 1.0) * (sz.y - 1.0) + 0.5) / sz.y, sz.y > 1.5);
  return textureSampleLevel(t_fresnelLut, s_linear_clamp, vec2<f32>(uu, vv), 0.0).rgb;
}

fn effective_film_v(uv: vec2<f32>, n: vec3<f32>) -> f32 {
  if (u.u_film.w < -0.5) {
    let sz = vec2<f32>(textureDimensions(t_heightMap));
    let ty = (clamp(uv.y, 0.0, 1.0) * (sz.y - 1.0) + 0.5) / sz.y;
    return clamp(textureSampleLevel(t_heightMap, s_linear_repeat, vec2<f32>(uv.x, ty), 0.0).r, 0.0, 1.0);
  }
  var d = u.u_film.y;
  if (u.u_film.w > 0.0) {
    let wave = 0.55 * sin(uv.x * 12.56637 + uv.y * 6.28318)
             + 0.45 * cos(uv.y * 9.42478 - uv.x * 6.28318);
    let drain = 0.5 * (1.0 - clamp(n.y, -1.0, 1.0));
    d = max(0.0, d + u.u_film.w * (0.6 * wave + 0.8 * (drain - 0.5)));
  }
  let maxD = max(u.u_film.z, 1.0);
  return clamp(d / maxD, 0.0, 1.0);
}

fn eval_fresnel(f0: vec3<f32>, cosTheta: f32, filmV: f32) -> vec3<f32> {
  if (u.u_film.x > 0.5) {
    return sample_fresnel_lut(cosTheta, filmV);
  }
  return schlick_f(f0, cosTheta);
}

fn diffuse_transmission(albedoT: vec3<f32>, nl: f32) -> vec3<f32> {
  let back = max(-nl, 0.0);
  if (back <= 0.0) { return vec3<f32>(0.0); }
  return clamp(albedoT, vec3<f32>(0.0), vec3<f32>(1.0)) * (back / PI);
}

fn specular_aa_variance(filteredNormalLen: f32, dndx: vec3<f32>, dndy: vec3<f32>) -> f32 {
  let l = clamp(filteredNormalLen, 0.01, 1.0);
  let tok = select(0.0, min((1.0 - l) / l, TOKSVIG_MAX_VARIANCE), filteredNormalLen < 1.0);
  let d2 = dot(dndx, dndx) + dot(dndy, dndy);
  let geo = min(2.0 * SPECULAR_AA_VARIANCE * d2, SPECULAR_AA_THRESHOLD);
  return clamp(tok + geo, 0.0, 1.0);
}

fn specular_aa_roughness(roughness: f32, variance: f32) -> f32 {
  let r = clamp(roughness, MIN_ROUGHNESS, 1.0);
  if (variance <= 0.0) { return r; }
  let a = r * r;
  let a2 = clamp(a * a + variance, a * a, 1.0);
  return clamp(sqrt(sqrt(a2)), r, 1.0);
}

fn brdf_split(
  n: vec3<f32>, t: vec3<f32>, b: vec3<f32>, v: vec3<f32>, l: vec3<f32>, color: vec3<f32>,
  r: f32, a: f32, coatStr: f32, coatRough: f32, sheenRough: f32, metallic: f32, ior: f32,
  transmission: f32, ms: vec3<f32>, filmV: f32,
) -> SplitLobes {
  var out = SplitLobes(vec3<f32>(0.0), vec3<f32>(0.0));
  let nv = dot(n, v);
  let nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) { return out; }
  let vl = v + l;
  let vl2 = dot(vl, vl);
  if (vl2 < 1e-10) { return out; }
  let h = vl * inverseSqrt(vl2);
  let nh = clamp(dot(n, h), 0.0, 1.0);
  let vh = clamp(dot(v, h), 0.0, 1.0);
  let df0 = dielectric_f0(ior);
  let f0 = df0 * (1.0 - metallic) + color * metallic;
  let F = eval_fresnel(f0, vh, filmV);
  var dv: f32;
  if (ud.u_coat.z != 0.0) {
    let ab = aniso_alphas(a, ud.u_coat.z);
    dv = ggx_d_aniso(nh, dot(t, h), dot(b, h), ab.x, ab.y)
      * smith_v_aniso(nv, nl, dot(t, v), dot(b, v), dot(t, l), dot(b, l), ab.x, ab.y);
  } else {
    dv = ggx_d(nh, a) * visibility(nv, nl, a);
  }
  let diffuse = color * (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(u_transmissionDiffuse(), 0.0, 1.0)) / PI;
  out.diff = (1.0 - F) * diffuse;
  out.spec = dv * F * ms;

  let sheen = clamp(ud.u_sheen.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
  let sheenMax = max(sheen.r, max(sheen.g, sheen.b));
  if (sheenMax > 0.0) {
    let sr = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
    let sv = charlie_d(nh, sr) * neubelt_v(nv, nl);
    let eS = max(sheen_albedo_approx(nv, sr), sheen_albedo_approx(nl, sr));
    let atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    out.diff *= atten;
    out.spec = out.spec * atten + sheen * sv;
  }

  if (coatStr > 0.0) {
    let cc = clearcoat_lobe(nv, nl, nh, vh, coatStr, coatRough);
    out.diff *= (1.0 - cc.y);
    out.spec = out.spec * (1.0 - cc.y) + vec3<f32>(cc.x);
  }
  return out;
}

struct BandSplitLobes {
  diffLo: vec4<f32>,
  diffHi: vec4<f32>,
  specLo: vec4<f32>,
  specHi: vec4<f32>,
};

fn bands_to_linear_srgb(lo: vec4<f32>, hi: vec4<f32>) -> vec3<f32> {
  let rgb =
      lo.x * vec3<f32>( 0.043955452, -0.038094801,  0.276105809)
    + lo.y * vec3<f32>( 1.036225114, -1.493192752, 19.492449557)
    + lo.z * vec3<f32>(-5.619482351,  6.059009443,  2.669898249)
    + lo.w * vec3<f32>(-2.186944664, 12.618012292, -1.385445899)
    + hi.x * vec3<f32>(10.341054050,  3.975157850, -0.721054116)
    + hi.y * vec3<f32>(16.965592889, -0.386682348, -0.303692183)
    + hi.z * vec3<f32>( 4.939125633, -0.484207291, -0.041092614)
    + hi.w * vec3<f32>( 0.104114169, -0.011340277, -0.000720414);
  return max(rgb, vec3<f32>(0.0));
}

fn brdf_bands_split(
  n: vec3<f32>, t: vec3<f32>, b: vec3<f32>, v: vec3<f32>, l: vec3<f32>,
  surfLo: vec4<f32>, surfHi: vec4<f32>,
  r: f32, a: f32, coatStr: f32, coatRough: f32, sheenRough: f32, metallic: f32, ior: f32,
  transmission: f32,
) -> BandSplitLobes {
  var out = BandSplitLobes(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0));
  let nv = dot(n, v);
  let nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) { return out; }
  let vl = v + l;
  let vl2 = dot(vl, vl);
  if (vl2 < 1e-10) { return out; }
  let h = vl * inverseSqrt(vl2);
  let nh = clamp(dot(n, h), 0.0, 1.0);
  let vh = clamp(dot(v, h), 0.0, 1.0);
  let df0 = dielectric_f0(ior);
  let sLo = clamp(surfLo, vec4<f32>(0.0), vec4<f32>(1.0));
  let sHi = clamp(surfHi, vec4<f32>(0.0), vec4<f32>(1.0));
  let f0Lo = vec4<f32>(df0 * (1.0 - metallic)) + sLo * metallic;
  let f0Hi = vec4<f32>(df0 * (1.0 - metallic)) + sHi * metallic;
  let x = clamp(1.0 - vh, 0.0, 1.0);
  let x5 = x * x * x * x * x;
  let fLo = f0Lo + (vec4<f32>(1.0) - f0Lo) * x5;
  let fHi = f0Hi + (vec4<f32>(1.0) - f0Hi) * x5;
  var dv: f32;
  if (ud.u_coat.z != 0.0) {
    let ab = aniso_alphas(a, ud.u_coat.z);
    dv = ggx_d_aniso(nh, dot(t, h), dot(b, h), ab.x, ab.y)
      * smith_v_aniso(nv, nl, dot(t, v), dot(b, v), dot(t, l), dot(b, l), ab.x, ab.y);
  } else {
    dv = ggx_d(nh, a) * visibility(nv, nl, a);
  }
  let msFactor = select(0.0, 1.0 / clamp(sample_ess_lut(nv, r), 0.05, 1.0) - 1.0, ud.u_uvScale.w > 0.5);
  let msLo = vec4<f32>(1.0) + f0Lo * msFactor;
  let msHi = vec4<f32>(1.0) + f0Hi * msFactor;
  let diffScale = (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(u_transmissionDiffuse(), 0.0, 1.0)) / PI;
  out.diffLo = (vec4<f32>(1.0) - fLo) * sLo * diffScale;
  out.diffHi = (vec4<f32>(1.0) - fHi) * sHi * diffScale;
  out.specLo = dv * fLo * msLo;
  out.specHi = dv * fHi * msHi;

  let sheen = clamp(ud.u_sheen.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
  let sheenMax = max(sheen.r, max(sheen.g, sheen.b));
  if (sheenMax > 0.0) {
    let sr = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
    let sv = charlie_d(nh, sr) * neubelt_v(nv, nl);
    let eS = max(sheen_albedo_approx(nv, sr), sheen_albedo_approx(nl, sr));
    let atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    let sheenLum = 0.2126 * sheen.r + 0.7152 * sheen.g + 0.0722 * sheen.b;
    out.diffLo *= atten;
    out.diffHi *= atten;
    out.specLo = out.specLo * atten + vec4<f32>(sheenLum * sv);
    out.specHi = out.specHi * atten + vec4<f32>(sheenLum * sv);
  }

  if (coatStr > 0.0) {
    let cc = clearcoat_lobe(nv, nl, nh, vh, coatStr, coatRough);
    out.diffLo *= (1.0 - cc.y);
    out.diffHi *= (1.0 - cc.y);
    out.specLo = out.specLo * (1.0 - cc.y) + vec4<f32>(cc.x);
    out.specHi = out.specHi * (1.0 - cc.y) + vec4<f32>(cc.x);
  }
  return out;
}

fn srgb(c_in: vec3<f32>) -> vec3<f32> {
  let c = clamp(c_in, vec3<f32>(0.0), vec3<f32>(1.0));
  return mix(c * 12.92, 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, step(vec3<f32>(0.0031308), c));
}

fn parallax_uv(uv: vec2<f32>, n: vec3<f32>, v: vec3<f32>, tangent: vec4<f32>) -> vec2<f32> {
  let par = u_parallax();
  if (par <= 0.0) { return uv; }
  var t = tangent.xyz - n * dot(n, tangent.xyz);
  if (dot(t, t) < 1e-12) { return uv; }
  t = normalize(t);
  let b = cross(n, t) * select(1.0, -1.0, tangent.w < 0.0);
  let vts = vec3<f32>(dot(v, t), dot(v, b), max(dot(v, n), 0.25));
  let maxOff = (vts.xy / vts.z) * par;
  let dUv = maxOff / f32(POM_STEPS);
  let dLayer = 1.0 / f32(POM_STEPS);
  var curLayer = 0.0;
  var curUv = uv;
  var curDepth = 1.0 - textureSampleLevel(t_heightMap, s_linear_repeat, curUv, 0.0).r;
  for (var i: i32 = 0; i < POM_STEPS; i++) {
    if (curLayer >= curDepth) { break; }
    curUv -= dUv;
    curDepth = 1.0 - textureSampleLevel(t_heightMap, s_linear_repeat, curUv, 0.0).r;
    curLayer += dLayer;
  }
  let prevUv = curUv + dUv;
  let afterDepth = curDepth - curLayer;
  let beforeDepth = (1.0 - textureSampleLevel(t_heightMap, s_linear_repeat, prevUv, 0.0).r) - (curLayer - dLayer);
  let denom = afterDepth - beforeDepth;
  let weight = select(0.0, clamp(afterDepth / denom, 0.0, 1.0), abs(denom) > 1e-5);
  return mix(curUv, prevUv, weight);
}

fn snow_hash3(p_in: vec3<f32>) -> vec3<f32> {
  var p = fract(p_in * vec3<f32>(0.1031, 0.1030, 0.0973));
  p += dot(p, p.yxz + 33.33);
  return fract((p.xxy + p.yxx) * p.zyx);
}

fn snow_glint(worldPos: vec3<f32>, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, strength: f32) -> f32 {
  if (strength <= 0.0) { return 0.0; }
  if (dot(n, l) <= 0.0 || dot(n, v) <= 0.0) { return 0.0; }
  let h = normalize(v + l);
  let cell = floor(worldPos * 72.0);
  let rnd = snow_hash3(cell);
  let facet = normalize(n + (rnd - 0.5) * 0.72);
  let align = max(dot(facet, h), 0.0);
  let sparkle = smoothstep(0.9945, 0.9994, align);
  let sparse = step(0.45, rnd.x);
  return sparkle * sparkle * sparse * strength;
}

fn triplanar_weights(n: vec3<f32>) -> vec3<f32> {
  let a = abs(n);
  var w = a * a;
  w = w * w;
  let s = w.x + w.y + w.z;
  return select(vec3<f32>(0.0, 1.0, 0.0), w / s, s > 1e-12);
}

fn apply_tangent_normal(n: vec3<f32>, rawN: vec3<f32>, rawLen: f32, tangent: vec4<f32>) -> MappedNorm {
  let strength = clamp(ud.u_uvScale.z, 0.0, 1.0);
  let outLen = mix(1.0, clamp(rawLen, 0.0, 1.0), strength);
  let ts = vec3<f32>(rawN.xy * ud.u_uvScale.z, rawN.z);
  var t = tangent.xyz - n * dot(n, tangent.xyz);
  if (dot(t, t) < 1e-12) { return MappedNorm(n, outLen); }
  t = normalize(t);
  let b = cross(n, t) * select(1.0, -1.0, tangent.w < 0.0);
  return MappedNorm(normalize(t * ts.x + b * ts.y + n * ts.z), outLen);
}

fn sd_hash22(p: vec2<f32>) -> vec2<f32> {
  var p3 = fract(vec3<f32>(p.x, p.y, p.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.xx + p3.yz) * p3.zy);
}

fn sd_hash12(p: vec2<f32>) -> f32 {
  var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

fn sd_hash13(p_in: vec3<f32>) -> f32 {
  var p = fract(p_in * 0.1031);
  p += dot(p, p.zyx + 31.32);
  return fract((p.x + p.y) * p.z);
}

fn sd_value_noise2(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let uu = f * f * (3.0 - 2.0 * f);
  let n00 = sd_hash12(i);
  let n10 = sd_hash12(i + vec2<f32>(1.0, 0.0));
  let n01 = sd_hash12(i + vec2<f32>(0.0, 1.0));
  let n11 = sd_hash12(i + vec2<f32>(1.0, 1.0));
  return mix(mix(n00, n10, uu.x), mix(n01, n11, uu.x), uu.y);
}

fn sd_value_noise3(p: vec3<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let uu = f * f * (3.0 - 2.0 * f);
  let n000 = sd_hash13(i + vec3<f32>(0.0, 0.0, 0.0));
  let n100 = sd_hash13(i + vec3<f32>(1.0, 0.0, 0.0));
  let n010 = sd_hash13(i + vec3<f32>(0.0, 1.0, 0.0));
  let n110 = sd_hash13(i + vec3<f32>(1.0, 1.0, 0.0));
  let n001 = sd_hash13(i + vec3<f32>(0.0, 0.0, 1.0));
  let n101 = sd_hash13(i + vec3<f32>(1.0, 0.0, 1.0));
  let n011 = sd_hash13(i + vec3<f32>(0.0, 1.0, 1.0));
  let n111 = sd_hash13(i + vec3<f32>(1.0, 1.0, 1.0));
  let nx00 = mix(n000, n100, uu.x);
  let nx10 = mix(n010, n110, uu.x);
  let nx01 = mix(n001, n101, uu.x);
  let nx11 = mix(n011, n111, uu.x);
  return mix(mix(nx00, nx10, uu.y), mix(nx01, nx11, uu.y), uu.z);
}

fn sample_raw_tap(uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>, packed: bool) -> SurfaceSample {
  var s: SurfaceSample;
  let albTap = textureSampleGrad(t_albedo, s_linear_repeat, uv, ddx, ddy);
  s.alb = albTap.rgb;
  s.alpha = albTap.a;
  s.height = select(1.0, albTap.a, packed);
  if (packed) {
    let surf = textureSampleGrad(t_metalRough, s_linear_repeat, uv, ddx, ddy);
    let nx = (surf.r * 255.0 - 128.0) / 127.0;
    let ny = (surf.g * 255.0 - 128.0) / 127.0;
    let nz = sqrt(max(1.0 - nx * nx - ny * ny, 0.0));
    s.rawN = vec3<f32>(nx, ny, nz);
    s.normalLen = 1.0;
    s.mr = vec4<f32>(surf.a, surf.b, 1.0, 1.0);
  } else {
    s.mr = textureSampleGrad(t_metalRough, s_linear_repeat, uv, ddx, ddy);
    s.rawN = (textureSampleGrad(t_normal, s_linear_repeat, uv, ddx, ddy).xyz * 255.0 - 128.0) / 127.0;
    s.normalLen = clamp(length(s.rawN), 0.0, 1.0);
  }
  return s;
}

fn sample_raw_tap_rot(uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>, offset: vec2<f32>, rotIdx: i32, packed: bool) -> SurfaceSample {
  var ruv = uv;
  var rddx = ddx;
  var rddy = ddy;
  if (rotIdx == 1) {
    ruv = vec2<f32>(-uv.y, uv.x);
    rddx = vec2<f32>(-ddx.y, ddx.x);
    rddy = vec2<f32>(-ddy.y, ddy.x);
  } else if (rotIdx == 2) {
    ruv = -uv;
    rddx = -ddx;
    rddy = -ddy;
  } else if (rotIdx == 3) {
    ruv = vec2<f32>(uv.y, -uv.x);
    rddx = vec2<f32>(ddx.y, -ddx.x);
    rddy = vec2<f32>(ddy.y, -ddy.x);
  }
  var s = sample_raw_tap(ruv + offset, rddx, rddy, packed);
  if (rotIdx == 1) {
    s.rawN = vec3<f32>(s.rawN.y, -s.rawN.x, s.rawN.z);
  } else if (rotIdx == 2) {
    s.rawN = vec3<f32>(-s.rawN.x, -s.rawN.y, s.rawN.z);
  } else if (rotIdx == 3) {
    s.rawN = vec3<f32>(-s.rawN.y, s.rawN.x, s.rawN.z);
  }
  return s;
}

fn sample_iso_stochastic(uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>, packed: bool) -> SurfaceSample {
  let skewUv = uv * 1.75;
  let sc = vec2<f32>(skewUv.x - 0.57735027 * skewUv.y, 1.15470054 * skewUv.y);
  let bi = floor(sc);
  let bf = fract(sc);
  var v1: vec2<f32>;
  var v2: vec2<f32>;
  var v3: vec2<f32>;
  var bw: vec3<f32>;
  if (bf.x > bf.y) {
    v1 = bi;
    v2 = bi + vec2<f32>(1.0, 0.0);
    v3 = bi + vec2<f32>(1.0, 1.0);
    bw = vec3<f32>(1.0 - bf.x, bf.x - bf.y, bf.y);
  } else {
    v1 = bi;
    v2 = bi + vec2<f32>(0.0, 1.0);
    v3 = bi + vec2<f32>(1.0, 1.0);
    bw = vec3<f32>(1.0 - bf.y, bf.y - bf.x, bf.x);
  }
  let w2 = bw * bw;
  let w4 = w2 * w2;
  var w = w4 * w4;
  w /= max(w.x + w.y + w.z, 1e-6);

  var outS = SurfaceSample(vec3<f32>(0.0), 0.0, vec4<f32>(0.0), vec3<f32>(0.0), 0.0, 0.0);
  var wSum = 0.0;
  if (w.x > 0.02) {
    let r1 = i32(floor(sd_hash12(v1 + vec2<f32>(17.3, 4.1)) * 4.0)) & 3;
    let t1 = sample_raw_tap_rot(uv, ddx, ddy, sd_hash22(v1), r1, packed);
    outS.alb += t1.alb * w.x;
    outS.alpha += t1.alpha * w.x;
    outS.mr += t1.mr * w.x;
    outS.rawN += t1.rawN * w.x;
    outS.normalLen += t1.normalLen * w.x;
    outS.height += t1.height * w.x;
    wSum += w.x;
  }
  if (w.y > 0.02) {
    let r2 = i32(floor(sd_hash12(v2 + vec2<f32>(17.3, 4.1)) * 4.0)) & 3;
    let t2 = sample_raw_tap_rot(uv, ddx, ddy, sd_hash22(v2), r2, packed);
    outS.alb += t2.alb * w.y;
    outS.alpha += t2.alpha * w.y;
    outS.mr += t2.mr * w.y;
    outS.rawN += t2.rawN * w.y;
    outS.normalLen += t2.normalLen * w.y;
    outS.height += t2.height * w.y;
    wSum += w.y;
  }
  if (w.z > 0.02) {
    let r3 = i32(floor(sd_hash12(v3 + vec2<f32>(17.3, 4.1)) * 4.0)) & 3;
    let t3 = sample_raw_tap_rot(uv, ddx, ddy, sd_hash22(v3), r3, packed);
    outS.alb += t3.alb * w.z;
    outS.alpha += t3.alpha * w.z;
    outS.mr += t3.mr * w.z;
    outS.rawN += t3.rawN * w.z;
    outS.normalLen += t3.normalLen * w.z;
    outS.height += t3.height * w.z;
    wSum += w.z;
  }
  let invW = 1.0 / max(wSum, 1e-6);
  outS.alb *= invW;
  outS.alpha *= invW;
  outS.mr *= invW;
  outS.rawN *= invW;
  outS.normalLen *= invW;
  outS.height *= invW;
  return outS;
}

fn sample_plank_seg(
  uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>, plankRow: f32, plankLocalV: f32, segIdx: f32, packed: bool
) -> SurfaceSample {
  let srcRow = floor(sd_hash12(vec2<f32>(plankRow, segIdx * 7.13 + 1.9)) * PLANKS_PER_TILE);
  let uOff = sd_hash12(vec2<f32>(plankRow * 3.7 + 0.5, segIdx * 13.37 + 2.3));
  let flipU = select(1.0, -1.0, sd_hash12(vec2<f32>(plankRow + 2.1, segIdx * 5.3 + 9.1)) > 0.5);
  let pUv = vec2<f32>(uv.x * flipU + uOff, (srcRow + plankLocalV) / PLANKS_PER_TILE + PLANK_GROOVE_V);
  let pDdx = vec2<f32>(ddx.x * flipU, ddx.y);
  let pDdy = vec2<f32>(ddy.x * flipU, ddy.y);
  var s = sample_raw_tap(pUv, pDdx, pDdy, packed);
  s.rawN.x *= flipU;
  let tone = 0.90 + 0.20 * sd_hash12(vec2<f32>(plankRow * 1.9 + 3.1, segIdx * 19.1 + 4.7));
  let warm = (sd_hash12(vec2<f32>(plankRow * 2.3 + 6.7, segIdx * 11.7 + 8.3)) - 0.5) * 0.09;
  s.alb *= vec3<f32>(tone * (1.0 + warm), tone, tone * (1.0 - warm));
  return s;
}

fn sample_plank_stochastic(uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>, packed: bool) -> SurfaceSample {
  let shiftedV = uv.y - PLANK_GROOVE_V;
  let plankRow = floor(shiftedV * PLANKS_PER_TILE);
  let plankLocalV = fract(shiftedV * PLANKS_PER_TILE);
  let rowStagger = sd_hash12(vec2<f32>(plankRow, 5.71));
  let uPos = uv.x / 0.85 + rowStagger;
  let seg0 = floor(uPos);
  let segF = fract(uPos);
  var s0 = sample_plank_seg(uv, ddx, ddy, plankRow, plankLocalV, seg0, packed);
  if (segF > 0.86) {
    let blend = smoothstep(0.86, 1.0, segF);
    let s1 = sample_plank_seg(uv, ddx, ddy, plankRow, plankLocalV, seg0 + 1.0, packed);
    s0.alb = mix(s0.alb, s1.alb, blend);
    s0.alpha = mix(s0.alpha, s1.alpha, blend);
    s0.mr = mix(s0.mr, s1.mr, blend);
    s0.rawN = mix(s0.rawN, s1.rawN, blend);
    s0.normalLen = mix(s0.normalLen, s1.normalLen, blend);
    s0.height = mix(s0.height, s1.height, blend);
  }
  return s0;
}

fn sample_surface_plane(
  uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>,
  packed: bool, isoStoch: bool, plankStoch: bool,
  detailScale: f32, detailStr: f32,
) -> SurfaceSample {
  var s: SurfaceSample;
  if (plankStoch) {
    s = sample_plank_stochastic(uv, ddx, ddy, packed);
  } else if (isoStoch) {
    s = sample_iso_stochastic(uv, ddx, ddy, packed);
  } else {
    s = sample_raw_tap(uv, ddx, ddy, packed);
  }
  if (packed && detailStr > 0.0 && detailScale > 0.0) {
    let gradMag = max(length(ddx), length(ddy));
    let distFade = 1.0 - smoothstep(0.008, 0.045, gradMag);
    let dStr = detailStr * distFade;
    if (dStr > 0.002) {
      let det = textureSampleGrad(t_normal, s_linear_repeat, uv * detailScale, ddx * detailScale, ddy * detailScale);
      let dnx = (det.r * 255.0 - 128.0) / 127.0;
      let dny = (det.g * 255.0 - 128.0) / 127.0;
      let dnz = sqrt(max(1.0 - dnx * dnx - dny * dny, 0.0));
      let baseN = normalize(vec3<f32>(s.rawN.xy, max(s.rawN.z, 1e-4)));
      let tN = vec3<f32>(baseN.xy, baseN.z + 1.0);
      let uN = vec3<f32>(-dnx * dStr, -dny * dStr, max(dnz, 1e-4));
      s.rawN = normalize(tN * dot(tN, uN) / max(tN.z, 1e-4) - uN);
      s.mr.g = clamp(s.mr.g + (det.b - 0.5) * 0.28 * dStr, 0.04, 1.0);
      s.mr.r = clamp(s.mr.r * mix(1.0, det.a, 0.50 * dStr), 0.0, 1.0);
    }
  }
  return s;
}

const SW_SNOW_CRIT_COS: f32 = 0.64278761;
const SW_SNOW_FLAT_COS: f32 = 0.81915204;

fn sw_value_noise2(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let uu = f * f * (3.0 - 2.0 * f);
  let a = sd_hash12(i);
  let b = sd_hash12(i + vec2<f32>(1.0, 0.0));
  let c = sd_hash12(i + vec2<f32>(0.0, 1.0));
  let d = sd_hash12(i + vec2<f32>(1.0, 1.0));
  return mix(mix(a, b, uu.x), mix(c, d, uu.x), uu.y);
}

fn sw_puddle_hollow_height(xz: vec2<f32>) -> f32 {
  let n1 = sw_value_noise2(xz * 0.55 + vec2<f32>(3.1, 1.7));
  let n2 = sw_value_noise2(xz * 1.45 + vec2<f32>(9.4, 5.2));
  return clamp(n1 * 0.68 + n2 * 0.32, 0.0, 1.0);
}

fn sw_puddle_ripple_normal(xz: vec2<f32>, timeS: f32, rainStr: f32) -> vec3<f32> {
  if (rainStr <= 0.0) { return vec3<f32>(0.0, 1.0, 0.0); }
  let g = xz * 2.4;
  let ig = floor(g);
  var dh = vec2<f32>(0.0);
  for (var dz: i32 = -1; dz <= 1; dz++) {
    for (var dx: i32 = -1; dx <= 1; dx++) {
      let cell = ig + vec2<f32>(f32(dx), f32(dz));
      let h1 = sd_hash12(cell + vec2<f32>(13.7, 7.3));
      let h2 = sd_hash12(cell + vec2<f32>(29.1, 41.9));
      let h3 = sd_hash12(cell + vec2<f32>(53.3, 19.7));
      let center = cell + vec2<f32>(0.2 + 0.6 * h1, 0.2 + 0.6 * h2);
      let off = g - center;
      let dist = length(off);
      let age = fract(timeS * (0.75 + 0.55 * h3) + h3);
      let radius = age * 0.55;
      let delta = dist - radius;
      let env = exp(-delta * delta * 95.0) * (1.0 - age) * (1.0 - age);
      let waveGrad = (42.0 * cos(delta * 42.0) - 190.0 * delta * sin(delta * 42.0)) * env * 0.0045 * rainStr;
      if (dist > 1e-4) {
        dh += waveGrad * (off / dist);
      }
    }
  }
  return normalize(vec3<f32>(-dh.x, 1.0, -dh.y));
}

fn sw_wet_albedo(dry: vec3<f32>, wet: f32, porosity: f32, metallic: f32) -> vec3<f32> {
  let wp = clamp(wet, 0.0, 1.0) * clamp(porosity, 0.0, 1.0) * (1.0 - clamp(metallic, 0.0, 1.0));
  if (wp <= 0.0) { return dry; }
  let scale = 1.0 - 0.65 * wp;
  let sat = mix(vec3<f32>(1.0), clamp(dry * 0.4 + 0.6, vec3<f32>(0.0), vec3<f32>(1.0)), 0.35 * wp);
  return clamp(dry * scale * sat, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn sw_snow_slope_retention(nGeom: vec3<f32>) -> f32 {
  if (nGeom.y <= SW_SNOW_CRIT_COS) { return 0.0; }
  if (nGeom.y >= SW_SNOW_FLAT_COS) { return 1.0; }
  return clamp((nGeom.y - SW_SNOW_CRIT_COS) / (SW_SNOW_FLAT_COS - SW_SNOW_CRIT_COS), 0.0, 1.0);
}

// --- Layered terrain material evaluation (WGSL port of pbr.frag) ---

fn terrain_mod_pos(a: i32, m: i32) -> i32 {
  let r = a % m;
  return select(r, r + m, r < 0);
}

fn terrain_srgb_to_linear(c_in: vec3<f32>) -> vec3<f32> {
  let c = clamp(c_in, vec3<f32>(0.0), vec3<f32>(1.0));
  return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3<f32>(2.4)), step(vec3<f32>(0.04045), c));
}

fn terrain_fetch_band(band: i32, gx: i32, gz: i32, base_x: i32, base_z: i32, tile: i32, level: i32) -> vec4<f32> {
  let tx = terrain_mod_pos(base_x + gx, tile);
  let tz = terrain_mod_pos(base_z + gz, tile);
  return textureLoad(t_heightMap, vec2<i32>(level * tile + tx, band * tile + tz), 0);
}

fn terrain_bilerp_band(band: i32, gc: vec2<f32>, base_x: i32, base_z: i32, tile: i32, level: i32) -> vec4<f32> {
  let gx0 = i32(floor(gc.x));
  let gz0 = i32(floor(gc.y));
  let f = gc - vec2<f32>(f32(gx0), f32(gz0));
  let c00 = terrain_fetch_band(band, gx0, gz0, base_x, base_z, tile, level);
  let c10 = terrain_fetch_band(band, gx0 + 1, gz0, base_x, base_z, tile, level);
  let c01 = terrain_fetch_band(band, gx0, gz0 + 1, base_x, base_z, tile, level);
  let c11 = terrain_fetch_band(band, gx0 + 1, gz0 + 1, base_x, base_z, tile, level);
  return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

fn terrain_layer_height(layer: i32, uv: vec2<f32>, tileDim: vec2<f32>) -> f32 {
  let inset = 0.5 / max(tileDim, vec2<f32>(16.0));
  let local = inset + fract(uv) * (1.0 - 2.0 * inset);
  let auv = (vec2<f32>(f32(layer & 3), f32(layer >> 2)) + local) * vec2<f32>(0.25, 0.5);
  return textureSampleLevel(t_albedo, s_linear_repeat, auv, 0.0).a;
}

fn terrain_pom_uv(
  uv: vec2<f32>, l0: i32, w0: f32, l1: i32, w1: f32,
  n: vec3<f32>, v: vec3<f32>, depth: f32, tileDim: vec2<f32>,
) -> vec2<f32> {
  var t = vec3<f32>(1.0, 0.0, 0.0) - n * n.x;
  if (dot(t, t) < 1e-8) { return uv; }
  t = normalize(t);
  let b = normalize(cross(n, t));
  let vts = vec3<f32>(dot(v, t), dot(v, b), max(dot(v, n), 0.35));
  let maxOff = (vts.xy / vts.z) * depth;
  let terrainPomSteps: i32 = 4;
  let dUv = maxOff / f32(terrainPomSteps);
  let dLayer = 1.0 / f32(terrainPomSteps);
  var curLayer = 0.0;
  var curUv = uv;
  let wPair = max(w0 + w1, 1e-4);
  let h1Start = select(0.0, terrain_layer_height(l1, curUv, tileDim) * w1, w1 > 0.02);
  var curDepth = 1.0 - (terrain_layer_height(l0, curUv, tileDim) * w0 + h1Start) / wPair;
  for (var i: i32 = 0; i < terrainPomSteps; i++) {
    if (curLayer >= curDepth) { break; }
    curUv -= dUv;
    let h1 = select(0.0, terrain_layer_height(l1, curUv, tileDim) * w1, w1 > 0.02);
    curDepth = 1.0 - (terrain_layer_height(l0, curUv, tileDim) * w0 + h1) / wPair;
    curLayer += dLayer;
  }
  let prevUv = curUv + dUv;
  let h1Prev = select(0.0, terrain_layer_height(l1, prevUv, tileDim) * w1, w1 > 0.02);
  let hPrev = (terrain_layer_height(l0, prevUv, tileDim) * w0 + h1Prev) / wPair;
  let afterDepth = curDepth - curLayer;
  let beforeDepth = (1.0 - hPrev) - (curLayer - dLayer);
  let denom = afterDepth - beforeDepth;
  let wt = select(0.0, clamp(afterDepth / denom, 0.0, 1.0), abs(denom) > 1e-5);
  return mix(curUv, prevUv, wt);
}

struct TerrainTap {
  alb: vec3<f32>,
  height: f32,
  worldN: vec3<f32>,
  rough: f32,
  ao: f32,
};

fn terrain_sample_plane(
  layer: i32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>,
  tileDim: vec2<f32>, baseN: vec3<f32>, nStr: f32, axis: i32,
) -> TerrainTap {
  let ddxC = clamp(ddx * vec2<f32>(0.25, 0.5), vec2<f32>(-0.015, -0.030), vec2<f32>(0.015, 0.030));
  let ddyC = clamp(ddy * vec2<f32>(0.25, 0.5), vec2<f32>(-0.015, -0.030), vec2<f32>(0.015, 0.030));
  let gTile = vec2<f32>(max(abs(ddxC.x), abs(ddyC.x)) * 4.0, max(abs(ddxC.y), abs(ddyC.y)) * 2.0);
  let inset = clamp(max(gTile * 0.75, 0.5 / max(tileDim, vec2<f32>(16.0))), vec2<f32>(0.002), vec2<f32>(0.08));
  let local = inset + fract(uv) * (1.0 - 2.0 * inset);
  let auv = (vec2<f32>(f32(layer & 3), f32(layer >> 2)) + local) * vec2<f32>(0.25, 0.5);
  let ah = textureSampleGrad(t_albedo, s_linear_repeat, auv, ddxC, ddyC);
  let nra = textureSampleGrad(t_metalRough, s_linear_repeat, auv, ddxC, ddyC);
  let tn = ((nra.rg * 255.0 - 128.0) / 127.0) * nStr;
  var wn: vec3<f32>;
  if (axis == 1) {
    wn = normalize(vec3<f32>(baseN.x + tn.x, baseN.y, baseN.z + tn.y));
  } else if (axis == 0) {
    let sx = select(-1.0, 1.0, baseN.x >= 0.0);
    wn = normalize(vec3<f32>(baseN.x, baseN.y + tn.y, baseN.z + tn.x * sx));
  } else {
    let sz = select(-1.0, 1.0, baseN.z >= 0.0);
    wn = normalize(vec3<f32>(baseN.x + tn.x * sz, baseN.y + tn.y, baseN.z));
  }
  return TerrainTap(ah.rgb, ah.a, wn, nra.b, nra.a);
}

fn terrain_sample_layer(
  layer: i32,
  uvX: vec2<f32>, ddxX: vec2<f32>, ddyX: vec2<f32>,
  uvY: vec2<f32>, ddxY: vec2<f32>, ddyY: vec2<f32>,
  uvZ: vec2<f32>, ddxZ: vec2<f32>, ddyZ: vec2<f32>,
  tw: vec3<f32>, tileDim: vec2<f32>, baseN: vec3<f32>, nStr: f32,
) -> TerrainTap {
  if (tw.y > 0.96) {
    return terrain_sample_plane(layer, uvY, ddxY, ddyY, tileDim, baseN, nStr, 1);
  }
  var acc = TerrainTap(vec3<f32>(0.0), 0.0, vec3<f32>(0.0), 0.0, 0.0);
  var wSum = 0.0;
  if (tw.x > 0.04) {
    let tx = terrain_sample_plane(layer, uvX, ddxX, ddyX, tileDim, baseN, nStr, 0);
    acc.alb += tx.alb * tw.x;
    acc.height += tx.height * tw.x;
    acc.worldN += tx.worldN * tw.x;
    acc.rough += tx.rough * tw.x;
    acc.ao += tx.ao * tw.x;
    wSum += tw.x;
  }
  if (tw.y > 0.04) {
    let ty = terrain_sample_plane(layer, uvY, ddxY, ddyY, tileDim, baseN, nStr, 1);
    acc.alb += ty.alb * tw.y;
    acc.height += ty.height * tw.y;
    acc.worldN += ty.worldN * tw.y;
    acc.rough += ty.rough * tw.y;
    acc.ao += ty.ao * tw.y;
    wSum += tw.y;
  }
  if (tw.z > 0.04) {
    let tz = terrain_sample_plane(layer, uvZ, ddxZ, ddyZ, tileDim, baseN, nStr, 2);
    acc.alb += tz.alb * tw.z;
    acc.height += tz.height * tw.z;
    acc.worldN += tz.worldN * tw.z;
    acc.rough += tz.rough * tw.z;
    acc.ao += tz.ao * tw.z;
    wSum += tw.z;
  }
  let invW = 1.0 / max(wSum, 1e-5);
  acc.alb *= invW;
  acc.height *= invW;
  acc.worldN = select(baseN, normalize(acc.worldN), dot(acc.worldN, acc.worldN) > 1e-10);
  acc.rough *= invW;
  acc.ao *= invW;
  return acc;
}

// Single-texel fetch from 2D shadow array slot s (converts GL bottom-left row to WebGPU top-left).
fn fetch_shadow_2d(s: i32, tc: vec2<i32>) -> f32 {
  let atlasH = i32(textureDimensions(t_shadowMaps).y);
  return textureLoad(t_shadowMaps, vec2<i32>(tc.x, atlasH - 1 - tc.y), s, 0).r;
}

// Nearest distance sample from point-light cube shadow slot s (compensates WebGPU render-to-cube Y flip).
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

fn compare_bilinear_cube(s: i32, d: vec3<f32>, res: f32, refDist: f32) -> f32 {
  let ad = abs(d);
  var fnv: vec3<f32>;
  var du: vec3<f32>;
  var dv: vec3<f32>;
  var uu: f32;
  var vv: f32;
  if (ad.x >= ad.y && ad.x >= ad.z) {
    let ma = max(ad.x, 1e-6);
    if (d.x >= 0.0) {
      fnv = vec3<f32>(1.0, 0.0, 0.0); du = vec3<f32>(0.0, 0.0, -1.0); dv = vec3<f32>(0.0, -1.0, 0.0);
      uu = -d.z / ma; vv = -d.y / ma;
    } else {
      fnv = vec3<f32>(-1.0, 0.0, 0.0); du = vec3<f32>(0.0, 0.0, 1.0); dv = vec3<f32>(0.0, -1.0, 0.0);
      uu = d.z / ma; vv = -d.y / ma;
    }
  } else if (ad.y >= ad.x && ad.y >= ad.z) {
    let ma = max(ad.y, 1e-6);
    if (d.y >= 0.0) {
      fnv = vec3<f32>(0.0, 1.0, 0.0); du = vec3<f32>(1.0, 0.0, 0.0); dv = vec3<f32>(0.0, 0.0, 1.0);
      uu = d.x / ma; vv = d.z / ma;
    } else {
      fnv = vec3<f32>(0.0, -1.0, 0.0); du = vec3<f32>(1.0, 0.0, 0.0); dv = vec3<f32>(0.0, 0.0, -1.0);
      uu = d.x / ma; vv = -d.z / ma;
    }
  } else {
    let ma = max(ad.z, 1e-6);
    if (d.z >= 0.0) {
      fnv = vec3<f32>(0.0, 0.0, 1.0); du = vec3<f32>(1.0, 0.0, 0.0); dv = vec3<f32>(0.0, -1.0, 0.0);
      uu = d.x / ma; vv = -d.y / ma;
    } else {
      fnv = vec3<f32>(0.0, 0.0, -1.0); du = vec3<f32>(-1.0, 0.0, 0.0); dv = vec3<f32>(0.0, -1.0, 0.0);
      uu = -d.x / ma; vv = -d.y / ma;
    }
  }
  let p = (vec2<f32>(uu, vv) * 0.5 + 0.5) * res - 0.5;
  let i0 = floor(p);
  let f = p - i0;
  let invRes = 2.0 / max(res, 1.0);
  let ndc0 = (i0 + 0.5) * invRes - 1.0;
  let ndc1 = ndc0 + invRes;
  let b00 = select(1.0, 0.0, sample_shadow_cube(s, fnv + du * ndc0.x + dv * ndc0.y) < refDist);
  let b10 = select(1.0, 0.0, sample_shadow_cube(s, fnv + du * ndc1.x + dv * ndc0.y) < refDist);
  let b01 = select(1.0, 0.0, sample_shadow_cube(s, fnv + du * ndc0.x + dv * ndc1.y) < refDist);
  let b11 = select(1.0, 0.0, sample_shadow_cube(s, fnv + du * ndc1.x + dv * ndc1.y) < refDist);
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
      lit += compare_bilinear_cube(s, (p + off) - lp, f32(dim), refDist);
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
  var baseCascade: i32 = 0;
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
  for (var pidx: i32 = 0; pidx < 2; pidx++) {
    if (pidx == 1 && blendW <= 0.0) { break; }
    let ci = select(0, select(baseCascade + 1, baseCascade, pidx == 0), cascaded);
    var cm = u.u_shadowMat[s];
    if (cascaded && ci == 1) { cm = u.u_shadowCascadeMat1; }
    else if (cascaded && ci == 2) { cm = u.u_shadowCascadeMat2; }
    var co = vec2<i32>(0, 0);
    if (cascaded && ci == 1) { co = vec2<i32>(q, 0); }
    else if (cascaded && ci == 2) { co = vec2<i32>(0, q); }
    var ct = select(prm.x * length(lp - x), prm.x, sun);
    if (cascaded) {
      ct = select(select(u.u_shadowCascadeTexels.z, u.u_shadowCascadeTexels.y, ci == 1), u.u_shadowCascadeTexels.x, ci == 0);
    }
    let vPass = shadow_factor_slice(s, kind, cm, co, q, ct, prm.y, x, n, l, lp, rot);
    vis = select(mix(vis, vPass, blendW), vPass, pidx == 0);
  }
  return vis;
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
  // Precompute UV & triplanar derivatives in uniform control flow for textureSampleGrad.
  let baseUv = in.v_uv * ud.u_uvScale.xy + ud.u_triplanar.xy;
  let ddx_uv = dpdx(baseUv);
  let ddy_uv = dpdy(baseUv);
  let ts = select(1.0, ud.u_triplanar.z, ud.u_triplanar.z > 0.0);
  let uvX = in.v_world.zy * ts + ud.u_triplanar.xy;
  let uvY = in.v_world.xz * ts + ud.u_triplanar.xy;
  let uvZ = in.v_world.xy * ts + ud.u_triplanar.xy;
  let ddx_x = dpdx(uvX); let ddy_x = dpdy(uvX);
  let ddx_y = dpdx(uvY); let ddy_y = dpdy(uvY);
  let ddx_z = dpdx(uvZ); let ddy_z = dpdy(uvZ);

  let sdFlags = i32(ud.u_surfaceDetail.w + 0.5);
  let sdPacked = (sdFlags & 1) != 0;
  let sdIsoStoch = (sdFlags & 2) != 0;
  let sdPlankStoch = (sdFlags & 4) != 0;
  let sdTerrain = (sdFlags & 8) != 0;
  let sdDetailScale = ud.u_surfaceDetail.x;
  let sdDetailStr = ud.u_surfaceDetail.y;

  var n = normalize(in.v_normal);
  let v = normalize(u.u_eye.xyz - in.v_world);
  if (u.u_foliage.z > 0.5) {
    if (!in.front_facing) { n = -n; }
  } else if (dot(n, v) < 0.0) {
    n = -n;
  }
  let nGeom = n;

  var texAlb = vec3<f32>(0.0);
  var texAlpha = 1.0;
  var mr = vec4<f32>(0.0);
  var normalLen = 1.0;
  var surfHeight = 1.0;
  var terrainSnow = 0.0;

  if (sdTerrain) {
    let geomN = n;
    let terrainWorld = in.v_world + vec3<f32>(ud.u_triplanar.x, 0.0, ud.u_triplanar.y);
    let camDist = length(u.u_eye.xyz - in.v_world);
    let tBaseX = i32(round(u.u_terrainAtlas.x));
    let tBaseZ = i32(round(u.u_terrainAtlas.y));
    let tTile = max(i32(round(u.u_terrainAtlas.z)), 1);
    let tLevel = i32(round(u.u_terrainAtlas.w));
    let farMix = smoothstep(95.0, 340.0, camDist);
    let gxn = i32(round(in.v_uv2.x));
    let gzn = i32(round(in.v_uv2.y));
    var band0 = terrain_fetch_band(0, gxn, gzn, tBaseX, tBaseZ, tTile, tLevel);
    if (band0.a < 0.98 && band0.b > 0.004) {
      band0 = terrain_bilerp_band(0, in.v_uv2, tBaseX, tBaseZ, tTile, tLevel);
    }
    var splatA: vec4<f32>;
    var splatB: vec4<f32>;
    if (farMix < 0.995) {
      splatA = terrain_bilerp_band(1, in.v_uv2, tBaseX, tBaseZ, tTile, tLevel);
      splatB = terrain_bilerp_band(2, in.v_uv2, tBaseX, tBaseZ, tTile, tLevel);
    } else {
      splatA = terrain_fetch_band(1, gxn, gzn, tBaseX, tBaseZ, tTile, tLevel);
      splatB = terrain_fetch_band(2, gxn, gzn, tBaseX, tBaseZ, tTile, tLevel);
    }
    terrainSnow = clamp(splatB.y, 0.0, 1.0);
    let wetW = clamp(splatB.z, 0.0, 1.0);
    var farAlb = vec3<f32>(0.18);
    var farRough = 0.85;
    if (farMix > 0.005) {
      let farRaw = terrain_bilerp_band(3, in.v_uv2, tBaseX, tBaseZ, tTile, tLevel);
      farAlb = terrain_srgb_to_linear(farRaw.rgb);
      farRough = clamp(farRaw.a, 0.16, 0.96);
    }

    var surfAlb = farAlb;
    var surfN = geomN;
    var surfRough = farRough;
    var surfAo = 1.0;

    if (farMix < 0.995) {
      var weights = array<f32, 8>(
        splatA.r, splatA.g, splatA.b, splatA.a,
        splatB.r, splatB.g, splatB.b, splatB.a,
      );
      var i0: i32 = 0; var w0 = -1.0;
      var i1: i32 = 1; var w1 = -1.0;
      var i2: i32 = 2; var w2 = -1.0;
      for (var li: i32 = 0; li < 8; li++) {
        let wl = weights[li];
        if (wl > w0) {
          i2 = i1; w2 = w1;
          i1 = i0; w1 = w0;
          i0 = li; w0 = wl;
        } else if (wl > w1) {
          i2 = i1; w2 = w1;
          i1 = li; w1 = wl;
        } else if (wl > w2) {
          i2 = li; w2 = wl;
        }
      }
      w0 = max(w0, 0.0); w1 = max(w1, 0.0); w2 = max(w2, 0.0);
      let topSum = w0 + w1 + w2;
      if (topSum > 1e-4) {
        w0 /= topSum; w1 /= topSum; w2 /= topSum;
      } else {
        i0 = 0; w0 = 1.0; w1 = 0.0; w2 = 0.0;
      }

      let tileDim = vec2<f32>(textureDimensions(t_albedo)) * vec2<f32>(0.25, 0.5);
      let tUvX = terrainWorld.zy * ts;
      var tUvY = terrainWorld.xz * ts;
      let tUvZ = terrainWorld.xy * ts;
      let pomDepth = u_parallax() * (1.0 - smoothstep(14.0, 38.0, camDist)) * smoothstep(0.55, 0.85, geomN.y);
      if (pomDepth > 0.0005) {
        tUvY = terrain_pom_uv(tUvY, i0, w0, i1, w1, geomN, v, pomDepth, tileDim);
      }
      let tw = triplanar_weights(geomN);
      let nStr = clamp(ud.u_uvScale.z, 0.0, 1.5);
      let tap0 = terrain_sample_layer(i0, tUvX, ddx_x, ddy_x, tUvY, ddx_y, ddy_y, tUvZ, ddx_z, ddy_z, tw, tileDim, geomN, nStr);
      var b0 = 1.0;
      var b1 = 0.0;
      var b2 = 0.0;
      var tap1 = tap0;
      var tap2 = tap0;
      if (w1 > 0.02) {
        tap1 = terrain_sample_layer(i1, tUvX, ddx_x, ddy_x, tUvY, ddx_y, ddy_y, tUvZ, ddx_z, ddy_z, tw, tileDim, geomN, nStr);
        if (w2 > 0.08) {
          tap2 = terrain_sample_layer(i2, tUvX, ddx_x, ddy_x, tUvY, ddx_y, ddy_y, tUvZ, ddx_z, ddy_z, tw, tileDim, geomN, nStr);
        }
        let blendDepth = 0.22;
        let s0 = tap0.height * 0.48 + w0;
        let s1 = tap1.height * 0.48 + w1;
        let s2 = select(-1.0, tap2.height * 0.48 + w2, w2 > 0.08);
        let sMax = max(s0, max(s1, s2));
        b0 = max(s0 - (sMax - blendDepth), 0.0);
        b1 = max(s1 - (sMax - blendDepth), 0.0);
        b2 = select(0.0, max(s2 - (sMax - blendDepth), 0.0), w2 > 0.08);
        let bSum = max(b0 + b1 + b2, 1e-5);
        b0 /= bSum; b1 /= bSum; b2 /= bSum;
      }
      let detAlb = tap0.alb * b0 + tap1.alb * b1 + tap2.alb * b2;
      var detN = normalize(tap0.worldN * b0 + tap1.worldN * b1 + tap2.worldN * b2);
      var detRough = tap0.rough * b0 + tap1.rough * b1 + tap2.rough * b2;
      var detAo = tap0.ao * b0 + tap1.ao * b1 + tap2.ao * b2;

      let detFade = (1.0 - smoothstep(20.0, 75.0, camDist)) * sdDetailStr;
      if (detFade > 0.005 && sdDetailScale > 0.0) {
        var det: vec4<f32>;
        if (tw.y > 0.96) {
          det = textureSampleGrad(t_normal, s_linear_repeat, tUvY * sdDetailScale, ddx_y * sdDetailScale, ddy_y * sdDetailScale);
        } else {
          det = textureSampleGrad(t_normal, s_linear_repeat, tUvY * sdDetailScale, ddx_y * sdDetailScale, ddy_y * sdDetailScale) * tw.y
              + textureSampleGrad(t_normal, s_linear_repeat, tUvX * sdDetailScale, ddx_x * sdDetailScale, ddy_x * sdDetailScale) * tw.x
              + textureSampleGrad(t_normal, s_linear_repeat, tUvZ * sdDetailScale, ddx_z * sdDetailScale, ddy_z * sdDetailScale) * tw.z;
        }
        let dn = ((det.rg * 255.0 - 128.0) / 127.0) * detFade;
        let dOff = select(
          vec3<f32>(dn.x * (tw.y + tw.z), dn.y * (tw.x + tw.z), dn.y * tw.y + dn.x * tw.x),
          vec3<f32>(dn.x, 0.0, dn.y),
          tw.y > 0.96,
        );
        detN = normalize(detN + dOff);
        detRough = clamp(detRough + (det.b - 0.5) * 0.28 * detFade, 0.08, 0.98);
        detAo = clamp(detAo * mix(1.0, det.a, 0.55 * detFade), 0.35, 1.0);
      }
      surfAlb = mix(detAlb, farAlb, farMix);
      surfN = normalize(mix(detN, geomN, farMix));
      surfRough = mix(detRough, farRough, farMix);
      surfAo = mix(detAo, 1.0, farMix);
    }

    let rockCliff = max(splatA.b, smoothstep(0.55, 0.85, 1.0 - clamp(geomN.y, 0.0, 1.0)));
    if (rockCliff > 0.06) {
      let warp = sd_value_noise2(terrainWorld.xz * 0.032 + vec2<f32>(2.1, 5.7)) * 6.5;
      let bed = sin((terrainWorld.y + warp) * 0.48) * 0.55 + sin((terrainWorld.y + warp * 1.4) * 1.35) * 0.30
              + (sd_value_noise2(vec2<f32>(terrainWorld.x * 0.04 + terrainWorld.z * 0.04, (terrainWorld.y + warp) * 0.35)) * 2.0 - 1.0) * 0.35;
      let crag = sd_value_noise3(terrainWorld * 0.14 + vec3<f32>(8.3, 3.1, 1.9)) * 2.0 - 1.0;
      let strataShade = 1.0 + rockCliff * (0.24 * bed + 0.18 * crag);
      surfAlb = clamp(surfAlb * strataShade, vec3<f32>(0.0), vec3<f32>(1.0));
      surfN = normalize(surfN + vec3<f32>(0.0, 0.32 * bed * rockCliff, 0.0) + vec3<f32>(crag, 0.0, -crag) * (0.18 * rockCliff));
      surfRough = clamp(surfRough + 0.08 * rockCliff * (0.5 - 0.5 * bed), 0.40, 0.98);
    }

    if (ud.u_surfaceDetail.z > 0.0) {
      let m16 = sd_value_noise2(terrainWorld.xz * 0.0625 + vec2<f32>(1.7, 4.1));
      let m64 = sd_value_noise2(terrainWorld.xz * 0.015625 + vec2<f32>(9.2, 3.8));
      let m256 = sd_value_noise2(terrainWorld.xz * 0.00390625 + vec2<f32>(5.3, 7.9));
      let macroV = (m16 * 0.35 + m64 * 0.40 + m256 * 0.25) * 2.0 - 1.0;
      let mWarm = sd_value_noise2(terrainWorld.xz * 0.03125 + vec2<f32>(7.1, 6.3)) * 2.0 - 1.0;
      let mv = ud.u_surfaceDetail.z * (1.0 - 0.55 * terrainSnow);
      let tintVar = vec3<f32>(
        1.0 + mv * (macroV * 1.05 + mWarm * 0.28),
        1.0 + mv * (macroV * 0.98),
        1.0 + mv * (macroV * 1.05 - mWarm * 0.30),
      );
      surfAlb = clamp(surfAlb * tintVar, vec3<f32>(0.0), vec3<f32>(1.0));
      surfRough = clamp(surfRough * (1.0 - mv * macroV * 0.42), 0.10, 0.98);
      if (farMix > 0.05) {
        let m16x = sd_value_noise2((terrainWorld.xz + vec2<f32>(4.0, 0.0)) * 0.0625 + vec2<f32>(1.7, 4.1));
        let m16z = sd_value_noise2((terrainWorld.xz + vec2<f32>(0.0, 4.0)) * 0.0625 + vec2<f32>(1.7, 4.1));
        let farGrad = vec2<f32>(m16x - m16, m16z - m16) * (0.85 * farMix);
        surfN = normalize(surfN + vec3<f32>(farGrad.x, 0.0, farGrad.y));
      }
    }

    if (wetW > 0.02) {
      let puddleN = sd_value_noise2(terrainWorld.xz * 0.125 + vec2<f32>(3.7, 8.1));
      let puddle = smoothstep(0.52, 0.78, puddleN) * wetW * smoothstep(0.82, 0.98, geomN.y);
      surfAlb *= 1.0 - (0.14 * wetW + 0.16 * puddle) * (1.0 - terrainSnow);
      surfRough = mix(surfRough, mix(0.32, 0.12, puddle), wetW * 0.72);
      surfN = normalize(mix(surfN, vec3<f32>(0.0, 1.0, 0.0), puddle * 0.65));
    }

    let overlayCode = floor(band0.a * 255.0 + 0.5);
    if (overlayCode >= 250.5 && overlayCode <= 254.5) {
      let ovBand = terrain_bilerp_band(0, in.v_uv2, tBaseX, tBaseZ, tTile, tLevel);
      let ovW = clamp(ovBand.b, 0.0, 1.0);
      if (overlayCode > 253.5) {
        let ashN = sd_value_noise2(terrainWorld.xz * 0.55 + vec2<f32>(4.3, 1.9));
        let sootN = sd_value_noise2(terrainWorld.xz * 1.85 + vec2<f32>(9.1, 6.4));
        let charcoal = mix(vec3<f32>(0.016, 0.015, 0.014), vec3<f32>(0.055, 0.052, 0.048), ashN * 0.65 + sootN * 0.35);
        let ashPatch = smoothstep(0.58, 0.88, ashN) * ovW;
        let charCol = mix(charcoal, vec3<f32>(0.145, 0.140, 0.134), ashPatch * 0.62);
        surfAlb = mix(surfAlb, charCol, ovW);
        surfRough = mix(surfRough, 0.94, ovW * 0.85);
      } else if (overlayCode > 252.5) {
        let crevN = sd_value_noise2(terrainWorld.xz * 0.42 + vec2<f32>(2.7, 7.3));
        let ogive = 0.5 + 0.5 * sin(terrainWorld.x * 1.15 + crevN * 3.5);
        let blueIce = mix(vec3<f32>(0.085, 0.28, 0.52), vec3<f32>(0.24, 0.50, 0.72), 0.55 * crevN + 0.45 * ogive);
        surfAlb = mix(surfAlb, blueIce, ovW);
        surfRough = mix(surfRough, mix(0.20, 0.36, crevN), ovW * 0.85);
        surfN = normalize(surfN + vec3<f32>((ogive - 0.5) * 0.14 * ovW, 0.0, (crevN - 0.5) * 0.14 * ovW));
      } else if (overlayCode > 251.5) {
        let poreN = sd_value_noise2(terrainWorld.xz * 0.95 + vec2<f32>(6.2, 3.1));
        let basalt = mix(vec3<f32>(0.022, 0.022, 0.025), vec3<f32>(0.058, 0.055, 0.052), poreN);
        surfAlb = mix(surfAlb, basalt, ovW);
        surfRough = mix(surfRough, mix(0.72, 0.92, poreN), ovW * 0.80);
      } else {
        let tintRaw = terrain_bilerp_band(3, in.v_uv2, tBaseX, tBaseZ, tTile, tLevel);
        let tintAlb = terrain_srgb_to_linear(tintRaw.rgb);
        let tintRough = clamp(tintRaw.a, 0.14, 0.96);
        surfAlb = mix(surfAlb, tintAlb, ovW);
        surfRough = mix(surfRough, tintRough, ovW * 0.75);
      }
    } else if (band0.a < 0.98 && band0.b > 0.004) {
      let wCode = band0.b * 255.0;
      if (wCode >= 127.5) {
        let depthT = clamp((wCode - 128.0) / 127.0, 0.0, 1.0);
        let lakeCol = mix(vec3<f32>(0.05, 0.26, 0.34), vec3<f32>(0.015, 0.09, 0.20), depthT);
        surfAlb = mix(surfAlb, lakeCol, 0.92);
        surfRough = mix(surfRough, 0.12, 0.92);
        surfN = normalize(mix(surfN, vec3<f32>(0.0, 1.0, 0.0), 0.85));
      } else {
        let rivT = smoothstep(0.04, 0.65, wCode / 127.0);
        let rivCol = mix(vec3<f32>(0.05, 0.20, 0.28), vec3<f32>(0.09, 0.30, 0.40), rivT);
        surfAlb = mix(surfAlb, rivCol, rivT * 0.85);
        surfRough = mix(surfRough, 0.16, rivT * 0.85);
      }
    }

    texAlb = surfAlb;
    mr = vec4<f32>(surfAo, surfRough, 0.0, 1.0);
    n = surfN;
    normalLen = 1.0;
  } else if (ud.u_triplanar.w > 0.5) {
    let tw = triplanar_weights(n);
    surfHeight = 0.0;
    texAlpha = 0.0;
    var triN = vec3<f32>(0.0);
    let strength = clamp(ud.u_uvScale.z, 0.0, 1.0);
    var triLen = 0.0;
    if (tw.x > 0.005) {
      let sx = sample_surface_plane(uvX, ddx_x, ddy_x, sdPacked, sdIsoStoch, sdPlankStoch, sdDetailScale, sdDetailStr);
      texAlb += sx.alb * tw.x;
      texAlpha += sx.alpha * tw.x;
      mr += sx.mr * tw.x;
      surfHeight += sx.height * tw.x;
      triLen += mix(1.0, clamp(sx.normalLen, 0.0, 1.0), strength) * tw.x;
      let nx = vec3<f32>(sx.rawN.xy * ud.u_uvScale.z, sx.rawN.z);
      triN += normalize(vec3<f32>(n.x, n.y + nx.y, n.z + nx.x)) * tw.x;
    }
    if (tw.y > 0.005) {
      let sy = sample_surface_plane(uvY, ddx_y, ddy_y, sdPacked, sdIsoStoch, sdPlankStoch, sdDetailScale, sdDetailStr);
      texAlb += sy.alb * tw.y;
      texAlpha += sy.alpha * tw.y;
      mr += sy.mr * tw.y;
      surfHeight += sy.height * tw.y;
      triLen += mix(1.0, clamp(sy.normalLen, 0.0, 1.0), strength) * tw.y;
      let ny = vec3<f32>(sy.rawN.xy * ud.u_uvScale.z, sy.rawN.z);
      triN += normalize(vec3<f32>(n.x + ny.x, n.y, n.z + ny.y)) * tw.y;
    }
    if (tw.z > 0.005) {
      let sz = sample_surface_plane(uvZ, ddx_z, ddy_z, sdPacked, sdIsoStoch, sdPlankStoch, sdDetailScale, sdDetailStr);
      texAlb += sz.alb * tw.z;
      texAlpha += sz.alpha * tw.z;
      mr += sz.mr * tw.z;
      surfHeight += sz.height * tw.z;
      triLen += mix(1.0, clamp(sz.normalLen, 0.0, 1.0), strength) * tw.z;
      let nz = vec3<f32>(sz.rawN.xy * ud.u_uvScale.z, sz.rawN.z);
      triN += normalize(vec3<f32>(n.x + nz.x, n.y + nz.y, n.z)) * tw.z;
    }
    normalLen = select(1.0, triLen, triLen > 0.0);
    if (dot(triN, triN) > 1e-12) {
      let triNLen = length(triN);
      normalLen *= clamp(triNLen, 0.0, 1.0);
      n = triN / triNLen;
    }
  } else {
    let uv = parallax_uv(baseUv, n, v, in.v_tangent);
    let sp = sample_surface_plane(uv, ddx_uv, ddy_uv, sdPacked, sdIsoStoch, sdPlankStoch, sdDetailScale, sdDetailStr);
    let mn = apply_tangent_normal(n, sp.rawN, sp.normalLen, in.v_tangent);
    n = mn.n;
    normalLen = mn.len;
    texAlb = sp.alb;
    texAlpha = sp.alpha;
    mr = sp.mr;
    surfHeight = sp.height;
  }
  if (u.u_foliage.x > 0.0 && texAlpha < u.u_foliage.x) { discard; }

  let aaVar = specular_aa_variance(normalLen, dpdx(n), dpdy(n));
  // 4x4 Bayer ordered-dither LOD cross-fade (placed after derivative ops).
  let lodFade = select(u.u_lodFade.x, in.v_tint.a, in.v_tint.a < 0.999);
  if (lodFade != 0.0 && lodFade < 0.999) {
    let thr = bayer4x4(gl_frag_coord(in.pos));
    if (lodFade > 0.0) {
      if (thr >= lodFade) { discard; }
    } else {
      if (thr < -lodFade) { discard; }
    }
  }

  var t = in.v_tangent.xyz - n * dot(n, in.v_tangent.xyz);
  if (dot(t, t) < 1e-12) {
    let helper = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.x) < 0.9);
    t = normalize(cross(n, helper));
  } else {
    t = normalize(t);
  }
  var b = cross(n, t) * select(1.0, -1.0, in.v_tangent.w < 0.0);
  if (ud.u_coat.w != 0.0) {
    let cr = cos(ud.u_coat.w);
    let sr = sin(ud.u_coat.w);
    let tr = t * cr + b * sr;
    b = b * cr - t * sr;
    t = tr;
  }

  var color = ud.u_color.rgb * in.v_tint.rgb * texAlb;
  let ao = select(mr.r, 1.0, u.u_snow.x > 0.0 && u.u_snow.w > 0.5);
  var baseRough = ud.u_surface.x * mr.g;
  if (!sdTerrain && ud.u_surfaceDetail.z > 0.0) {
    let m1 = sd_value_noise3(in.v_world * 0.45 + vec3<f32>(1.3, 2.7, 4.1));
    let m2 = sd_value_noise3(in.v_world * 1.35 + vec3<f32>(9.2, 5.4, 3.8));
    let macroV = (m1 * 0.65 + m2 * 0.35) * 2.0 - 1.0;
    let mWarm = sd_value_noise3(in.v_world * 0.35 + vec3<f32>(7.1, 1.9, 6.3)) * 2.0 - 1.0;
    let mv = ud.u_surfaceDetail.z;
    let tintVar = vec3<f32>(
      1.0 + mv * (macroV * 0.85 + mWarm * 0.22),
      1.0 + mv * (macroV * 0.80),
      1.0 + mv * (macroV * 0.85 - mWarm * 0.25),
    );
    color = clamp(color * tintVar, vec3<f32>(0.0), vec3<f32>(1.0));
    baseRough = clamp(baseRough * (1.0 - mv * macroV * 0.45), MIN_ROUGHNESS, 1.0);
  }
  var r = specular_aa_roughness(baseRough, aaVar);
  var a = r * r;
  var coatStr = clamp(ud.u_coat.x, 0.0, 1.0);
  var coatRough = specular_aa_roughness(ud.u_coat.y, aaVar);
  let sheenRough = specular_aa_roughness(ud.u_sheen.w, aaVar);
  var metallic = clamp(ud.u_surface.y * mr.b, 0.0, 1.0);
  var transmission = clamp(ud.u_surface.z, 0.0, 1.0);
  var ior = select(1.5, ud.u_surface.w, ud.u_surface.w > 0.0);

  // Lived-in per-vertex wear (crates/simbiguity-render/src/wear.rs):
  // R = dust cover, G = worn through (edges/scuffs), B = handling smudge, A = tint shift.
  if (ud.u_wearBare.w > 0.5 && in.v_wear.r + in.v_wear.g + in.v_wear.b + in.v_wear.a > 0.001) {
    let hSample = clamp(surfHeight, 0.0, 1.0);
    let wDust = clamp(in.v_wear.r * mix(0.92, 1.08, 1.0 - hSample), 0.0, 1.0);
    let wWorn = clamp(in.v_wear.g * mix(0.85, 1.15, hSample), 0.0, 1.0);
    let wSmudge = clamp(in.v_wear.b, 0.0, 1.0);
    let wTint = clamp(in.v_wear.a, 0.0, 1.0);

    if (wTint > 0.0) {
      color = mix(color, ud.u_wearTint.rgb, 0.72 * wTint);
      if (ud.u_wearTint.w > 0.5) {
        r = mix(r, 0.78, 0.65 * wTint);
        metallic *= (1.0 - 0.70 * wTint);
      }
    }
    if (wWorn > 0.0) {
      color = mix(color, ud.u_wearBare.rgb, 0.65 * wWorn);
      r = mix(r, max(r, 0.82), 0.60 * wWorn);
      coatStr *= (1.0 - 0.90 * wWorn);
    }
    if (wSmudge > 0.0) {
      r = mix(r, 0.44, 0.70 * wSmudge);
      coatRough = clamp(coatRough + 0.25 * wSmudge, MIN_ROUGHNESS, 1.0);
    }
    if (wDust > 0.0) {
      color = mix(color, vec3<f32>(0.56, 0.53, 0.47), 0.78 * wDust);
      r = mix(r, 0.96, 0.85 * wDust);
      metallic *= (1.0 - 0.85 * wDust);
      coatStr *= (1.0 - 0.90 * wDust);
    }
    a = r * r;
  }

  var snowCov = 0.0;
  var snowGlintStr = u.u_snow.z;
  let swActive = u.u_weatherSurface.x + u.u_weatherSurface.z + u.u_weatherSurface.w + u.u_weatherSnow.x;
  if (swActive > 0.0) {
    let waFlags = i32(u.u_weatherAnim.w + 0.5);
    let hasHMap = (waFlags & 1) != 0;
    let hasPackedH = (waFlags & 2) != 0;
    let fullPuddle = (waFlags & 4) != 0;
    var wet = clamp(u.u_weatherSurface.x, 0.0, 1.0);
    let porosity = clamp(u.u_weatherSurface.y, 0.0, 1.0);
    let puddleLvl = clamp(u.u_weatherSurface.z, 0.0, 1.0);
    let dustLvl = clamp(u.u_weatherSurface.w, 0.0, 1.0);
    let swExp = clamp(u.u_weatherSnow.w, 0.0, 1.0);

    if (dustLvl > 0.0) {
      let crevice = clamp(1.0 - ao, 0.0, 1.0);
      let wash = 1.0 - 0.85 * wet * swExp;
      let ledge = clamp(nGeom.y, 0.0, 1.0) * 0.55;
      let dustMask = clamp(dustLvl * (ledge * wash + crevice * 0.75), 0.0, 0.72);
      let grimeMask = clamp(dustLvl * crevice * 0.85, 0.0, 0.65);
      color = mix(color, vec3<f32>(0.36, 0.33, 0.28), dustMask);
      color = mix(color, vec3<f32>(0.10, 0.095, 0.085), grimeMask);
      let dg = max(dustMask, grimeMask);
      r = mix(r, 0.94, dg);
      metallic *= (1.0 - dg);
    }

    let macroH = sw_puddle_hollow_height(in.v_world.xz);
    var hollowH = macroH;
    if (hasHMap) {
      let hm = textureSampleLevel(t_heightMap, s_linear_repeat, baseUv, 0.0).r;
      hollowH = mix(macroH, hm, 0.55);
    } else if (hasPackedH) {
      hollowH = mix(macroH, surfHeight, 0.55);
    }
    let upMask = smoothstep(0.82, 0.96, nGeom.y);
    var puddleMask = 0.0;
    if (puddleLvl > 0.0 && upMask > 0.0) {
      if (fullPuddle || puddleLvl >= 0.999) {
        puddleMask = upMask * puddleLvl;
      } else {
        let depth = puddleLvl - hollowH;
        puddleMask = upMask * smoothstep(-0.04, 0.08, depth);
        let rim = upMask * smoothstep(-0.16, 0.02, depth);
        wet = max(wet, rim);
      }
    }
    wet = max(wet, puddleMask);

    if (wet > 0.0) {
      color = sw_wet_albedo(color, wet, porosity, metallic);
      r = mix(r, min(r, 0.10), wet * 0.85);
      let filmCoat = 0.55 * wet * (1.0 - metallic) * (1.0 - puddleMask);
      if (filmCoat > coatStr) {
        coatStr = filmCoat;
        coatRough = min(coatRough, 0.08);
      }
    }

    if (puddleMask > 0.0) {
      color *= (1.0 - 0.32 * puddleMask);
      r = mix(r, 0.015, puddleMask);
      metallic *= (1.0 - puddleMask);
      ior = mix(ior, 1.333, puddleMask);
      coatStr *= (1.0 - puddleMask);
      let rippleN = sw_puddle_ripple_normal(in.v_world.xz, u.u_weatherAnim.y, u.u_weatherAnim.x * swExp);
      n = normalize(mix(n, rippleN, puddleMask));
    }
    a = r * r;

    if (u.u_weatherSnow.x > 0.0) {
      let snowUp = sw_snow_slope_retention(nGeom);
      let wSnowCov = clamp(u.u_weatherSnow.x * snowUp, 0.0, 1.0);
      if (wSnowCov > 0.0) {
        let sAlb = clamp(u.u_weatherSnow.y, 0.50, 0.95);
        let snowColor = vec3<f32>(sAlb * 0.96, sAlb * 0.99, min(sAlb * 1.03, 0.97));
        let snowRough = mix(0.68, 0.84, clamp((sAlb - 0.50) / 0.35, 0.0, 1.0));
        color = mix(color, snowColor, wSnowCov);
        r = mix(r, snowRough, wSnowCov);
        a = r * r;
        metallic *= (1.0 - wSnowCov);
        transmission *= (1.0 - wSnowCov);
        ior = mix(ior, 1.309, wSnowCov);
        coatStr *= (1.0 - wSnowCov);
        snowCov = max(snowCov, wSnowCov);
        snowGlintStr = max(snowGlintStr, u.u_weatherSnow.z);
      }
    }
  }

  if (u.u_snow.x > 0.0) {
    let mask = select(1.0, mr.r, u.u_snow.w > 0.5);
    let legSnow = clamp(u.u_snow.x * mask, 0.0, 1.0);
    if (legSnow > 0.0) {
      let sAlb = clamp(u.u_snow.y, 0.45, 0.95);
      let snowColor = vec3<f32>(sAlb * 0.96, sAlb * 0.99, min(sAlb * 1.03, 0.97));
      let snowRough = mix(0.68, 0.84, clamp((sAlb - 0.50) / 0.35, 0.0, 1.0));
      color = mix(color, snowColor, legSnow);
      r = mix(r, snowRough, legSnow);
      a = r * r;
      metallic = mix(metallic, 0.0, legSnow);
      transmission = mix(transmission, 0.0, legSnow);
      ior = mix(ior, 1.309, legSnow);
      snowCov = max(snowCov, legSnow);
    }
  }
  if (sdTerrain && terrainSnow > 0.01) {
    snowCov = max(snowCov, terrainSnow);
    snowGlintStr = max(snowGlintStr, 0.45);
  }

  let df0 = dielectric_f0(ior);
  let f0 = df0 * (1.0 - metallic) + color * metallic;
  let nv = clamp(dot(n, v), 0.0, 1.0);
  let filmV = effective_film_v(in.v_uv, n);
  let ms = select(vec3<f32>(1.0), multiscatter_scale(f0, sample_ess_lut(nv, r)), ud.u_uvScale.w > 0.5);
  let fv = eval_fresnel(f0, nv, filmV);

  let baked = ud.u_bakedParams.x > 0.5;
  let rtGi = !baked && u.u_meta1.w > 1.5;
  let bakedUseLm = !sdTerrain && baked && ud.u_bakedParams.y > 0.5 && in.v_uv2.x >= 0.0;
  let probed = !baked && probe_covers(in.v_world);
  let useSkyIbl = !baked && u.u_skySh6.w > 0.5 && (!probed || u.u_skyIblParams.w > 0.5);
  let hasLiveRefl = !baked && u.u_reflProbeParams.x > 0.5;
  let ambVal = u_ambient();
  var irradiance: vec3<f32>;
  if (baked) {
    if (bakedUseLm) {
      irradiance = baked_lightmap_irradiance(in.v_uv2);
    } else if (u.u_bakedBoxMin.w > 0.5) {
      irradiance = baked_volume_irradiance(in.v_world, n);
    } else {
      irradiance = vec3<f32>(ambVal);
    }
  } else if (probed && u.u_skyIblParams.w < 0.5) {
    irradiance = probe_irradiance(in.v_world, n);
  } else if (useSkyIbl) {
    irradiance = sky_sh_irradiance(n);
  } else {
    irradiance = vec3<f32>(ambVal);
  }

  var spec: vec3<f32>;
  var coatFc = 0.0;
  var diffF = fv;
  if (baked || probed || useSkyIbl || hasLiveRefl || rtGi) {
    var baseSpec: vec3<f32>;
    if (u.u_film.x > 0.5) {
      baseSpec = select(
        clamp(fv * env_brdf(vec3<f32>(1.0), r, nv), vec3<f32>(0.0), vec3<f32>(1.0)),
        env_brdf_multiscatter(fv, r, nv),
        ud.u_uvScale.w > 0.5,
      );
    } else if (ud.u_uvScale.w > 0.5) {
      baseSpec = env_brdf_multiscatter(f0, r, nv);
    } else {
      baseSpec = env_brdf(f0, r, nv);
    }
    diffF = baseSpec;
    if (coatStr > 0.0) {
      let c = clamp(coatStr, 0.0, 1.0);
      let coatSpec = env_brdf(vec3<f32>(DIELECTRIC_F0), coatRough, nv).x * c;
      coatFc = schlick_f(vec3<f32>(DIELECTRIC_F0), nv).x * c;
      spec = clamp(baseSpec * (1.0 - coatFc) + vec3<f32>(coatSpec), vec3<f32>(0.0), vec3<f32>(1.0));
    } else {
      spec = baseSpec;
    }
  } else {
    spec = fv;
  }

  let tdInd = clamp(u_transmissionDiffuse(), 0.0, 1.0);
  var diffRefl = (1.0 - diffF) * color * (1.0 - metallic) * (1.0 - transmission) * (1.0 - tdInd) * ao;
  if (snowCov > 0.0) {
    diffRefl += vec3<f32>(0.07, 0.13, 0.22) * color * snowCov * ao;
  }
  var diffuseIndirect = diffRefl * irradiance / PI;
  if (tdInd > 0.0) {
    var backIrradiance: vec3<f32>;
    if (probed && u.u_skyIblParams.w < 0.5) {
      backIrradiance = probe_irradiance(in.v_world, -n);
    } else if (useSkyIbl) {
      backIrradiance = sky_sh_irradiance(-n);
    } else {
      backIrradiance = vec3<f32>(ambVal);
    }
    let transTintInd = select(vec3<f32>(1.0), vec3<f32>(1.10, 1.04, 0.78), u.u_foliage.y > 0.0);
    diffuseIndirect += clamp(color * transTintInd, vec3<f32>(0.0), vec3<f32>(1.0)) * (1.0 - metallic) * (1.0 - transmission) * tdInd * backIrradiance * ao / PI;
  }

  let sheenColor = clamp(ud.u_sheen.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
  let sheenMax = max(sheenColor.r, max(sheenColor.g, sheenColor.b));
  if (sheenMax > 0.0) {
    let sr = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
    let eS = select(sheen_albedo_approx(nv, sr), charlie_directional_albedo(nv, sr), baked || rtGi);
    let atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    diffRefl = diffRefl * atten + sheenColor * eS;
    diffuseIndirect = diffuseIndirect * atten + sheenColor * eS * irradiance / PI;
    spec *= atten;
  }
  if (!baked && !probed && !useSkyIbl && !hasLiveRefl && !rtGi && coatStr > 0.0) {
    coatFc = schlick_f(vec3<f32>(DIELECTRIC_F0), nv).x * clamp(coatStr, 0.0, 1.0);
    spec = spec * (1.0 - coatFc) + vec3<f32>(coatFc);
  }
  if (coatFc > 0.0) {
    diffRefl *= (1.0 - coatFc);
    diffuseIndirect *= (1.0 - coatFc);
  }

  let isSss = ud.u_subsurface.w != 0.0 && ud.u_color.a >= 1.0;
  let split = !isSss && u.u_gi.x > 0.5 && ud.u_color.a >= 1.0;
  let rtSplit = rtGi && !isSss && ud.u_color.a >= 1.0;
  var specEnv = irradiance / PI;
  if (!split) {
    let reflDir = reflect(-v, n);
    if (baked) {
      specEnv = mix(baked_reflection(in.v_world, reflDir, r), irradiance / PI, r * r * (1.0 - metallic));
    } else {
      let distantEnv = select(
        irradiance / PI,
        sample_sky_ibl(reflDir, r),
        useSkyIbl && u.u_skyIblParams.x > 0.5,
      );
      if (hasLiveRefl) {
        let rp = sample_live_refl_probes(in.v_world, reflDir, r);
        let rpWeight = rp.a * (1.0 - r * r * (1.0 - metallic));
        specEnv = mix(distantEnv, rp.rgb, rpWeight);
      } else {
        specEnv = distantEnv;
      }
    }
  }
  let specHoriz = select(horizon_occlusion(dot(reflect(-v, n), nGeom)), 1.0, split || rtSplit);
  let specOcc = specular_occlusion(nv, ao, r);
  let foliageSpec = select(spec, spec * (0.08 + 0.18 * nv), u.u_foliage.x > 0.0 || u.u_foliage.y > 0.0);
  let specIndirect = foliageSpec * specOcc * specHoriz * specEnv;
  var nits = select(select(diffuseIndirect + specIndirect, specIndirect, isSss), vec3<f32>(0.0), split || rtSplit);
  var sssDiffNits = select(vec3<f32>(0.0), diffuseIndirect, isSss);

  let frontDist = length(in.v_world - u.u_eye.xyz);
  var thinT = vec3<f32>(0.0);
  if (isSss) {
    let backDist = textureLoad(t_fresnelLut, vec2<i32>(in.pos.xy), 0).r;
    var thick = select(max(backDist - frontDist, 0.002), ud.u_subsurface.w, ud.u_subsurface.w > 0.0);
    if (ud.u_subsurface.w < 0.0 && backDist <= frontDist) {
      thick = 0.05;
    }
    let sssD = max(ud.u_subsurface.xyz, vec3<f32>(1e-5));
    thinT = 0.25 * exp(-thick / sssD) + 0.75 * exp(-thick / (3.0 * sssD));
  }

  let lcCount = u_lightCount();
  let transDiffVal = u_transmissionDiffuse();
  let isSpectralSurface = (u.u_spectralLo.x + u.u_spectralLo.y + u.u_spectralLo.z + u.u_spectralLo.w
                         + u.u_spectralHi.x + u.u_spectralHi.y + u.u_spectralHi.z + u.u_spectralHi.w) > 0.0;
  var bandDiffLo = vec4<f32>(0.0);
  var bandDiffHi = vec4<f32>(0.0);
  var bandSpecLo = vec4<f32>(0.0);
  var bandSpecHi = vec4<f32>(0.0);

  for (var i: i32 = 0; i < MAX_LIGHTS; i++) {
    if (i >= lcCount) { break; }
    let p = u.u_lights[i * 4];
    let c = u.u_lights[i * 4 + 1];
    let s = u.u_lights[i * 4 + 2];
    let k = u.u_lights[i * 4 + 3];
    let lightKind = i32(p.w + 0.5);
    let slot = i32(k.z + 0.5) - 1;
    var tint = c.rgb;
    let lBandLo = select(vec4<f32>(0.0), u.u_lightBands[i * 2], isSpectralSurface);
    let lBandHi = select(vec4<f32>(0.0), u.u_lightBands[i * 2 + 1], isSpectralSurface);
    let useSpectralLight = isSpectralSurface
      && ((lBandLo.x + lBandLo.y + lBandLo.z + lBandLo.w + lBandHi.x + lBandHi.y + lBandHi.z + lBandHi.w) > 0.0);
    var specScale: f32 = 1.0;

    let toLight = p.xyz - in.v_world;
    let d2 = max(dot(toLight, toLight), 1e-8);
    let d = sqrt(d2);
    let lCenter = select(toLight / d, normalize(p.xyz), lightKind == 0);

    let hasBackTrans = !isSss && transDiffVal > 0.0;
    let wantShadow = slot >= 0 && (lightKind >= 4 || dot(n, lCenter) > 0.0 || hasBackTrans);
    let shadowN = select(-n, n, dot(n, lCenter) >= 0.0);
    let shadowVis = select(1.0, shadow_factor(slot, in.v_world, shadowN, lCenter, p.xyz, in.pos), wantShadow);

    if (lightKind == 5 || lightKind == 6) {
      var atten = range_window(d, s.w) * shadowVis;
      if (atten <= 0.0) { continue; }
      var halfR: vec3<f32>;
      var halfU: vec3<f32>;
      let twoSided = (lightKind == 5);
      if (lightKind == 5) {
        let dir = normalize(s.xyz);
        let sideRaw = cross(dir, in.v_world - p.xyz);
        let side = select(
          normalize(cross(dir, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.x) < 0.9))),
          normalize(sideRaw),
          dot(sideRaw, sideRaw) > 1e-10,
        );
        halfR = dir * max(k.x, 1e-4);
        halfU = side * max(k.y, 1e-4);
      } else {
        let halfW = max(length(s.xyz), 1e-4);
        let rDir = s.xyz / halfW;
        let b1 = normalize(cross(rDir, select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(rDir.y) < 0.99)));
        let b2 = cross(rDir, b1);
        let uDir = b1 * cos(k.x) + b2 * sin(k.x);
        halfR = rDir * halfW;
        halfU = uDir * max(k.y, 1e-4);
      }
      if (k.w > 0.5) {
        let iesAxis = select(normalize(s.xyz), normalize(cross(halfR, halfU)), lightKind == 6);
        atten *= sample_ies_profile(k.w, -lCenter, iesAxis);
      }
      if (useSpectralLight) {
        let ltcB = eval_ltc_quad(in.v_world, n, v, p.xyz, halfR, halfU, c.w * atten, vec3<f32>(1.0), vec3<f32>(0.0, 1.0, 0.0), r, metallic, transmission, twoSided);
        let sLo = clamp(u.u_spectralLo, vec4<f32>(0.0), vec4<f32>(1.0));
        let sHi = clamp(u.u_spectralHi, vec4<f32>(0.0), vec4<f32>(1.0));
        let f0Lo = vec4<f32>(df0 * (1.0 - metallic)) + sLo * metallic;
        let f0Hi = vec4<f32>(df0 * (1.0 - metallic)) + sHi * metallic;
        bandDiffLo += (ltcB.diff.x * sLo) * lBandLo;
        bandDiffHi += (ltcB.diff.x * sHi) * lBandHi;
        bandSpecLo += (f0Lo * ltcB.spec.y + (vec4<f32>(1.0) - f0Lo) * ltcB.spec.x) * lBandLo;
        bandSpecHi += (f0Hi * ltcB.spec.y + (vec4<f32>(1.0) - f0Hi) * ltcB.spec.x) * lBandHi;
      } else {
        let ltc = eval_ltc_quad(in.v_world, n, v, p.xyz, halfR, halfU, c.w * atten, color, f0, r, metallic, transmission, twoSided);
        if (isSss) {
          sssDiffNits += ltc.diff * tint;
          nits += ltc.spec * tint;
        } else {
          nits += (ltc.diff + ltc.spec) * tint;
        }
      }
      continue;
    }

    var l = lCenter;
    var aEff = a;
    var eDiff: f32;
    var eSpec: f32;
    var eBack: f32;
    if (lightKind == 4) {
      let radius = max(k.x, 1e-4);
      let iesMul = select(1.0, sample_ies_profile(k.w, -lCenter, s.xyz), k.w > 0.5);
      let rw = range_window(d, s.w) * iesMul;
      let ff = sphere_light_form_factor(dot(n, lCenter), d, radius);
      eBack = (c.w / d2) * rw;
      eDiff = (c.w / (radius * radius)) * ff * rw * shadowVis;
      let refl = reflect(-v, n);
      let centerToRay = dot(toLight, refl) * refl - toLight;
      let ctrLen = length(centerToRay);
      let closest = toLight + select(vec3<f32>(0.0), centerToRay * clamp(radius / ctrLen, 0.0, 1.0), ctrLen > 1e-6);
      l = normalize(closest);
      aEff = clamp(a + radius / (2.0 * d), a, 1.0);
      let normRatio = a / aEff;
      eSpec = eBack * shadowVis * max(dot(n, l), 0.0) * (normRatio * normRatio);
    } else {
      if (lightKind == 0) {
        eBack = c.w;
        if (u.u_cloudShadow.w > 0.5) {
          let cuv = (in.v_world.xz - u.u_cloudShadow.xy) * u.u_cloudShadow.z + 0.5;
          if (cuv.x >= 0.0 && cuv.y >= 0.0 && cuv.x <= 1.0 && cuv.y <= 1.0) {
            eBack *= textureSampleLevel(t_projMap, s_linear_clamp, cuv, 0.0).r;
          }
        }
        if (u.u_causticMap[3].x > 0.5) {
          let cu = dot(in.v_world, u.u_causticMap[0].xyz) + u.u_causticMap[0].w;
          let cv = dot(in.v_world, u.u_causticMap[1].xyz) + u.u_causticMap[1].w;
          if (cu >= 0.0 && cu <= 1.0 && cv >= 0.0 && cv <= 1.0) {
            let cRatio = select(
              textureSampleLevel(t_projMap, s_linear_clamp, vec2<f32>(cu, cv), 0.0).rgb,
              textureSampleLevel(t_reflProbes, s_linear_clamp, vec2<f32>(cu, cv), 0.0).rgb,
              u.u_causticMap[3].x > 1.5,
            );
            tint *= cRatio;
            specScale *= max(dot(cRatio, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
          }
        }
      } else {
        eBack = c.w / d2 * range_window(d, s.w);
        if (lightKind == 3) {
          let projCol = projected(p.xyz, s.xyz, k.x, k.y, k.w, in.v_world);
          tint *= projCol;
          specScale *= max(dot(projCol, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
        } else if (lightKind == 2) {
          eBack *= spot_cone(dot(-l, s.xyz), k.x, k.y);
        }
        if (lightKind <= 2 && k.w > 0.5) {
          let iesAxis = select(vec3<f32>(0.0, -1.0, 0.0), s.xyz, length(s.xyz) > 0.5);
          eBack *= sample_ies_profile(k.w, -l, iesAxis);
        }
      }
      eDiff = eBack * max(dot(n, l), 0.0) * shadowVis;
      eSpec = eDiff;
    }

    if (useSpectralLight) {
      let bLobes = brdf_bands_split(n, t, b, v, l, u.u_spectralLo, u.u_spectralHi, r, aEff, coatStr, coatRough, sheenRough, metallic, ior, transmission);
      var bdLo = bLobes.diffLo;
      var bdHi = bLobes.diffHi;
      if (lightKind == 4) {
        let sLo = clamp(u.u_spectralLo, vec4<f32>(0.0), vec4<f32>(1.0));
        let sHi = clamp(u.u_spectralHi, vec4<f32>(0.0), vec4<f32>(1.0));
        let f0Lo = vec4<f32>(df0 * (1.0 - metallic)) + sLo * metallic;
        let f0Hi = vec4<f32>(df0 * (1.0 - metallic)) + sHi * metallic;
        let x = clamp(1.0 - nv, 0.0, 1.0);
        let x5 = x * x * x * x * x;
        let dScale = (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(transDiffVal, 0.0, 1.0)) / PI;
        bdLo = (vec4<f32>(1.0) - (f0Lo + (vec4<f32>(1.0) - f0Lo) * x5)) * sLo * dScale;
        bdHi = (vec4<f32>(1.0) - (f0Hi + (vec4<f32>(1.0) - f0Hi) * x5)) * sHi * dScale;
      }
      bandDiffLo += bdLo * (eDiff * specScale) * lBandLo;
      bandDiffHi += bdHi * (eDiff * specScale) * lBandHi;
      bandSpecLo += bLobes.specLo * (eSpec * specScale) * lBandLo;
      bandSpecHi += bLobes.specHi * (eSpec * specScale) * lBandHi;
    } else {
      let lobes = brdf_split(n, t, b, v, l, color, r, aEff, coatStr, coatRough, sheenRough, metallic, ior, transmission, ms, filmV);
      var dLobe = lobes.diff;
      let sLobe = lobes.spec;
      if (lightKind == 4) {
        dLobe = (1.0 - fv) * color * (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(transDiffVal, 0.0, 1.0)) / PI;
      }
      if (isSss) {
        sssDiffNits += dLobe * eDiff * tint;
        nits += sLobe * eSpec * tint;
        let backH = normalize(l + n * 0.35);
        let viewBack = pow(clamp(dot(v, -backH), 0.0, 1.0), 3.0);
        let wrapBack = clamp(dot(-n, l) * 0.5 + 0.5, 0.0, 1.0);
        let transTerm = 0.55 * viewBack + 0.35 * wrapBack;
        sssDiffNits += color * (1.0 - metallic) * thinT * transTerm * eBack * tint / PI;
      } else {
        nits += (dLobe * eDiff + sLobe * eSpec) * tint;
        if (transDiffVal > 0.0) {
          let td = clamp(transDiffVal, 0.0, 1.0);
          let transTint = select(vec3<f32>(1.0), vec3<f32>(1.22, 1.08, 0.42), u.u_foliage.y > 0.0);
          let albedoT = clamp(color * transTint, vec3<f32>(0.0), vec3<f32>(1.0)) * (1.0 - metallic) * td;
          var backDiff = diffuse_transmission(albedoT, dot(n, l));
          if (u.u_foliage.y > 0.0) {
            let backH = normalize(l + n * 0.28);
            let fwd = pow(clamp(dot(v, -backH), 0.0, 1.0), 3.0);
            let backWrap = clamp((dot(-n, l) + 0.40) / 1.40, 0.0, 1.0);
            backDiff += albedoT * (u.u_foliage.y * (1.35 * fwd + 0.30 * backWrap) / PI);
          }
          nits += backDiff * eBack * shadowVis * tint;
        }
      }
    }
    if (snowCov > 0.0) {
      let nlRaw = dot(n, l);
      let wrap = max(clamp((nlRaw + 0.35) / 1.35, 0.0, 1.0) - max(nlRaw, 0.0), 0.0);
      nits += vec3<f32>(0.14, 0.22, 0.32) * color * snowCov * wrap * eBack * shadowVis * tint / PI;
      let glint = snow_glint(in.v_world, n, v, l, snowCov * snowGlintStr);
      if (glint > 0.0) {
        nits += vec3<f32>(1.0, 1.02, 1.08) * glint * 18.0 * eSpec * tint;
      }
    }
  }

  if (isSpectralSurface) {
    if (isSss) {
      sssDiffNits += bands_to_linear_srgb(bandDiffLo, bandDiffHi);
      nits += bands_to_linear_srgb(bandSpecLo, bandSpecHi);
    } else {
      nits += bands_to_linear_srgb(bandDiffLo + bandSpecLo, bandDiffHi + bandSpecHi);
    }
  }

  let expVal = u_exposure();
  let emRaw = u_emissive();
  // Negative u_emissive encodes unexposed luminance (cd/m²) from GPU-driven static segments
  // so auto-exposure updates via pass-level u_exposure never invalidate recorded bundles.
  let glow = color * select(emRaw, -emRaw * expVal, emRaw < 0.0);
  let light = nits * expVal + glow;
  var out: FragOut;
  if (isSss) {
    out.o_color = vec4<f32>(light, ud.u_color.a);
    out.o_emissive = vec4<f32>(glow, 1.0);
    out.o_surface = vec4<f32>(sssDiffNits * expVal, 1.0);
    out.o_indirect = vec4<f32>(ud.u_subsurface.xyz, frontDist);
  } else {
    let hdrOut = min(light, vec3<f32>(60000.0));
    out.o_color = vec4<f32>(select(srgb(light), hdrOut, u_linearOut() > 0.5), ud.u_color.a);
    out.o_emissive = vec4<f32>(min(glow, vec3<f32>(60000.0)), 1.0);
    if (split) {
      out.o_surface = vec4<f32>(foliageSpec, r);
      out.o_indirect = vec4<f32>(select(diffuseIndirect * expVal, diffRefl, rtGi), 1.0);
    } else if (rtSplit) {
      // SSS-enabled scene with WebGPU RT GI: encode roughness < 0.5 in alpha so sss.wgsl keeps non-SSS pixels unblurred.
      out.o_surface = vec4<f32>(spec, clamp(r, MIN_ROUGHNESS, 1.0) * 0.45);
      out.o_indirect = vec4<f32>(diffRefl, 0.0);
    } else {
      out.o_surface = vec4<f32>(0.0);
      out.o_indirect = vec4<f32>(0.0);
    }
  }
  return out;
}
