// Dedicated flight-simulator ocean water fragment shader (WGSL port of water.frag).

@group(1) @binding(0) var t_albedo: texture_2d<f32>;
@group(1) @binding(1) var t_metalRough: texture_2d<f32>;
@group(1) @binding(2) var t_normal: texture_2d<f32>;
@group(1) @binding(3) var t_shadowMaps: texture_2d_array<f32>;
@group(1) @binding(9) var t_heightMap: texture_2d<f32>;
@group(1) @binding(10) var t_projMap: texture_2d<f32>;
@group(1) @binding(14) var t_skyIbl: texture_2d<f32>;
@group(1) @binding(15) var t_reflProbes: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const WATER_F0: f32 = 0.02037;
const SIGMA_A: vec3<f32> = vec3<f32>(0.430783, 0.072571, 0.040822);
const MAX_LIGHTS: i32 = 8;

struct FsIn {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(3) v_tangent: vec4<f32>,
  @location(4) v_tint: vec4<f32>,
  @location(5) v_uv2: vec2<f32>,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

struct PxCascadeSample {
  slope: vec2<f32>,
  lean_var: f32,
  pers_foam: f32,
  inst_foam: f32,
};

fn mod_pos(a: i32, m: i32) -> i32 {
  let r = a % m;
  return select(r, r + m, r < 0);
}

fn shore_curve(x: f32) -> f32 {
  return 3.2 * sin(x * 0.042) + 1.4 * cos(x * 0.095);
}

fn oct_encode(d_in: vec3<f32>) -> vec2<f32> {
  let d = d_in / (abs(d_in.x) + abs(d_in.y) + abs(d_in.z));
  var p = d.xy;
  if (d.z < 0.0) {
    p = (1.0 - abs(p.yx)) * vec2<f32>(select(-1.0, 1.0, p.x >= 0.0), select(-1.0, 1.0, p.y >= 0.0));
  }
  return p;
}

fn oct_pyramid_mip_rect(topInner: f32, mip: f32) -> vec3<f32> {
  if (mip < 0.5) {
    return vec3<f32>(0.0, 0.0, topInner);
  }
  let x0 = topInner + 2.0;
  var y0 = 0.0;
  for (var k = 1; k < 8; k = k + 1) {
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

fn sky_sh_irradiance(n: vec3<f32>) -> vec3<f32> {
  let v = vec4<f32>(n, 1.0);
  let l01 = vec3<f32>(dot(u.u_skySh0, v), dot(u.u_skySh1, v), dot(u.u_skySh2, v));
  let vb = n.xyzz * n.yzzx;
  let l2 = vec3<f32>(dot(u.u_skySh3, vb), dot(u.u_skySh4, vb), dot(u.u_skySh5, vb));
  let vc = n.x * n.x - n.y * n.y;
  return max(l01 + l2 + u.u_skySh6.rgb * vc, vec3<f32>(0.0));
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
  let toHit = p + r * tHit - c;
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
  for (var i = 0; i < 4; i = i + 1) {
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
  if (wSum > 1e-6) {
    return vec4<f32>(sum / wSum, clamp(maxCov, 0.0, 1.0));
  }
  return vec4<f32>(0.0);
}

fn fetch_water_shadow(s: i32, tc: vec2<i32>) -> f32 {
  let dims = vec2<i32>(textureDimensions(t_shadowMaps));
  let wy = clamp(dims.y - 1 - tc.y, 0, dims.y - 1);
  let wx = clamp(tc.x, 0, dims.x - 1);
  return textureLoad(t_shadowMaps, vec2<i32>(wx, wy), s, 0).r;
}

fn compare_water_shadow_2d(s: i32, uv: vec2<f32>, origin: vec2<i32>, dim: i32, refDist: f32) -> f32 {
  if (any(uv < vec2<f32>(0.002)) || any(uv > vec2<f32>(0.998))) { return 1.0; }
  let p = uv * f32(dim) - 0.5;
  let i0 = vec2<i32>(floor(p));
  let f = p - vec2<f32>(i0);
  let hi = vec2<i32>(dim - 1);
  let c0 = clamp(i0, vec2<i32>(0), hi) + origin;
  let c1 = clamp(i0 + vec2<i32>(1), vec2<i32>(0), hi) + origin;
  let b00 = select(1.0, 0.0, fetch_water_shadow(s, vec2<i32>(c0.x, c0.y)) < refDist);
  let b10 = select(1.0, 0.0, fetch_water_shadow(s, vec2<i32>(c1.x, c0.y)) < refDist);
  let b01 = select(1.0, 0.0, fetch_water_shadow(s, vec2<i32>(c0.x, c1.y)) < refDist);
  let b11 = select(1.0, 0.0, fetch_water_shadow(s, vec2<i32>(c1.x, c1.y)) < refDist);
  return mix(mix(b00, b10, f.x), mix(b01, b11, f.x), f.y);
}

fn water_shadow_sun(slot: i32, worldP: vec3<f32>, n: vec3<f32>, l: vec3<f32>) -> f32 {
  if (slot < 0 || slot >= 4) { return 1.0; }
  let prm = u.u_shadowParams[slot];
  if (prm.w < 1.0) { return 1.0; }
  let cascaded = u.u_shadowCascadeSplits.w > 0.5 && i32(u.u_shadowCascadeSplits.w - 0.5) == slot;
  let dim = select(i32(prm.w + 0.5), i32(u.u_shadowCascadeTexels.w + 0.5), cascaded);
  var ci = 0;
  if (cascaded) {
    let viewDepth = dot(worldP - u.u_eye.xyz, u.u_shadowCascadeDir.xyz);
    ci = select(select(2, 1, viewDepth <= u.u_shadowCascadeSplits.y), 0, viewDepth <= u.u_shadowCascadeSplits.x);
  }
  var cm = u.u_shadowMat[slot];
  var origin = vec2<i32>(0, 0);
  var texel = prm.x;
  if (cascaded) {
    if (ci == 1) {
      cm = u.u_shadowCascadeMat1;
      origin = vec2<i32>(dim, 0);
      texel = u.u_shadowCascadeTexels.y;
    } else if (ci == 2) {
      cm = u.u_shadowCascadeMat2;
      origin = vec2<i32>(0, dim);
      texel = u.u_shadowCascadeTexels.z;
    } else {
      texel = u.u_shadowCascadeTexels.x;
    }
  }
  let nl = clamp(dot(n, l), 0.0, 1.0);
  let sinTheta = sqrt(max(1.0 - nl * nl, 0.0));
  let p = worldP + n * (texel * (1.8 + 2.2 * sinTheta));
  let dr = -dot(p, l);
  let slope = min(sinTheta / max(nl, 0.08), 4.0);
  let bias = texel * (1.0 + 1.4 * slope);
  let clip = cm * vec4<f32>(p, 1.0);
  if (clip.w <= 0.0) { return 1.0; }
  let uv = clip.xy / clip.w * 0.5 + 0.5;
  return compare_water_shadow_2d(slot, uv, origin, dim, dr - bias);
}

fn ggx_d(nh: f32, a: f32) -> f32 {
  let a2 = a * a;
  let d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / (PI * max(d * d, 1e-7));
}

fn smith_v(nv: f32, nl: f32, a: f32) -> f32 {
  let a2 = a * a;
  let gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  let gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / max(gv + gl, 1e-6);
}

fn schlick_fresnel(f0: f32, cosTheta: f32) -> f32 {
  let m = clamp(1.0 - cosTheta, 0.0, 1.0);
  let m2 = m * m;
  return f0 + (1.0 - f0) * m2 * m2 * m;
}

fn sample_cascade_px_f16(world_xz: vec2<f32>, cascade: i32, inv_size: f32, n_f: f32, n_i: i32) -> PxCascadeSample {
  let uv = fract(world_xz * inv_size);
  let f = uv * n_f;
  let x0 = mod_pos(i32(floor(f.x)), n_i);
  let z0 = mod_pos(i32(floor(f.y)), n_i);
  let x1 = (x0 + 1) % n_i;
  let z1 = (z0 + 1) % n_i;
  let tx = fract(f.x);
  let tz = fract(f.y);
  let x_off = cascade * n_i;

  let s00 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, n_i + z0), 0);
  let s10 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, n_i + z0), 0);
  let s01 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, n_i + z1), 0);
  let s11 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, n_i + z1), 0);
  let sf = mix(mix(s00, s10, tx), mix(s01, s11, tx), tz);

  let p00 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, z0), 0).a;
  let p10 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, z0), 0).a;
  let p01 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, z1), 0).a;
  let p11 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, z1), 0).a;

  var out: PxCascadeSample;
  out.slope = sf.xy;
  out.lean_var = max(sf.z - dot(sf.xy, sf.xy), 0.0);
  out.pers_foam = mix(mix(p00, p10, tx), mix(p01, p11, tx), tz);
  out.inst_foam = sf.a;
  return out;
}

