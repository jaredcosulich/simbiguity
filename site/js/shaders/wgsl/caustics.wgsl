// caustics.wgsl — 2D water wave heightfield + dispersive Snell-refraction
// spectral RGB caustic splatting matching `crates/simbiguity-optics/src/{caustics,spectral}.rs`.
//
// Entry points:
//   - step_wave           : advances double-buffered `rgba32float` heightfield (h_cur, h_prev)
//   - clear_caustics      : zeros RGB fixed-point atomic floor accumulation buffer
//   - splat_caustics      : Snell refraction + Fresnel transmittance + periodic bilinear scatter
//                           (weights sum to exact 1.0 -> energy conserving per RGB channel)
//   - resolve_caustics_tex: writes spectral caustic floor RGBA8 & water surface normal RGBA8
//                           directly to storage textures for zero-readback WebGPUExecutor hand-off.

const ACCUM_SCALE: f32 = 65536.0;

struct CausticUniforms {
  // u0: (width, height, basin_kind: 0=pool/1=creek, source_count)
  u0: vec4<u32>,
  // f0: (cell_size, depth, wave_c2_dt2_invdx2, wave_damping)
  f0: vec4<f32>,
  // f1: (sun_x, sun_y, sun_z, time_s)
  f1: vec4<f32>,
  // f2: (n_red, n_green, n_blue, flat_irrad_g)
  f2: vec4<f32>,
  // f3: (sun_col_r, sun_col_g, sun_col_b, drop_active)
  f3: vec4<f32>,
  // drop: (cx_cells, cy_cells, radius_cells, amp)
  drop_param: vec4<f32>,
  // Up to 6 harmonic ripple sources: (x_cells, y_cells, freq_rad_s, amp)
  sources: array<vec4<f32>, 6>,
};

@group(0) @binding(0) var<uniform> params: CausticUniforms;
@group(0) @binding(1) var wave_in: texture_2d<f32>;
@group(0) @binding(2) var wave_out: texture_storage_2d<rgba32float, write>;
// RGB fixed-point atomic floor irradiance accumulator: index (j * W + i) * 3 + ch.
@group(0) @binding(3) var<storage, read_write> accum_rgb: array<atomic<u32>>;
// Float RGB irradiance output for parity readback: vec4(irrad_r, irrad_g, irrad_b, ratio_g).
@group(0) @binding(4) var<storage, read_write> irrad_out: array<vec4<f32>>;
// Zero-readback output storage textures for WebGPUExecutor.
@group(0) @binding(5) var floor_tex_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(6) var surface_tex_out: texture_storage_2d<rgba8unorm, write>;

fn fresnel_transmittance(cos_i_in: f32, n1: f32, n2: f32) -> f32 {
  let cos_i = clamp(cos_i_in, 0.0, 1.0);
  if (cos_i <= 0.0 || n1 <= 0.0 || n2 <= 0.0) {
    return 0.0;
  }
  let eta = n1 / n2;
  let sin_t2 = eta * eta * max(1.0 - cos_i * cos_i, 0.0);
  if (sin_t2 >= 1.0) {
    return 0.0;
  }
  let cos_t = sqrt(max(1.0 - sin_t2, 0.0));
  let rs_den = n1 * cos_i + n2 * cos_t;
  let rp_den = n2 * cos_i + n1 * cos_t;
  if (rs_den <= 0.0 || rp_den <= 0.0) {
    return 0.0;
  }
  let rs = (n1 * cos_i - n2 * cos_t) / rs_den;
  let rp = (n2 * cos_i - n1 * cos_t) / rp_den;
  return clamp(1.0 - 0.5 * (rs * rs + rp * rp), 0.0, 1.0);
}

