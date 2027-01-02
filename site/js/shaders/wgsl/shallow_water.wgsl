// shallow_water.wgsl — Well-balanced 2D finite-volume shallow-water equations
// matching `crates/simbiguity-rivers/src/{hll,reconstruct,friction,wetdry,field}.rs`.
//
// Uses Audusse et al. (2004) hydrostatic reconstruction, Toro two-rarefaction /
// Ritter wet-dry HLL fluxes, semi-implicit Manning bed friction, and strictly
// conservative interior interface flux differences so total water mass is
// conserved to f32 precision on double-buffered `rgba32float` storage textures.
//
// State texture texel layout (`rgba32float`):
//   r = h (water depth, m >= 0)
//   g = hu (x-discharge, m^2/s)
//   b = hv (z-discharge, m^2/s)
//   a = bed (terrain elevation z_b, m)
//
// Flux buffer layout (`vec4<f32>` per cell interface):
//   x = F_h (mass flux), y = F_mom_n (normal momentum flux),
//   z = F_mom_t (tangential momentum flux), w = z_star (reconstructed bed)

const GRAVITY: f32 = 9.81;
const H_DRY: f32 = 1e-6;

struct ShallowWaterUniforms {
  // u0: (width, height, boundary_mode: 0=closed_walls, 1=open_x_closed_z, overlay_mode: 0=depth, 1=froude)
  u0: vec4<u32>,
  // f0: (dt, dx, manning_n, rain_m_s)
  f0: vec4<f32>,
  // f1: (inflow_depth, inflow_hu, max_bed_height, min_bed_height)
  f1: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: ShallowWaterUniforms;
@group(0) @binding(1) var state_in: texture_2d<f32>;
@group(0) @binding(2) var state_out: texture_storage_2d<rgba32float, write>;
// Interior/boundary face fluxes: flux_x has (W+1)*H entries, flux_y has W*(H+1) entries.
@group(0) @binding(3) var<storage, read_write> flux_x: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> flux_y: array<vec4<f32>>;
// Zero-readback RGBA8 render texture written directly for WebGPUExecutor binding.
@group(0) @binding(5) var color_out: texture_storage_2d<rgba8unorm, write>;

fn wave_celerity(h: f32) -> f32 {
  return select(0.0, sqrt(GRAVITY * h), h > H_DRY);
}

fn hll_flux(h_l: f32, u_l: f32, v_l: f32, h_r: f32, u_r: f32, v_r: f32) -> vec3<f32> {
  let wet_l = h_l > H_DRY;
  let wet_r = h_r > H_DRY;
  if (!wet_l && !wet_r) {
    return vec3<f32>(0.0);
  }
  let c_l = wave_celerity(h_l);
  let c_r = wave_celerity(h_r);

  var s_l = 0.0;
  var s_r = 0.0;
  if (wet_l && wet_r) {
    let u_star = 0.5 * (u_l + u_r) + c_l - c_r;
    let c_star = 0.5 * (c_l + c_r) + 0.25 * (u_l - u_r);
    s_l = min(u_l - c_l, u_star - c_star);
    s_r = max(u_r + c_r, u_star + c_star);
  } else if (wet_l) {
    s_l = u_l - c_l;
    s_r = u_l + 2.0 * c_l;
  } else {
    s_l = u_r - 2.0 * c_r;
    s_r = u_r + c_r;
  }

  let s_l_neg = min(s_l, 0.0);
  let s_r_pos = max(s_r, 0.0);
  let denom = s_r_pos - s_l_neg;
  if (denom <= 0.0) {
    return vec3<f32>(0.0);
  }
  let inv = 1.0 / denom;
  let sl_sr = s_l_neg * s_r_pos;

  let hu_l = h_l * u_l;
  let hu_r = h_r * u_r;
  let fl_mn = hu_l * u_l + 0.5 * GRAVITY * h_l * h_l;
  let fr_mn = hu_r * u_r + 0.5 * GRAVITY * h_r * h_r;
  let fl_mt = hu_l * v_l;
  let fr_mt = hu_r * v_r;

  return vec3<f32>(
    (s_r_pos * hu_l - s_l_neg * hu_r + sl_sr * (h_r - h_l)) * inv,
    (s_r_pos * fl_mn - s_l_neg * fr_mn + sl_sr * (hu_r - hu_l)) * inv,
    (s_r_pos * fl_mt - s_l_neg * fr_mt + sl_sr * (h_r * v_r - h_l * v_l)) * inv,
  );
}

fn recover_vel(st: vec4<f32>) -> vec2<f32> {
  if (st.x <= H_DRY) {
    return vec2<f32>(0.0);
  }
  return vec2<f32>(st.y / st.x, st.z / st.x);
}

fn minmod(a: f32, b: f32) -> f32 {
  if (a * b <= 0.0) {
    return 0.0;
  }
  return select(-1.0, 1.0, a > 0.0) * min(abs(a), abs(b));
}

// Second-order minmod MUSCL slopes [dh, deta, du, dv] along X (zero at boundary cells).
fn compute_x_slope(ix: u32, iy: u32, w: u32) -> vec4<f32> {
  if (ix == 0u || ix + 1u >= w) {
    return vec4<f32>(0.0);
  }
  let sm = textureLoad(state_in, vec2<i32>(i32(ix - 1u), i32(iy)), 0);
  let sc = textureLoad(state_in, vec2<i32>(i32(ix), i32(iy)), 0);
  let sp = textureLoad(state_in, vec2<i32>(i32(ix + 1u), i32(iy)), 0);
  let em = sm.w + sm.x;
  let ec = sc.w + sc.x;
  let ep = sp.w + sp.x;
  let se = minmod(ec - em, ep - ec);
  if (sc.x > H_DRY) {
    let vm = recover_vel(sm);
    let vc = recover_vel(sc);
    let vp = recover_vel(sp);
    return vec4<f32>(
      minmod(sc.x - sm.x, sp.x - sc.x),
      se,
      minmod(vc.x - vm.x, vp.x - vc.x),
      minmod(vc.y - vm.y, vp.y - vc.y),
    );
  }
  return vec4<f32>(0.0, se, 0.0, 0.0);
}

// Second-order minmod MUSCL slopes [dh, deta, du, dv] along Y (zero at boundary cells).
fn compute_y_slope(ix: u32, iy: u32, h: u32) -> vec4<f32> {
  if (iy == 0u || iy + 1u >= h) {
    return vec4<f32>(0.0);
  }
  let sm = textureLoad(state_in, vec2<i32>(i32(ix), i32(iy - 1u)), 0);
  let sc = textureLoad(state_in, vec2<i32>(i32(ix), i32(iy)), 0);
  let sp = textureLoad(state_in, vec2<i32>(i32(ix), i32(iy + 1u)), 0);
  let em = sm.w + sm.x;
  let ec = sc.w + sc.x;
  let ep = sp.w + sp.x;
  let se = minmod(ec - em, ep - ec);
  if (sc.x > H_DRY) {
    let vm = recover_vel(sm);
    let vc = recover_vel(sc);
    let vp = recover_vel(sp);
    return vec4<f32>(
      minmod(sc.x - sm.x, sp.x - sc.x),
      se,
      minmod(vc.x - vm.x, vp.x - vc.x),
      minmod(vc.y - vm.y, vp.y - vc.y),
    );
  }
  return vec4<f32>(0.0, se, 0.0, 0.0);
}

// Pass 1a: compute x-direction fluxes at every vertical interface ix in [0..W], iy in [0..H-1].
@compute @workgroup_size(16, 16, 1)
fn compute_flux_x(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = params.u0.x;
  let h = params.u0.y;
  let ix = gid.x;
  let iy = gid.y;
  if (ix > w || iy >= h) {
    return;
  }
  let fidx = iy * (w + 1u) + ix;
  let bmode = params.u0.z;

  if (ix == 0u) {
    let sr = textureLoad(state_in, vec2<i32>(0, i32(iy)), 0);
    if (bmode == 1u && params.f1.x > 0.0) {
      let h_in = params.f1.x;
      let u_in = params.f1.y / max(h_in, H_DRY);
      let vr = recover_vel(sr);
      let fl = hll_flux(h_in, u_in, 0.0, sr.x, vr.x, vr.y);
      flux_x[fidx] = vec4<f32>(fl, sr.w);
    } else {
      // Closed reflective wall: zero mass flux, reflective HLL wall momentum flux.
      let vr = recover_vel(sr);
      var fl = hll_flux(sr.x, -vr.x, vr.y, sr.x, vr.x, vr.y);
      fl.x = 0.0;
      flux_x[fidx] = vec4<f32>(fl, sr.w);
    }
    return;
  }

  if (ix == w) {
    let sl = textureLoad(state_in, vec2<i32>(i32(w - 1u), i32(iy)), 0);
    if (bmode == 1u) {
      // Zero-gradient transmissive outflow on east boundary.
      let vl = recover_vel(sl);
      let u_out = max(vl.x, 0.0);
      let fl = hll_flux(sl.x, u_out, vl.y, sl.x, u_out, vl.y);
      flux_x[fidx] = vec4<f32>(fl, sl.w);
    } else {
      let vl = recover_vel(sl);
      var fl = hll_flux(sl.x, vl.x, vl.y, sl.x, -vl.x, vl.y);
      fl.x = 0.0;
      flux_x[fidx] = vec4<f32>(fl, sl.w);
    }
    return;
  }

  let sl = textureLoad(state_in, vec2<i32>(i32(ix - 1u), i32(iy)), 0);
  let sr = textureLoad(state_in, vec2<i32>(i32(ix), i32(iy)), 0);
  let sxl = compute_x_slope(ix - 1u, iy, w);
  let sxr = compute_x_slope(ix, iy, w);
  let vl_c = recover_vel(sl);
  let vr_c = recover_vel(sr);
  let h_l = sl.x + 0.5 * sxl.x;
  let z_l = (sl.w + sl.x + 0.5 * sxl.y) - h_l;
  let u_l = vl_c.x + 0.5 * sxl.z;
  let v_l = vl_c.y + 0.5 * sxl.w;
  let h_r = sr.x - 0.5 * sxr.x;
  let z_r = (sr.w + sr.x - 0.5 * sxr.y) - h_r;
  let u_r = vr_c.x - 0.5 * sxr.z;
  let v_r = vr_c.y - 0.5 * sxr.w;
  let z_star = max(z_l, z_r);
  let hl_star = max(h_l + z_l - z_star, 0.0);
  let hr_star = max(h_r + z_r - z_star, 0.0);
  let fl = hll_flux(hl_star, u_l, v_l, hr_star, u_r, v_r);
  flux_x[fidx] = vec4<f32>(fl, z_star);
}

// Pass 1b: compute y-direction fluxes at every horizontal interface ix in [0..W-1], iy in [0..H].
@compute @workgroup_size(16, 16, 1)
fn compute_flux_y(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = params.u0.x;
  let h = params.u0.y;
  let ix = gid.x;
  let iy = gid.y;
  if (ix >= w || iy > h) {
    return;
  }
  let fidx = iy * w + ix;

  if (iy == 0u) {
    let st = textureLoad(state_in, vec2<i32>(i32(ix), 0), 0);
    let vt = recover_vel(st);
    var fl = hll_flux(st.x, -vt.y, vt.x, st.x, vt.y, vt.x);
    fl.x = 0.0;
    flux_y[fidx] = vec4<f32>(fl, st.w);
    return;
  }
  if (iy == h) {
    let sb = textureLoad(state_in, vec2<i32>(i32(ix), i32(h - 1u)), 0);
    let vb = recover_vel(sb);
    var fl = hll_flux(sb.x, vb.y, vb.x, sb.x, -vb.y, vb.x);
    fl.x = 0.0;
    flux_y[fidx] = vec4<f32>(fl, sb.w);
    return;
  }

  let sb = textureLoad(state_in, vec2<i32>(i32(ix), i32(iy - 1u)), 0);
  let st = textureLoad(state_in, vec2<i32>(i32(ix), i32(iy)), 0);
  let syb = compute_y_slope(ix, iy - 1u, h);
  let syt = compute_y_slope(ix, iy, h);
  let vb_c = recover_vel(sb);
  let vt_c = recover_vel(st);
  let h_b = sb.x + 0.5 * syb.x;
  let z_b = (sb.w + sb.x + 0.5 * syb.y) - h_b;
  let v_b = vb_c.y + 0.5 * syb.w;
  let u_b = vb_c.x + 0.5 * syb.z;
  let h_t = st.x - 0.5 * syt.x;
  let z_t = (st.w + st.x - 0.5 * syt.y) - h_t;
  let v_t = vt_c.y - 0.5 * syt.w;
  let u_t = vt_c.x - 0.5 * syt.z;
  let z_star = max(z_b, z_t);
  let hb_star = max(h_b + z_b - z_star, 0.0);
  let ht_star = max(h_t + z_t - z_star, 0.0);
  // Normal velocity along y is v (component .y), tangential is u (component .x).
  let fl = hll_flux(hb_star, v_b, u_b, ht_star, v_t, u_t);
  flux_y[fidx] = vec4<f32>(fl, z_star);
}

// Pass 2: conservative cell update with Audusse hydrostatic bed-slope correction
// and semi-implicit Manning bed friction.
@compute @workgroup_size(16, 16, 1)
fn update_cells(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = params.u0.x;
  let h_rows = params.u0.y;
  let ix = gid.x;
  let iy = gid.y;
  if (ix >= w || iy >= h_rows) {
    return;
  }

  let st = textureLoad(state_in, vec2<i32>(i32(ix), i32(iy)), 0);
  let h0 = st.x;
  let hu0 = st.y;
  let hv0 = st.z;
  let bed = st.w;

  let fx_w = flux_x[iy * (w + 1u) + ix];
  let fx_e = flux_x[iy * (w + 1u) + (ix + 1u)];
  let fy_s = flux_y[iy * w + ix];
  let fy_n = flux_y[(iy + 1u) * w + ix];

  // Second-order MUSCL interface states + Audusse hydrostatic bed-slope correction
  // and centered bed-slope source term (matching crates/simbiguity-rivers/src/{reconstruct,muscl}.rs).
  let sx = compute_x_slope(ix, iy, w);
  let sy = compute_y_slope(ix, iy, h_rows);
  let eta0 = bed + h0;

  let h_w = h0 - 0.5 * sx.x;
  let z_w = (eta0 - 0.5 * sx.y) - h_w;
  let h_e = h0 + 0.5 * sx.x;
  let z_e = (eta0 + 0.5 * sx.y) - h_e;
  let h_s = h0 - 0.5 * sy.x;
  let z_s = (eta0 - 0.5 * sy.y) - h_s;
  let h_n = h0 + 0.5 * sy.x;
  let z_n = (eta0 + 0.5 * sy.y) - h_n;

  let hw_star = max(h_w + z_w - fx_w.w, 0.0);
  let he_star = max(h_e + z_e - fx_e.w, 0.0);
  let hs_star = max(h_s + z_s - fy_s.w, 0.0);
  let hn_star = max(h_n + z_n - fy_n.w, 0.0);

  let bed_w = 0.5 * GRAVITY * (h_w * h_w - hw_star * hw_star);
  let bed_e = 0.5 * GRAVITY * (h_e * h_e - he_star * he_star);
  let bed_s = 0.5 * GRAVITY * (h_s * h_s - hs_star * hs_star);
  let bed_n = 0.5 * GRAVITY * (h_n * h_n - hn_star * hn_star);

  let src_x = select(0.0, -0.5 * GRAVITY * (h_w + h_e) * (z_e - z_w), h0 > H_DRY);
  let src_y = select(0.0, -0.5 * GRAVITY * (h_s + h_n) * (z_n - z_s), h0 > H_DRY);

  let dt = params.f0.x;
  let inv_dx = dt / params.f0.y;
  let rain = params.f0.w;

  var h_new = h0 - inv_dx * ((fx_e.x - fx_w.x) + (fy_n.x - fy_s.x)) + dt * rain;
  var hu_new = hu0 - inv_dx * (((fx_e.y + bed_e) - (fx_w.y + bed_w)) + (fy_n.z - fy_s.z) - src_x);
  var hv_new = hv0 - inv_dx * ((fx_e.z - fx_w.z) + ((fy_n.y + bed_n) - (fy_s.y + bed_s)) - src_y);

  // Sanitize tiny negative round-off without clipping positive tiny mass.
  if (h_new <= 0.0) {
    h_new = 0.0;
    hu_new = 0.0;
    hv_new = 0.0;
  } else if (h_new <= H_DRY) {
    hu_new = 0.0;
    hv_new = 0.0;
  } else {
    // Semi-implicit Manning bed friction: hu / (1 + dt * g * n^2 * |q| / h^(7/3))
    let n_man = params.f0.z;
    if (n_man > 0.0 && dt > 0.0) {
      let q = sqrt(hu_new * hu_new + hv_new * hv_new);
      if (q > 0.0) {
        let h73 = pow(h_new, 7.0 / 3.0);
        let factor = 1.0 / (1.0 + dt * GRAVITY * n_man * n_man * q / max(h73, 1e-12));
        hu_new = hu_new * factor;
        hv_new = hv_new * factor;
      }
    }
  }

  textureStore(state_out, vec2<i32>(i32(ix), i32(iy)), vec4<f32>(h_new, hu_new, hv_new, bed));
}

// Pass 3: pack depth / Froude / canyon water surface into RGBA8 texture directly on GPU.
@compute @workgroup_size(16, 16, 1)
fn render_water_texture(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = params.u0.x;
  let h_rows = params.u0.y;
  if (gid.x >= w || gid.y >= h_rows) {
    return;
  }
  let st = textureLoad(state_in, vec2<i32>(i32(gid.x), i32(gid.y)), 0);
  let depth = st.x;
  let vel = recover_vel(st);
  let speed = length(vel);
  let c = wave_celerity(depth);
  let froude = select(0.0, speed / c, c > 1e-4);

  let overlay_froude = params.u0.w == 1u;
  var col = vec3<f32>(0.08, 0.25, 0.36);

  if (depth <= 0.004) {
    // Dry canyon bed tinted by elevation.
    let bed_range = max(params.f1.z - params.f1.w, 1.0);
    let elev_t = clamp((st.w - params.f1.w) / bed_range, 0.0, 1.0);
    col = mix(vec3<f32>(0.44, 0.38, 0.30), vec3<f32>(0.62, 0.56, 0.48), elev_t);
  } else if (overlay_froude) {
    // Subcritical blue -> critical gold -> supercritical crimson.
    let t1 = clamp(froude, 0.0, 1.0);
    let t2 = clamp((froude - 1.0) / 1.5, 0.0, 1.0);
    let sub = mix(vec3<f32>(0.10, 0.38, 0.72), vec3<f32>(0.94, 0.78, 0.20), t1);
    col = mix(sub, vec3<f32>(0.88, 0.18, 0.14), t2);
  } else {
    // Beer-Lambert depth absorption + hydraulic-jump / bore whitewater foam.
    let deep = 1.0 - exp(-depth * 0.85);
    let shallow_col = vec3<f32>(0.18, 0.58, 0.64);
    let deep_col = vec3<f32>(0.03, 0.16, 0.30);
    let foam = clamp((froude - 0.85) * 0.65 + (speed - 2.4) * 0.12, 0.0, 0.85);
    col = mix(mix(shallow_col, deep_col, deep), vec3<f32>(0.92, 0.96, 0.99), foam);
  }

  let alpha = clamp(depth * 24.0, 0.0, 1.0);
  textureStore(color_out, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(col, alpha));
}