fn srgb_ch(c_in: f32) -> f32 {
  let c = max(c_in, 0.0);
  return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, c * 12.92, c <= 0.0031308);
}

fn srgb(c: vec3<f32>) -> vec3<f32> {
  return vec3<f32>(srgb_ch(c.r), srgb_ch(c.g), srgb_ch(c.b));
}

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let toEye = u.u_eye.xyz - in.v_world;
  let dist = length(toEye);
  let v = toEye / max(dist, 1e-4);

  let flags = i32(u.u_weatherAnim.w + 0.5);
  let is_float = (flags & 1) != 0;
  let has_foam_tex = (flags & 2) != 0;
  let wind_speed = u.u_weatherAnim.x;
  let sim_time = u.u_weatherAnim.y;
  let wind_dir = u.u_weatherAnim.z;
  let shore_slope = u.u_weatherSnow.x;
  let shore_z = u.u_weatherSnow.y;
  let crest_sss_str = select(0.85, u.u_weatherSnow.w, u.u_weatherSnow.w > 0.0);

  let world_xz = in.v_uv2;
  let dwdx = dpdx(world_xz);
  let dwdy = dpdy(world_xz);
  let fp = clamp(max(length(dwdx), length(dwdy)), 0.001, 400.0);

  // Sample fallback normal & foam textures in uniform control flow for WGSL derivatives.
  let legacy_dn = textureSample(t_normal, s_linear_repeat, in.v_uv).xyz * 2.0 - 1.0;
  let cw = cos(wind_dir);
  let sw = sin(wind_dir);
  let wind_xz = vec2<f32>(world_xz.x * cw + world_xz.y * sw, -world_xz.x * sw + world_xz.y * cw);
  let macro_uv = vec2<f32>(wind_xz.x * 0.045 - sim_time * 0.008, wind_xz.y * 0.085);
  let f_macro = textureSample(t_albedo, s_linear_repeat, macro_uv);

  var total_slope = vec2<f32>(0.0);
  var lean_var = 0.0;
  var distant_var = 0.0;
  var foam_pers = 0.0;
  var foam_inst = 0.0;

  if (is_float) {
    let dims = textureDimensions(t_heightMap);
    let n_i = max(i32(dims.y / 2u), 4);
    let num_c = clamp(i32(dims.x) / n_i, 1, 4);
    let n_f = f32(n_i);
    let has_c4 = num_c >= 4 && u.u_oceanCascade.w > 0.0 && u.u_oceanCascade.w < 1.0;

    var inv_s = array<f32, 4>(
      u.u_oceanCascade.x,
      u.u_oceanCascade.y,
      u.u_oceanCascade.z,
      select(0.0, u.u_oceanCascade.w, has_c4),
    );
    let cell0 = 1.0 / max(inv_s[0] * n_f, 1e-5);
    let cell1 = 1.0 / max(inv_s[1] * n_f, 1e-5);
    let cell2 = 1.0 / max(inv_s[2] * n_f, 1e-5);
    let cell3 = select(1.0, 1.0 / max(inv_s[3] * n_f, 1e-5), has_c4);

    var w = array<f32, 4>(
      smoothstep(3800.0, 750.0, dist) * smoothstep(cell0 * 3.8, cell0 * 0.9, fp),
      select(0.0, smoothstep(1050.0, 200.0, dist) * smoothstep(cell1 * 3.4, cell1 * 0.85, fp), num_c >= 2),
      select(0.0, smoothstep(320.0, 60.0, dist) * smoothstep(cell2 * 3.0, cell2 * 0.8, fp), num_c >= 3),
      select(0.0, smoothstep(105.0, 18.0, dist) * smoothstep(cell3 * 2.8, cell3 * 0.75, fp), has_c4),
    );
    var c_var = array<f32, 4>(
      u.u_weatherSurface.x,
      u.u_weatherSurface.y,
      u.u_weatherSurface.z,
      u.u_weatherSurface.w,
    );

    for (var ci = 0; ci < 4; ci = ci + 1) {
      if (ci >= num_c) { break; }
      let wc = w[ci];
      if (wc > 0.002 && inv_s[ci] > 0.0) {
        let sc = sample_cascade_px_f16(world_xz, ci, inv_s[ci], n_f, n_i);
        total_slope += sc.slope * wc;
        lean_var += sc.lean_var * wc;
        foam_pers += sc.pers_foam * wc;
        foam_inst += sc.inst_foam * wc;
      }
      distant_var += (1.0 - wc) * c_var[ci];
    }

    let cap_fade = smoothstep(38.0, 6.0, dist) * smoothstep(0.18, 0.03, fp) * clamp(wind_speed / 12.0, 0.15, 1.0);
    if (cap_fade > 0.002) {
      let ph1 = wind_xz.x * 7.2 + wind_xz.y * 2.3 - sim_time * 3.1;
      let ph2 = wind_xz.x * 11.4 - wind_xz.y * 5.8 - sim_time * 4.2;
      let cap_s = vec2<f32>(cos(ph1) * 0.022 + cos(ph2) * 0.015, sin(ph1) * 0.016 - sin(ph2) * 0.014);
      total_slope += cap_s * cap_fade;
    }
  } else {
    let vn = normalize(in.v_normal);
    total_slope = vn.xz / max(vn.y, 0.14);
    let det_fade = smoothstep(220.0, 25.0, dist);
    total_slope += legacy_dn.xy * (0.45 * det_fade);
    distant_var = (1.0 - det_fade) * 0.06;
    foam_pers = in.v_tangent.y;
    foam_inst = in.v_tangent.y;
  }

  let micro_uv = world_xz * 0.34 + total_slope * 0.10;
  let f_micro = textureSample(t_albedo, s_linear_repeat, micro_uv);

  var local_depth = u.u_oceanWater.a;
  var shore_foam = 0.0;
  if (shore_slope > 0.0) {
    let c_off = shore_curve(world_xz.x);
    let raw_d = (world_xz.y - shore_z + c_off) * shore_slope;
    let spit_end = smoothstep(-32.0, -82.0, world_xz.x);
    let back_open = smoothstep(-1.4, -3.4, raw_d);
    let open_sea = clamp(max(spit_end, back_open), 0.0, 1.0);
    local_depth = mix(max(0.02, raw_d), max(u.u_oceanWater.a, 18.0), open_sea);
    let shore_damp = smoothstep(0.0, 1.6, local_depth);
    total_slope *= mix(0.22, 1.0, shore_damp);
    let swash_band = smoothstep(-0.08, 0.05, raw_d) * (1.0 - smoothstep(0.05, 0.68, raw_d)) * (1.0 - spit_end);
    let swash_wave = 0.68 + 0.32 * sin(world_xz.x * 0.42 + sim_time * 1.4)
                   + 0.14 * cos(world_xz.x * 0.95 - sim_time * 0.9);
    shore_foam = clamp(swash_band * swash_wave * 1.05, 0.0, 1.0);
  }

  var n = normalize(vec3<f32>(total_slope.x, 1.0, total_slope.y));
  if (dot(n, v) < 0.02) {
    n = normalize(mix(n, vec3<f32>(0.0, 1.0, 0.0), clamp(0.06 - dot(n, v), 0.0, 0.5)));
  }
  let nv = clamp(dot(n, v), 0.005, 1.0);

  let dndx = dpdx(n);
  let dndy = dpdy(n);
  let deriv_var = clamp(0.32 * (dot(dndx, dndx) + dot(dndy, dndy)), 0.0, 0.35);
  let cox_munk = 0.003 + 0.00512 * max(wind_speed, 2.0);
  let horiz_blend = clamp(smoothstep(90.0, 1350.0, dist) + (1.0 - smoothstep(0.02, 0.22, nv)) * 0.55, 0.0, 1.0);
  let total_var = clamp(
    lean_var * 0.65 + distant_var * 0.62 + deriv_var + cox_munk * horiz_blend,
    0.0,
    0.68,
  );
  let base_r = clamp(ud.u_surface.x, 0.032, 0.35);
  let a_base = base_r * base_r;
  let alpha_water = clamp(sqrt(a_base * a_base + 1.85 * total_var), 0.0018, 0.82);
  let r_water = sqrt(alpha_water);

  let foam_raw = clamp(foam_pers * u.u_oceanScale.w, 0.0, 1.4);
  let foam_core_raw = clamp(foam_inst * u.u_oceanScale.w, 0.0, 1.4);
  var foam_mask = 0.0;
  var foam_relief = 0.5;

  if (has_foam_tex) {
    let web = f_macro.r * 0.52 + f_micro.r * 0.48;
    let streak_w = smoothstep(9.0, 16.0, wind_speed);
    let pattern = mix(web, max(web, f_macro.b * 0.72 + f_micro.r * 0.28), streak_w * 0.55);
    let foam_aa = smoothstep(35.0, 420.0, dist);
    let lacy = smoothstep(
      clamp(0.76 - foam_raw * 0.88, 0.04, 0.78),
      clamp(0.94 - foam_raw * 0.65, 0.24, 0.96),
      pattern,
    ) * smoothstep(0.03, 0.20, foam_raw);
    let core = smoothstep(0.10, 0.55, foam_core_raw * (0.62 + 0.72 * f_micro.g));
    let near_foam = max(lacy, core);
    let far_foam = smoothstep(0.10, 0.68, foam_raw) * 0.78;
    foam_mask = clamp(mix(near_foam, far_foam, foam_aa), 0.0, 1.0);
    if (shore_foam > 0.01) {
      let swash_tex = smoothstep(0.20, 0.68, f_micro.r * 0.58 + f_macro.g * 0.42 + shore_foam * 0.62);
      foam_mask = clamp(max(foam_mask, shore_foam * swash_tex), 0.0, 1.0);
    }
    foam_relief = f_micro.a;
  } else {
    foam_mask = clamp(smoothstep(0.08, 0.58, foam_raw) + shore_foam, 0.0, 1.0);
  }

  let lightCount = u_lightCount();
  var sun_dir = vec3<f32>(0.0, 0.35, -0.93);
  var sun_lux = 0.0;
  for (var i = 0; i < MAX_LIGHTS; i = i + 1) {
    if (i >= lightCount) { break; }
    let lp = u.u_lights[i * 4];
    let lc = u.u_lights[i * 4 + 1];
    if (i32(lp.w + 0.5) == 0 && lc.w > sun_lux) {
      sun_dir = normalize(lp.xyz);
      sun_lux = lc.w;
    }
  }

  var water_body = u.u_oceanWater.rgb;
  if (shore_slope > 0.0) {
    let sun_y = max(sun_dir.y, 0.22);
    let path_m = local_depth * (1.0 / max(nv, 0.32) + 1.0 / sun_y);
    let trans = exp(-SIGMA_A * path_m);
    let caust_fade = (1.0 - smoothstep(0.3, 4.5, local_depth)) * smoothstep(220.0, 12.0, dist);
    let caust = 0.5 + 0.5 * sin(world_xz.x * 2.1 + world_xz.y * 1.7 + sim_time * 1.8)
                          * cos(world_xz.x * 1.5 - world_xz.y * 2.4 - sim_time * 1.4);
    let sand_bed = vec3<f32>(0.68, 0.59, 0.43) * (1.0 + 0.26 * caust * caust_fade);
    let shallow_scatter = vec3<f32>(0.015, 0.19, 0.23);
    let deep_body = vec3<f32>(0.008, 0.052, 0.115);
    let bed_vis = exp(-local_depth * 0.10);
    let refracted = sand_bed * trans + shallow_scatter * (1.0 - trans) * 0.55;
    water_body = mix(deep_body, refracted, bed_vis);
  }

  let use_sky_ibl = u.u_skySh6.w > 0.5;
  let irradiance = select(vec3<f32>(u_ambient()), sky_sh_irradiance(n), use_sky_ibl);
  let refl_dir = reflect(-v, n);
  let sky_refl_dir = normalize(vec3<f32>(refl_dir.x, max(refl_dir.y, 0.003), refl_dir.z));
  var env_refl = select(
    irradiance / PI,
    sample_sky_ibl(sky_refl_dir, r_water),
    use_sky_ibl && u.u_skyIblParams.x > 0.5,
  );
  if (u.u_reflProbeParams.x > 0.5) {
    let rp = sample_live_refl_probes(in.v_world, refl_dir, r_water);
    env_refl = mix(env_refl, rp.rgb, rp.a * (1.0 - r_water * r_water));
  }

  let fresnel = schlick_fresnel(WATER_F0, nv) * (1.0 - foam_mask * 0.88);
  let spec_indirect = env_refl * fresnel;
  let diff_indirect = (1.0 - fresnel) * water_body * irradiance / PI;

  var nits = diff_indirect + spec_indirect;
  let foam_col = vec3<f32>(0.91, 0.94, 0.98) * (0.86 + 0.18 * foam_relief);
  var foam_nits = foam_col * irradiance / PI;

  var cloud_vis = 1.0;
  if (u.u_cloudShadow.w > 0.5) {
    let cuv = (in.v_world.xz - u.u_cloudShadow.xy) * u.u_cloudShadow.z + 0.5;
    if (all(cuv >= vec2<f32>(0.0)) && all(cuv <= vec2<f32>(1.0))) {
      cloud_vis = textureSampleLevel(t_projMap, s_linear_clamp, cuv, 0.0).r;
    }
  }

  for (var i = 0; i < MAX_LIGHTS; i = i + 1) {
    if (i >= lightCount) { break; }
    let lp = u.u_lights[i * 4];
    let lc = u.u_lights[i * 4 + 1];
    let lk = u.u_lights[i * 4 + 3];
    let kind = i32(lp.w + 0.5);
    let slot = i32(lk.z + 0.5) - 1;
    var l: vec3<f32>;
    var e_in: f32;
    if (kind == 0) {
      l = normalize(lp.xyz);
      e_in = lc.w * cloud_vis;
    } else {
      let toL = lp.xyz - in.v_world;
      let d2 = max(dot(toL, toL), 1e-4);
      l = toL * inverseSqrt(d2);
      e_in = lc.w / d2;
    }
    let vis = select(1.0, water_shadow_sun(slot, in.v_world, n, l), kind == 0 && slot >= 0);
    let nl = max(dot(n, l), 0.0);
    let e_l = lc.rgb * (e_in * vis);

    if (nl > 0.0) {
      let h = normalize(v + l);
      let nh = clamp(dot(n, h), 0.0, 1.0);
      let vh = clamp(dot(v, h), 0.0, 1.0);
      let f_vh = schlick_fresnel(WATER_F0, vh);
      var spec_lobe = ggx_d(nh, alpha_water) * smith_v(nv, nl, alpha_water) * f_vh;
      let spec_cap = mix(120.0, 14.0, horiz_blend);
      spec_lobe = min(spec_lobe, spec_cap);
      nits += ((1.0 - f_vh) * water_body / PI + vec3<f32>(spec_lobe)) * (nl * e_l);

      let f_spec = ggx_d(nh, 0.62) * smith_v(nv, nl, 0.62) * 0.04;
      foam_nits += (foam_col / PI + vec3<f32>(f_spec)) * (nl * e_l);
    }

    if (kind == 0 && crest_sss_str > 0.0) {
      let crest_h = smoothstep(0.18, 0.90, in.v_tangent.x);
      let steep = smoothstep(0.04, 0.32, 1.0 - n.y);
      let crest_thin = clamp(crest_h * (0.30 + 1.20 * steep), 0.0, 1.40);
      let back_h = normalize(l + n * 0.68);
      let fwd = pow(clamp(dot(v, -back_h), 0.0, 1.0), 2.1);
      let low_sun_boost = 1.0 + 2.4 * (1.0 - smoothstep(0.02, 0.34, l.y));
      let wrap_sun = clamp(dot(n, l) * 0.45 + 0.55, 0.0, 1.0);
      let grazing = pow(1.0 - nv, 2.0) * 0.30;
      let sss_col = mix(
        vec3<f32>(0.015, 0.44, 0.36),
        vec3<f32>(0.055, 0.60, 0.50),
        clamp(1.0 - local_depth / 12.0, 0.0, 1.0),
      );
      let sss_phase = fwd * 4.4 * low_sun_boost + grazing * 0.32 + wrap_sun * 0.16;
      let sss_dist = smoothstep(230.0, 16.0, dist);
      let transmit = 1.0 - fresnel * 0.55;
      nits += sss_col * (crest_thin * sss_phase * crest_sss_str * sss_dist * transmit / PI) * e_l;
    }
  }

  let final_nits = mix(nits, foam_nits, foam_mask);
  let light = min(final_nits * u_exposure(), vec3<f32>(60000.0));
  var out: FragOut;
  out.o_color = vec4<f32>(select(srgb(light), light, u_linearOut() > 0.5), 1.0);
  out.o_emissive = vec4<f32>(0.0, 0.0, 0.0, 1.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
