// ocean_fft.wgsl — Tessendorf spectral ocean compute pipeline matching
// `crates/simbiguity-waves/src/{spectrum,ocean,ocean_grid}.rs` and
// `crates/simbiguity-waves-wasm/src/ocean_pack.rs`.
//
// Entry points:
//   - init_spectrum      : JONSWAP / Pierson-Moskowitz + TMA depth + directional spread h0(k)
//   - build_conj_neg     : fills h0_conj_neg(k) = conj(h0(-k))
//   - eval_spectrum      : advances Hermitian modes at time t into packed (buf_a, buf_b)
//   - ifft_row_shared    : shared-memory radix-2 unnormalized 1D IFFT along rows (N <= 1024)
//   - ifft_col_shared    : shared-memory radix-2 unnormalized 1D IFFT along columns (N <= 1024)
//   - ifft_global_stage  : global-memory radix-2 IFFT butterfly stage (supports N = 2048+)
//   - pack_ocean_atlas   : computes spatial normals, Jacobian foam, and packs 3N x 2N RGBA8 atlas
//                          plus N x N cascade-2 detail normal & metallic-roughness storage textures.

const PI: f32 = 3.14159265358979323846;
const TAU: f32 = 6.28318530717958647692;
const GRAVITY: f32 = 9.80665;
const PM_ALPHA: f32 = 0.0081;
const PM_BETA: f32 = 0.74;
const PM_PEAK_COEFF: f32 = 0.8771632473301956;
const FRAC_1_SQRT_2: f32 = 0.7071067811865475;