@compute @workgroup_size(16, 16, 1)
fn step_wave(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = i32(params.u0.x);
  let h = i32(params.u0.y);
  let x = i32(gid.x);
  let y = i32(gid.y);
  if (x >= w || y >= h) {
    return;
  }

  let xl = select(x - 1, w - 1, x == 0);
  let xr = select(x + 1, 0, x + 1 == w);
  let yd = select(y - 1, h - 1, y == 0);
  let yu = select(y + 1, 0, y + 1 == h);

  let c = textureLoad(wave_in, vec2<i32>(x, y), 0);
  let h_cur = c.x;
  let h_prev = c.y;
  let hl = textureLoad(wave_in, vec2<i32>(xl, y), 0).x;
  let hr = textureLoad(wave_in, vec2<i32>(xr, y), 0).x;
  let hd = textureLoad(wave_in, vec2<i32>(x, yd), 0).x;
  let hu = textureLoad(wave_in, vec2<i32>(x, yu), 0).x;

  let lap = (hl + hr + hd + hu) - 4.0 * h_cur;
  let k = params.f0.z;
  let damp = params.f0.w;
  var h_next = (2.0 * h_cur - h_prev + k * lap) * damp;

  // Apply continuous harmonic ripple emitters if active.
  let sc = min(params.u0.w, 6u);
  let t = params.f1.w;
  for (var s = 0u; s < sc; s = s + 1u) {
    let src = params.sources[s];
    let dx = f32(x) - src.x;
    let dy = f32(y) - src.y;
    let d2 = dx * dx + dy * dy;
    if (d2 < 9.0) {
      let falloff = exp(-0.45 * d2);
      h_next = h_next + src.w * sin(src.z * t) * falloff * 0.12;
    }
  }

  // Optional single Gaussian drop impulse.
  if (params.f3.w > 0.5) {
    let dx = f32(x) - params.drop_param.x;
    let dy = f32(y) - params.drop_param.y;
    let rad = max(params.drop_param.z, 1.0);
    let r2 = (dx * dx + dy * dy) / (rad * rad);
    if (r2 < 6.0) {
      h_next = h_next + params.drop_param.w * exp(-r2);
    }
  }

  textureStore(wave_out, vec2<i32>(x, y), vec4<f32>(h_next, h_cur, c.z, 0.0));
}

@compute @workgroup_size(256, 1, 1)
fn clear_caustics(@builtin(global_invocation_id) gid: vec3<u32>) {
  let total = params.u0.x * params.u0.y * 3u;
  if (gid.x >= total) {
    return;
  }
  atomicStore(&accum_rgb[gid.x], 0u);
}

fn wrap_coord(v: i32, n: i32) -> i32 {
  let r = v % n;
  return select(r, r + n, r < 0);
}

fn refract_vertex(
  w: i32,
  h_rows: i32,
  x: i32,
  y: i32,
  sun: vec3<f32>,
  depth: f32,
  inv_cell: f32,
  n_water: f32,
) -> vec3<f32> {
  let xl = select(x - 1, w - 1, x == 0);
  let xr = select(x + 1, 0, x + 1 == w);
  let yd = select(y - 1, h_rows - 1, y == 0);
  let yu = select(y + 1, 0, y + 1 == h_rows);

  let hc = textureLoad(wave_in, vec2<i32>(x, y), 0).x;
  let hl = textureLoad(wave_in, vec2<i32>(xl, y), 0).x;
  let hr = textureLoad(wave_in, vec2<i32>(xr, y), 0).x;
  let hd = textureLoad(wave_in, vec2<i32>(x, yd), 0).x;
  let hu = textureLoad(wave_in, vec2<i32>(x, yu), 0).x;

  let dhx = (hr - hl) * 0.5 * inv_cell;
  let dhz = (hu - hd) * 0.5 * inv_cell;
  let len2 = dhx * dhx + 1.0 + dhz * dhz;
  let proj = sun.y - dhx * sun.x - dhz * sun.z;
  let drop = depth + hc;
  if (proj <= 1e-6 || drop <= 0.0) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  let eta = 1.0 / n_water;
  let eta2 = eta * eta;
  let ct_l = sqrt(max((1.0 - eta2) * len2 + eta2 * proj * proj, 0.0));
  let n_ct = n_water * ct_l;
  let n_ci = n_water * proj;
  let rs_den = proj + n_ct;
  let rp_den = n_ci + ct_l;
  let den_prod = rs_den * rp_den;
  if (den_prod <= 0.0) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  let rs = (proj - n_ct) / rs_den;
  let rp = (n_ci - ct_l) / rp_den;
  let t_fres = clamp(1.0 - 0.5 * (rs * rs + rp * rp), 0.0, 1.0);
  let e_cell = proj * t_fres;

  let c_num = eta * proj - ct_l;
  let tx_l2 = -eta * sun.x * len2 - c_num * dhx;
  let ty_l2 = -eta * sun.y * len2 + c_num;
  let tz_l2 = -eta * sun.z * len2 - c_num * dhz;
  if (ty_l2 >= -1e-6) {
    return vec3<f32>(0.0, 0.0, 0.0);
  }
  let s = (drop * inv_cell) / (-ty_l2);
  return vec3<f32>(tx_l2 * s, tz_l2 * s, e_cell);
}