struct OceanUniforms {
  // u0: (n, log2_n, cascade_index, spectrum_kind: 0=JONSWAP, 1=PM)
  u0: vec4<u32>,
  // u1: (seed_lo, seed_hi, fft_stage, fft_axis: 0=row, 1=col)
  u1: vec4<u32>,
  // f0: (patch_size, wind_speed, wind_dir, fetch)
  f0: vec4<f32>,
  // f1: (depth, choppiness, swell, foam_threshold)
  f1: vec4<f32>,
  // f2: (k_min, k_max, time_s, inv_max_disp_xz)
  f2: vec4<f32>,
  // f3: (inv_max_height, foam_strength, write_detail_maps (0/1), pad)
  f3: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: OceanUniforms;

// Per-bin initial spectrum & dispersion buffers (length N * N).
// h0_data: (h0.re, h0.im, h0_conj_neg.re, h0_conj_neg.im)
// disp_meta: (omega, chop_kx, chop_kz, 0)
@group(0) @binding(1) var<storage, read_write> h0_data: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> disp_meta: array<vec4<f32>>;

// Working complex buffers (ping-ponged across IFFT passes).
@group(0) @binding(3) var<storage, read_write> buf_a: array<vec2<f32>>;
@group(0) @binding(4) var<storage, read_write> buf_b: array<vec2<f32>>;
@group(0) @binding(5) var<storage, read_write> scratch_a: array<vec2<f32>>;
@group(0) @binding(6) var<storage, read_write> scratch_b: array<vec2<f32>>;

// Spatial displacement output: (Dx, h, Dz, vel_y) per vertex (used by pack & parity readback).
@group(0) @binding(7) var<storage, read_write> spatial_disp: array<vec4<f32>>;

// Zero-readback output storage textures shared directly with WebGPUExecutor.
@group(1) @binding(0) var atlas_out: texture_storage_2d<rgba8unorm, write>;
@group(1) @binding(1) var detail_normal_out: texture_storage_2d<rgba8unorm, write>;
@group(1) @binding(2) var detail_mr_out: texture_storage_2d<rgba8unorm, write>;

// Half-float 4-cascade output storage textures + persistent foam state buffer.
@group(2) @binding(0) var atlas_f16_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(1) var detail_normal_f16_out: texture_storage_2d<rgba8unorm, write>;
@group(2) @binding(2) var detail_mr_f16_out: texture_storage_2d<rgba8unorm, write>;
@group(2) @binding(3) var<storage, read_write> foam_state: array<f32>;

var<workgroup> smem: array<vec2<f32>, 1024>;

fn hash_u32(v_in: u32) -> u32 {
  var v = v_in;
  v = (v ^ (v >> 16u)) * 0x7feb352du;
  v = (v ^ (v >> 15u)) * 0x846ca68bu;
  return v ^ (v >> 16u);
}

fn rand_uniform(ix: u32, iz: u32, salt: u32) -> f32 {
  let h = hash_u32(
    (ix * 374761393u) ^ (iz * 668265263u) ^ (params.u1.x * 2246822519u) ^ (params.u1.y * 3266489917u) ^ salt,
  );
  // Map to (0, 1] strictly positive for log() in Box-Muller.
  return (f32(h >> 8u) + 0.5) / 16777216.0;
}

fn dispersion_omega(k: f32, depth: f32) -> f32 {
  if (k <= 0.0 || depth <= 0.0) {
    return 0.0;
  }
  let kh = k * depth;
  let t = select(tanh(kh), 1.0, kh > 20.0);
  return sqrt(GRAVITY * k * t);
}

fn group_velocity(k: f32, depth: f32) -> f32 {
  if (k <= 1e-12 || depth <= 0.0) {
    return 0.0;
  }
  let kh = k * depth;
  if (kh > 20.0) {
    let w = sqrt(GRAVITY * k);
    return GRAVITY / (2.0 * w);
  }
  let t = tanh(kh);
  let sech2 = 1.0 - t * t;
  let w = sqrt(GRAVITY * k * t);
  if (w <= 0.0) {
    return 0.0;
  }
  return GRAVITY * (t + kh * sech2) / (2.0 * w);
}

fn pierson_moskowitz(omega: f32, wind_speed: f32) -> f32 {
  if (omega <= 0.0 || wind_speed <= 0.0) {
    return 0.0;
  }
  let r = (GRAVITY / wind_speed) / omega;
  let r2 = r * r;
  let exp_arg = -PM_BETA * r2 * r2;
  if (exp_arg < -80.0) {
    return 0.0;
  }
  let o2 = omega * omega;
  return (PM_ALPHA * GRAVITY * GRAVITY / (o2 * o2 * omega)) * exp(exp_arg);
}

fn jonswap(omega: f32, wind_speed: f32, fetch: f32) -> f32 {
  if (omega <= 0.0 || wind_speed <= 0.0 || fetch <= 0.0) {
    return 0.0;
  }
  let omega_p_pm = PM_PEAK_COEFF * GRAVITY / wind_speed;
  let f_tilde = max(GRAVITY * fetch / (wind_speed * wind_speed), 1.0);
  let alpha = max(0.076 * pow(f_tilde, -0.22), PM_ALPHA);
  let omega_p = max(22.0 * (GRAVITY / wind_speed) * pow(f_tilde, -1.0 / 3.0), omega_p_pm);
  var gamma = 3.3;
  if (f_tilde >= 35000.0) {
    gamma = 1.0;
  } else if (f_tilde > 20000.0) {
    let t = (f_tilde - 20000.0) / 15000.0;
    let s = t * t * (3.0 - 2.0 * t);
    gamma = 3.3 + (1.0 - 3.3) * s;
  }
  let q = omega_p / omega;
  let q2 = q * q;
  let exp_arg = -1.25 * q2 * q2;
  if (exp_arg < -80.0) {
    return 0.0;
  }
  let o2 = omega * omega;
  let base = (alpha * GRAVITY * GRAVITY / (o2 * o2 * omega)) * exp(exp_arg);
  var peak = 1.0;
  if (gamma > 1.0) {
    let sigma = select(0.09, 0.07, omega <= omega_p);
    let d = (omega - omega_p) / (sigma * omega_p);
    peak = pow(gamma, exp(-0.5 * d * d));
  }
  return base * peak;
}

fn tma_depth_factor(omega: f32, depth: f32) -> f32 {
  if (depth <= 0.0) {
    return 1.0;
  }
  let wh = omega * sqrt(depth / GRAVITY);
  if (wh <= 1.0) {
    return 0.5 * wh * wh;
  }
  if (wh < 2.0) {
    let d = 2.0 - wh;
    return 1.0 - 0.5 * d * d;
  }
  return 1.0;
}

fn directional_spread(wave_angle: f32, wind_angle: f32, swell: f32) -> f32 {
  let s = clamp(swell, 0.0, 1.0);
  let c = cos(wave_angle - wind_angle);
  let wind_lobe = select(0.0, (2.0 / PI) * c * c, c > 0.0);
  return (1.0 - s) * wind_lobe + s / TAU;
}

@compute @workgroup_size(16, 16, 1)
fn init_spectrum(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = params.u0.x;
  if (gid.x >= n || gid.y >= n) {
    return;
  }
  let half = n >> 1u;
  let ix = gid.x;
  let iz = gid.y;
  let idx = iz * n + ix;

  let mx = select(i32(ix) - i32(n), i32(ix), ix <= half);
  let mz = select(i32(iz) - i32(n), i32(iz), iz <= half);
  let dk = TAU / params.f0.x;
  let kx = f32(mx) * dk;
  let kz = f32(mz) * dk;
  let k = sqrt(kx * kx + kz * kz);

  let k_min = params.f2.x;
  let k_max = params.f2.y;
  if (k <= 1e-12 || k < k_min || k >= k_max) {
    h0_data[idx] = vec4<f32>(0.0);
    disp_meta[idx] = vec4<f32>(0.0);
    return;
  }

  let depth = params.f1.x;
  let w = dispersion_omega(k, depth);
  let chop = params.f1.y;
  let ckx = select(0.0, chop * (kx / k), ix != half);
  let ckz = select(0.0, chop * (kz / k), iz != half);
  disp_meta[idx] = vec4<f32>(w, ckx, ckz, 0.0);

  let wind_speed = params.f0.y;
  let wind_dir = params.f0.z;
  let fetch = params.f0.w;
  let swell = params.f1.z;
  var s_omega = 0.0;
  if (params.u0.w == 0u) {
    s_omega = jonswap(w, wind_speed, fetch) * tma_depth_factor(w, depth);
  } else {
    s_omega = pierson_moskowitz(w, wind_speed);
  }
  let cg = group_velocity(k, depth);
  let spread = directional_spread(atan2(kz, kx), wind_dir, swell);
  let psi = s_omega * spread * (cg / k);

  if (psi > 0.0) {
    let amp = sqrt(0.5 * psi * dk * dk);
    let u1 = rand_uniform(ix, iz, 0x9e3779b9u);
    let u2 = rand_uniform(ix, iz, 0x85ebca6bu);
    let mag = sqrt(-2.0 * log(max(u1, 1e-7))) * FRAC_1_SQRT_2;
    let theta = TAU * u2;
    let h0_re = mag * cos(theta) * amp;
    let h0_im = mag * sin(theta) * amp;
    h0_data[idx] = vec4<f32>(h0_re, h0_im, 0.0, 0.0);
  } else {
    h0_data[idx] = vec4<f32>(0.0);
  }
}

@compute @workgroup_size(16, 16, 1)
fn build_conj_neg(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = params.u0.x;
  if (gid.x >= n || gid.y >= n) {
    return;
  }
  let ix = gid.x;
  let iz = gid.y;
  let idx = iz * n + ix;
  let neg_x = (n - ix) % n;
  let neg_z = (n - iz) % n;
  let partner = h0_data[neg_z * n + neg_x];
  let cur = h0_data[idx];
  h0_data[idx] = vec4<f32>(cur.x, cur.y, partner.x, -partner.y);
}

@compute @workgroup_size(16, 16, 1)
fn eval_spectrum(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = params.u0.x;
  if (gid.x >= n || gid.y >= n) {
    return;
  }
  let idx = gid.y * n + gid.x;
  let dm = disp_meta[idx];
  let w = dm.x;
  let ckx = dm.y;
  let ckz = dm.z;

  if (w == 0.0) {
    buf_a[idx] = vec2<f32>(0.0);
    buf_b[idx] = vec2<f32>(0.0);
    return;
  }

  let h0 = h0_data[idx];
  let t = params.f2.z;
  let phase = w * t;
  let s = sin(phase);
  let c = cos(phase);

  // e^{-i w t} = c - i s; e^{+i w t} = c + i s
  let p_re = h0.x * c + h0.y * s;
  let p_im = h0.y * c - h0.x * s;
  let q_re = h0.z * c - h0.w * s;
  let q_im = h0.w * c + h0.z * s;

  let h_re = p_re + q_re;
  let h_im = p_im + q_im;
  let dh_re = w * (p_im - q_im);
  let dh_im = -w * (p_re - q_re);

  // Pack buf_a = H + i*Dx_hat => spatial (h, Dx)
  let scale_a = 1.0 - ckx;
  buf_a[idx] = vec2<f32>(h_re * scale_a, h_im * scale_a);

  // Pack buf_b = Dz_hat + i*dHdt => spatial (Dz, vel_y)
  let dz_re = -ckz * h_im;
  let dz_im = ckz * h_re;
  buf_b[idx] = vec2<f32>(dz_re - dh_im, dz_im + dh_re);
}

fn bit_reverse(v: u32, log2_n: u32) -> u32 {
  return reverseBits(v) >> (32u - log2_n);
}

fn cmul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
  return vec2<f32>(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

fn run_shared_ifft_1d(lid: u32, n: u32, log2_n: u32) {
  let half_n = n >> 1u;
  for (var s = 0u; s < log2_n; s = s + 1u) {
    let half_len = 1u << s;
    let full_len = half_len << 1u;
    let inv_full = TAU / f32(full_len);
    for (var b = lid; b < half_n; b = b + 256u) {
      let grp = b >> s;
      let j = b & (half_len - 1u);
      let idx0 = grp * full_len + j;
      let idx1 = idx0 + half_len;
      let ang = f32(j) * inv_full;
      let tw = vec2<f32>(cos(ang), sin(ang));
      let u = smem[idx0];
      let v = cmul(smem[idx1], tw);
      smem[idx0] = u + v;
      smem[idx1] = u - v;
    }
    workgroupBarrier();
  }
}

// Dispatched with workgroups (N, 2, 1): wg.y = 0 -> buf_a->scratch_a, wg.y = 1 -> buf_b->scratch_b.
@compute @workgroup_size(256, 1, 1)
fn ifft_row_shared(
  @builtin(local_invocation_id) lid3: vec3<u32>,
  @builtin(workgroup_id) wg: vec3<u32>,
) {
  let n = params.u0.x;
  let log2_n = params.u0.y;
  let lid = lid3.x;
  let row_off = wg.x * n;

  for (var k = lid; k < n; k = k + 256u) {
    let rev = bit_reverse(k, log2_n);
    if (wg.y == 0u) {
      smem[k] = buf_a[row_off + rev];
    } else {
      smem[k] = buf_b[row_off + rev];
    }
  }
  workgroupBarrier();
  run_shared_ifft_1d(lid, n, log2_n);
  for (var k = lid; k < n; k = k + 256u) {
    if (wg.y == 0u) {
      scratch_a[row_off + k] = smem[k];
    } else {
      scratch_b[row_off + k] = smem[k];
    }
  }
}

// Dispatched with workgroups (N, 2, 1): wg.y = 0 -> scratch_a->buf_a, wg.y = 1 -> scratch_b->buf_b.
@compute @workgroup_size(256, 1, 1)
fn ifft_col_shared(
  @builtin(local_invocation_id) lid3: vec3<u32>,
  @builtin(workgroup_id) wg: vec3<u32>,
) {
  let n = params.u0.x;
  let log2_n = params.u0.y;
  let lid = lid3.x;
  let col = wg.x;

  for (var k = lid; k < n; k = k + 256u) {
    let rev = bit_reverse(k, log2_n);
    if (wg.y == 0u) {
      smem[k] = scratch_a[rev * n + col];
    } else {
      smem[k] = scratch_b[rev * n + col];
    }
  }
  workgroupBarrier();
  run_shared_ifft_1d(lid, n, log2_n);
  for (var k = lid; k < n; k = k + 256u) {
    if (wg.y == 0u) {
      buf_a[k * n + col] = smem[k];
    } else {
      buf_b[k * n + col] = smem[k];
    }
  }
}

// General Stockham-style global-memory radix-2 IFFT butterfly stage for grids > 1024 (e.g., 2048^2).
// u1.z = stage s (0..log2_n-1), u1.w = axis (0=row, 1=col), u0.z bit 0 = direction (0: buf->scratch, 1: scratch->buf).
@compute @workgroup_size(16, 16, 1)
fn ifft_global_stage(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = params.u0.x;
  if (gid.x >= n || gid.y >= n) {
    return;
  }
  let stage = params.u1.z;
  let axis = params.u1.w;
  let ping = (params.u0.z & 1u) == 0u;
  let half_len = 1u << stage;
  let full_len = half_len << 1u;

  let coord = select(gid.y, gid.x, axis == 0u);
  let other = select(gid.x, gid.y, axis == 0u);
  let j = coord & (half_len - 1u);
  let k = coord >> (stage + 1u);
  let in0_c = k * half_len + j;
  let in1_c = in0_c + (n >> 1u);

  let in0 = select(in0_c * n + other, other * n + in0_c, axis == 0u);
  let in1 = select(in1_c * n + other, other * n + in1_c, axis == 0u);
  let out_idx = gid.y * n + gid.x;

  let is_upper = (coord & half_len) != 0u;
  let ang = TAU * f32(j) / f32(full_len);
  let tw = vec2<f32>(cos(ang), sin(ang));

  if (ping) {
    let a0 = buf_a[in0];
    let a1 = cmul(buf_a[in1], tw);
    let b0 = buf_b[in0];
    let b1 = cmul(buf_b[in1], tw);
    scratch_a[out_idx] = select(a0 + a1, a0 - a1, is_upper);
    scratch_b[out_idx] = select(b0 + b1, b0 - b1, is_upper);
  } else {
    let a0 = scratch_a[in0];
    let a1 = cmul(scratch_a[in1], tw);
    let b0 = scratch_b[in0];
    let b1 = cmul(scratch_b[in1], tw);
    buf_a[out_idx] = select(a0 + a1, a0 - a1, is_upper);
    buf_b[out_idx] = select(b0 + b1, b0 - b1, is_upper);
  }
}

@compute @workgroup_size(16, 16, 1)
fn unpack_spatial(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = params.u0.x;
  if (gid.x >= n || gid.y >= n) {
    return;
  }
  let idx = gid.y * n + gid.x;
  let a = buf_a[idx];
  let b = buf_b[idx];
  // Matches Ocean::step: disp = (a.im, a.re, b.re), vel_y = b.im
  spatial_disp[idx] = vec4<f32>(a.y, a.x, b.x, b.y);
}

struct OceanSurfaceSample {
  disp: vec4<f32>,
  normal: vec3<f32>,
  inst_foam: f32,
};

fn compute_ocean_normal_foam(ix: u32, iz: u32, n: u32) -> OceanSurfaceSample {
  let mask = n - 1u;
  let idx = iz * n + ix;

  let xm = (ix + n - 1u) & mask;
  let xp = (ix + 1u) & mask;
  let zm = (iz + n - 1u) & mask;
  let zp = (iz + 1u) & mask;

  let d_c = spatial_disp[idx];
  let dxm = spatial_disp[iz * n + xm];
  let dxp = spatial_disp[iz * n + xp];
  let dzm = spatial_disp[zm * n + ix];
  let dzp = spatial_disp[zp * n + ix];

  let cell = params.f0.x / f32(n);
  let inv_2cell = 1.0 / (2.0 * cell);

  let ddx_dx = (dxp.x - dxm.x) * inv_2cell;
  let dh_dx = (dxp.y - dxm.y) * inv_2cell;
  let ddz_dx = (dxp.z - dxm.z) * inv_2cell;

  let ddx_dz = (dzp.x - dzm.x) * inv_2cell;
  let dh_dz = (dzp.y - dzm.y) * inv_2cell;
  let ddz_dz = (dzp.z - dzm.z) * inv_2cell;

  let tx = vec3<f32>(1.0 + ddx_dx, dh_dx, ddz_dx);
  let tz = vec3<f32>(ddx_dz, dh_dz, 1.0 + ddz_dz);
  let raw_n = cross(tz, tx);
  let len = length(raw_n);
  var nm = vec3<f32>(0.0, 1.0, 0.0);
  if (len > 1e-12) {
    nm = vec3<f32>(raw_n.x / len, abs(raw_n.y) / len, raw_n.z / len);
  }

  let jac = (1.0 + ddx_dx) * (1.0 + ddz_dz) - ddx_dz * ddz_dx;
  let foam_thresh = params.f1.w;
  let inv_thresh = select(20.0, 1.0 / foam_thresh, foam_thresh > 0.05);
  var inst_foam = 0.0;
  if (foam_thresh > 0.0 && jac < foam_thresh) {
    inst_foam = clamp((foam_thresh - jac) * inv_thresh, 0.0, 1.0);
  }

  var out: OceanSurfaceSample;
  out.disp = d_c;
  out.normal = nm;
  out.inst_foam = inst_foam;
  return out;
}

@compute @workgroup_size(16, 16, 1)
fn pack_ocean_atlas(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = params.u0.x;
  if (gid.x >= n || gid.y >= n) {
    return;
  }
  let ix = gid.x;
  let iz = gid.y;
  let surf = compute_ocean_normal_foam(ix, iz, n);
  let d_c = surf.disp;
  let nm = surf.normal;
  let foam = surf.inst_foam;

  let cascade = params.u0.z;
  let x_off = cascade * n;
  let inv_xz = params.f2.w;
  let inv_y = params.f3.x;

  let top_val = vec4<f32>(
    clamp(d_c.x * inv_xz, -1.0, 1.0) * 0.5 + 0.5,
    clamp(d_c.y * inv_y, -1.0, 1.0) * 0.5 + 0.5,
    clamp(d_c.z * inv_xz, -1.0, 1.0) * 0.5 + 0.5,
    foam,
  );
  let bot_val = vec4<f32>(
    clamp(nm.x, -1.0, 1.0) * 0.5 + 0.5,
    clamp(nm.y, 0.0, 1.0),
    clamp(nm.z, -1.0, 1.0) * 0.5 + 0.5,
    1.0,
  );

  textureStore(atlas_out, vec2<i32>(i32(x_off + ix), i32(iz)), top_val);
  textureStore(atlas_out, vec2<i32>(i32(x_off + ix), i32(n + iz)), bot_val);

  if (params.f3.z > 0.5) {
    let det_n = vec4<f32>(
      clamp(nm.x, -1.0, 1.0) * 0.5 + 0.5,
      clamp(nm.z, -1.0, 1.0) * 0.5 + 0.5,
      clamp(max(nm.y, 0.1), -1.0, 1.0) * 0.5 + 0.5,
      1.0,
    );
    let rough_mult = 0.08 + 0.88 * foam;
    textureStore(detail_normal_out, vec2<i32>(i32(ix), i32(iz)), det_n);
    textureStore(detail_mr_out, vec2<i32>(i32(ix), i32(iz)), vec4<f32>(1.0, rough_mult, 0.0, 1.0));
  }
}

// Packs unquantized half-float displacement (top half: Dx, h, Dz, persistent_foam)
// and LEAN slope/second-moment/instantaneous-foam (bottom half: sx, sz, sx^2+sz^2, inst_foam)
// into a 4N x 2N rgba16float atlas with per-cascade exponential foam persistence.
@compute @workgroup_size(16, 16, 1)
fn pack_ocean_atlas_f16(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = params.u0.x;
  if (gid.x >= n || gid.y >= n) {
    return;
  }
  let ix = gid.x;
  let iz = gid.y;
  let idx = iz * n + ix;
  let surf = compute_ocean_normal_foam(ix, iz, n);
  let d_c = surf.disp;
  let nm = surf.normal;
  let inst_foam = surf.inst_foam;

  let cascade = params.u0.z;
  let dt = clamp(params.f3.w, 0.0, 0.5);
  let tau = select(6.0, select(4.5, select(3.0, 1.8, cascade >= 3u), cascade == 2u), cascade == 1u);
  let foam_idx = cascade * n * n + idx;
  let prev = select(0.0, foam_state[foam_idx], params.f2.z > 0.001 && dt > 0.0);
  let decayed = prev * exp(-dt / tau);
  let persist = clamp(max(decayed, inst_foam * 0.85) + inst_foam * min(dt * 1.4, 0.45), 0.0, 1.0);
  foam_state[foam_idx] = persist;

  let inv_ny = 1.0 / max(nm.y, 0.14);
  let sx = clamp(nm.x * inv_ny, -4.0, 4.0);
  let sz = clamp(nm.z * inv_ny, -4.0, 4.0);
  let s2 = sx * sx + sz * sz;

  let x_off = cascade * n;
  let top_val = vec4<f32>(d_c.x, d_c.y, d_c.z, persist);
  let bot_val = vec4<f32>(sx, sz, s2, inst_foam);

  textureStore(atlas_f16_out, vec2<i32>(i32(x_off + ix), i32(iz)), top_val);
  textureStore(atlas_f16_out, vec2<i32>(i32(x_off + ix), i32(n + iz)), bot_val);

  if (params.f3.z > 0.5) {
    let det_n = vec4<f32>(
      clamp(nm.x, -1.0, 1.0) * 0.5 + 0.5,
      clamp(nm.z, -1.0, 1.0) * 0.5 + 0.5,
      clamp(max(nm.y, 0.1), -1.0, 1.0) * 0.5 + 0.5,
      1.0,
    );
    let rough_mult = 0.08 + 0.88 * persist;
    textureStore(detail_normal_f16_out, vec2<i32>(i32(ix), i32(iz)), det_n);
    textureStore(detail_mr_f16_out, vec2<i32>(i32(ix), i32(iz)), vec4<f32>(1.0, rough_mult, 0.0, 1.0));
  }
}