fn atomic_splat_bilinear(w: i32, h_rows: i32, fx: f32, fz: f32, energy: f32, ch: u32) {
  let ix0_raw = i32(floor(fx));
  let iz0_raw = i32(floor(fz));
  let u = fx - f32(ix0_raw);
  let v = fz - f32(iz0_raw);

  let ix0 = wrap_coord(ix0_raw, w);
  let iz0 = wrap_coord(iz0_raw, h_rows);
  let ix1 = wrap_coord(ix0 + 1, w);
  let iz1 = wrap_coord(iz0 + 1, h_rows);

  let total_q = u32(round(energy * ACCUM_SCALE));
  let w00 = u32(round(f32(total_q) * (1.0 - u) * (1.0 - v)));
  let w10 = u32(round(f32(total_q) * u * (1.0 - v)));
  let w01 = u32(round(f32(total_q) * (1.0 - u) * v));
  let sum3 = w00 + w10 + w01;
  let w11 = select(0u, total_q - sum3, total_q >= sum3);

  let uw = u32(w);
  atomicAdd(&accum_rgb[(u32(iz0) * uw + u32(ix0)) * 3u + ch], w00);
  atomicAdd(&accum_rgb[(u32(iz0) * uw + u32(ix1)) * 3u + ch], w10);
  atomicAdd(&accum_rgb[(u32(iz1) * uw + u32(ix0)) * 3u + ch], w01);
  atomicAdd(&accum_rgb[(u32(iz1) * uw + u32(ix1)) * 3u + ch], w11);
}

fn splat_channel_quad(
  w: i32,
  h_rows: i32,
  x: i32,
  y: i32,
  sun: vec3<f32>,
  depth: f32,
  inv_cell: f32,
  n_water: f32,
  ch: u32,
) {
  let x1 = select(x + 1, 0, x + 1 == w);
  let y1 = select(y + 1, 0, y + 1 == h_rows);
  let r00 = refract_vertex(w, h_rows, x, y, sun, depth, inv_cell, n_water);
  let e_cell = r00.z;
  if (e_cell <= 0.0) {
    return;
  }
  let r10 = refract_vertex(w, h_rows, x1, y, sun, depth, inv_cell, n_water);
  let r01 = refract_vertex(w, h_rows, x, y1, sun, depth, inv_cell, n_water);
  let r11 = refract_vertex(w, h_rows, x1, y1, sun, depth, inv_cell, n_water);

  let bx = abs(r10.x - r00.x) + abs(r01.x - r00.x) + abs(r11.x - r10.x);
  let bz = abs(r10.y - r00.y) + abs(r01.y - r00.y) + abs(r11.y - r10.y);
  let fi = f32(x);
  let fj = f32(y);

  if (bx <= 0.5 && bz <= 0.5) {
    let cx = fi + 0.25 * (r00.x + r10.x + r01.x + r11.x);
    let cz = fj + 0.25 * (r00.y + r10.y + r01.y + r11.y);
    atomic_splat_bilinear(w, h_rows, cx, cz, e_cell, ch);
    return;
  }
  let sub_f = clamp(ceil(max(bx, bz) * 2.0), 2.0, 6.0);
  let sub = i32(sub_f);
  let inv_sub = 1.0 / sub_f;
  let sub_e = e_cell * inv_sub * inv_sub;
  for (var sj = 0; sj < sub; sj = sj + 1) {
    let tv = (f32(sj) + 0.5) * inv_sub;
    for (var si = 0; si < sub; si = si + 1) {
      let tu = (f32(si) + 0.5) * inv_sub;
      let dx = mix(mix(r00.x, r10.x, tu), mix(r01.x, r11.x, tu), tv);
      let dz = mix(mix(r00.y, r10.y, tu), mix(r01.y, r11.y, tu), tv);
      atomic_splat_bilinear(w, h_rows, fi + tu - 0.5 + dx, fj + tv - 0.5 + dz, sub_e, ch);
    }
  }
}

@compute @workgroup_size(16, 16, 1)
fn splat_caustics(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = i32(params.u0.x);
  let h_rows = i32(params.u0.y);
  let x = i32(gid.x);
  let y = i32(gid.y);
  if (x >= w || y >= h_rows) {
    return;
  }
  let inv_cell = 1.0 / max(params.f0.x, 1e-6);
  let sun = normalize(params.f1.xyz);
  let depth = params.f0.y;

  splat_channel_quad(w, h_rows, x, y, sun, depth, inv_cell, params.f2.x, 0u);
  splat_channel_quad(w, h_rows, x, y, sun, depth, inv_cell, params.f2.y, 1u);
  splat_channel_quad(w, h_rows, x, y, sun, depth, inv_cell, params.f2.z, 2u);
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
  let clamped = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
  let lo = clamped * 12.92;
  let hi = 1.055 * pow(clamped, vec3<f32>(1.0 / 2.4)) - 0.055;
  return select(hi, lo, clamped <= vec3<f32>(0.0031308));
}

@compute @workgroup_size(16, 16, 1)
fn resolve_caustics_tex(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = i32(params.u0.x);
  let h_rows = i32(params.u0.y);
  let x = i32(gid.x);
  let y = i32(gid.y);
  if (x >= w || y >= h_rows) {
    return;
  }

  let idx = u32(y) * u32(w) + u32(x);
  let ir = f32(atomicLoad(&accum_rgb[idx * 3u + 0u])) / ACCUM_SCALE;
  let ig = f32(atomicLoad(&accum_rgb[idx * 3u + 1u])) / ACCUM_SCALE;
  let ib = f32(atomicLoad(&accum_rgb[idx * 3u + 2u])) / ACCUM_SCALE;
  let flat_g = max(params.f2.w, 1e-5);
  irrad_out[idx] = vec4<f32>(ir, ig, ib, ig / flat_g);

  // Pool tile vs pebble creek procedural floor albedo.
  var albedo = vec3<f32>(0.26, 0.59, 0.75);
  if (params.u0.z == 0u) {
    let step_px = max(w / 8, 4);
    let lx = x % step_px;
    let ly = y % step_px;
    if (lx == 0 || ly == 0) {
      albedo = vec3<f32>(0.22, 0.36, 0.44);
    } else if (((x / step_px) + (y / step_px)) % 2 == 0) {
      albedo = vec3<f32>(0.28, 0.62, 0.78);
    }
  } else {
    let u = f32(x) / f32(w) * 12.0;
    let v = f32(y) / f32(h_rows) * 12.0;
    let p = fract(sin(floor(u) * 127.1 + floor(v) * 311.7) * 43758.5453);
    albedo = mix(vec3<f32>(0.32, 0.31, 0.26), vec3<f32>(0.49, 0.40, 0.27), p);
  }

  // Beer-Lambert absorption in clean water (red attenuates strongest).
  let depth = params.f0.y;
  let absorb = exp(-vec3<f32>(0.42, 0.08, 0.03) * depth);
  let ratio = vec3<f32>(ir, ig, ib) / flat_g;
  let lit = albedo * absorb * params.f3.xyz * (0.22 + 0.92 * ratio);
  // Soft HDR compression so bright caustic filaments stay luminous without hard clipping.
  let mapped = lit / (vec3<f32>(1.0) + lit * 0.45);
  textureStore(floor_tex_out, vec2<i32>(x, y), vec4<f32>(linear_to_srgb(mapped), 1.0));

  // Surface normal texture for Fresnel water reflections.
  let xl = select(x - 1, w - 1, x == 0);
  let xr = select(x + 1, 0, x + 1 == w);
  let yd = select(y - 1, h_rows - 1, y == 0);
  let yu = select(y + 1, 0, y + 1 == h_rows);
  let inv_cell = 1.0 / max(params.f0.x, 1e-6);
  let dh_dx = (textureLoad(wave_in, vec2<i32>(xr, y), 0).x - textureLoad(wave_in, vec2<i32>(xl, y), 0).x) * 0.5 * inv_cell;
  let dh_dz = (textureLoad(wave_in, vec2<i32>(x, yu), 0).x - textureLoad(wave_in, vec2<i32>(x, yd), 0).x) * 0.5 * inv_cell;
  let n = normalize(vec3<f32>(-dh_dx, 1.0, -dh_dz));
  textureStore(
    surface_tex_out,
    vec2<i32>(x, y),
    vec4<f32>(n.x * 0.5 + 0.5, n.z * 0.5 + 0.5, max(n.y, 0.1) * 0.5 + 0.5, 1.0),
  );
}
