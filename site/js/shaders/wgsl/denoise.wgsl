// denoise.wgsl — SVGF-style spatiotemporal denoiser for live WebGPU ReSTIR GI
// diffuse bounce light and ray-traced glossy reflections.
//
// Two compute entry points (core WebGPU 1.0, zero storage buffers, <= 12
// textures, <= 3 storage textures); bilateral upsampling lives in
// `denoise_upsample.wgsl`:
//   1. `denoise_temporal` — velocity-buffer reprojection, depth/normal
//      disocclusion rejection, temporal accumulation with luminance moments
//      (E[Y], E[Y^2]), 3x3 spatial variance fallback for fresh pixels,
//      still-frame amortised carry-forward, and rapid light-change adaptation.
//   2. `denoise_atrous` — variance-guided edge-stopping à-trous wavelet filter
//      preserving geometric creases, normal edges, and sharp mirror reflections
//      while converging smoothly on still frames.

struct DenoiseParams {
  dims: vec4<u32>,       // w, h, frame_idx, flags (bit0=has_vel, bit1=lights_changed, bit2=atrous_step_1, bit3=sss, bit4=standalone, bit5=still_settled, bits6-7=amort_mode, bits8-9=amort_phase, bit10=geom_changed, bit11=walking_mode)
  step_cfg: vec4<f32>,   // step_size_px, alpha_min, phi_color, phi_normal
  depth_cfg: vec4<f32>,  // phi_depth, max_history, indirect_cap, spec_phi_color
  eye_pad: vec4<f32>,    // eye.xyz, bitcast<f32>(packed_prev_gi_dims)
  inv_vp: mat4x4<f32>,
  prev_vp: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> dn: DenoiseParams;

// Temporal pass inputs (shared with à-trous pass where overlapping).
@group(1) @binding(0) var t_raw_diff: texture_2d<f32>;
@group(1) @binding(1) var t_raw_spec: texture_2d<f32>;
@group(1) @binding(2) var t_hist_diff: texture_2d<f32>;
@group(1) @binding(3) var t_hist_spec: texture_2d<f32>;
@group(1) @binding(4) var t_hist_moments: texture_2d<f32>;
@group(1) @binding(5) var t_gbuf: texture_2d<f32>;
@group(1) @binding(6) var t_prev_gbuf: texture_2d<f32>;
@group(1) @binding(7) var t_velocity: texture_2d<f32>;
@group(1) @binding(8) var t_surface: texture_2d<f32>;
@group(1) @binding(9) var out_diff: texture_storage_2d<rgba16float, write>;
@group(1) @binding(10) var out_spec: texture_storage_2d<rgba16float, write>;
@group(1) @binding(11) var out_moments: texture_storage_2d<rgba16float, write>;

fn luma(c: vec3<f32>) -> f32 {
  return max(dot(max(c, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
}

fn is_amortise_pixel_active(px: u32, py: u32, mode: u32, phase: u32) -> bool {
  if (mode == 1u) {
    return ((px + py + phase) & 1u) == 0u;
  }
  if (mode == 2u) {
    let ox = select(0u, 1u, phase == 1u || phase == 2u);
    let oy = select(0u, 1u, phase == 1u || phase == 3u);
    return (px & 1u) == ox && (py & 1u) == oy;
  }
  return true;
}

fn world_pos_from_gbuf(uv: vec2<f32>, lin_z: f32) -> vec3<f32> {
  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  let near_w = dn.inv_vp * vec4<f32>(ndc, -1.0, 1.0);
  let far_w = dn.inv_vp * vec4<f32>(ndc, 1.0, 1.0);
  let dir = normalize(far_w.xyz / far_w.w - near_w.xyz / near_w.w);
  return dn.eye_pad.xyz + dir * lin_z;
}

// ============================================================================
// ENTRY POINT 1: SVGF Temporal Accumulation + Variance Moments
// ============================================================================

@compute @workgroup_size(8, 8, 1)
fn denoise_temporal(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = dn.dims.x;
  let h = dn.dims.y;
  if (gid.x >= w || gid.y >= h) { return; }
  let p = vec2<i32>(gid.xy);
  let max_p = vec2<i32>(i32(w) - 1, i32(h) - 1);

  let amort_mode = (dn.dims.w >> 6u) & 3u;
  let amort_phase = (dn.dims.w >> 8u) & 3u;
  if (amort_mode != 0u && dn.dims.z > 0u && !is_amortise_pixel_active(gid.x, gid.y, amort_mode, amort_phase)) {
    // Still-frame amortised pixel not traced on this frame: preserve accumulated
    // history and variance unchanged so unbiased convergence continues cleanly.
    textureStore(out_diff, p, textureLoad(t_hist_diff, p, 0));
    textureStore(out_spec, p, textureLoad(t_hist_spec, p, 0));
    textureStore(out_moments, p, textureLoad(t_hist_moments, p, 0));
    return;
  }

  let gb = textureLoad(t_gbuf, p, 0);
  var cur_diff = max(textureLoad(t_raw_diff, p, 0).rgb, vec3<f32>(0.0));
  var cur_spec = max(textureLoad(t_raw_spec, p, 0).rgb, vec3<f32>(0.0));

  if (gb.w >= 9e3) {
    textureStore(out_diff, p, vec4<f32>(0.0));
    textureStore(out_spec, p, vec4<f32>(0.0));
    textureStore(out_moments, p, vec4<f32>(0.0, 0.0, 0.0, 1e4));
    return;
  }

  let uv = (vec2<f32>(f32(gid.x), f32(gid.y)) + 0.5) / vec2<f32>(f32(w), f32(h));
  let cur_n = normalize(gb.xyz + vec3<f32>(1e-7));
  let cur_z = gb.w;
  let cur_world = world_pos_from_gbuf(uv, cur_z);

  // Compute reprojected previous UV from camera prev_vp + TAA moving-node velocity buffer.
  let prev_clip = dn.prev_vp * vec4<f32>(cur_world, 1.0);
  var prev_uv = vec2<f32>(-1.0);
  if (prev_clip.w > 1e-5) {
    let p_ndc = prev_clip.xy / prev_clip.w;
    prev_uv = vec2<f32>(p_ndc.x * 0.5 + 0.5, 0.5 - p_ndc.y * 0.5);
  }
  var moving_px = false;
  if ((dn.dims.w & 1u) != 0u) {
    let v_dim = textureDimensions(t_velocity);
    let vc = clamp(vec2<i32>(floor(uv * vec2<f32>(v_dim))), vec2<i32>(0), vec2<i32>(v_dim) - vec2<i32>(1));
    let vel = textureLoad(t_velocity, vc, 0).rg;
    let cam_vel = uv - prev_uv;
    let dv = vel - cam_vel;
    if (dot(dv, dv) > 1e-7) {
      prev_uv = uv - vel;
      moving_px = true;
    }
  }

  let frame_idx = dn.dims.z;
  let lights_changed = (dn.dims.w & 2u) != 0u;
  let geom_changed = (dn.dims.w & 1024u) != 0u;

  var hist_diff = vec3<f32>(0.0);
  var hist_spec = vec3<f32>(0.0);
  var hist_m = vec2<f32>(0.0);
  var hist_len = 0.0;
  var valid_w = 0.0;

  let prev_packed = bitcast<u32>(dn.eye_pad.w);
  let prev_w = select(w, prev_packed & 0xFFFFu, (prev_packed & 0xFFFFu) > 0u);
  let prev_h = select(h, prev_packed >> 16u, (prev_packed >> 16u) > 0u);
  let max_prev = vec2<i32>(i32(prev_w) - 1, i32(prev_h) - 1);

  if (frame_idx > 0u && prev_uv.x >= 0.0 && prev_uv.y >= 0.0 && prev_uv.x < 1.0 && prev_uv.y < 1.0) {
    let fpos = prev_uv * vec2<f32>(f32(prev_w), f32(prev_h)) - 0.5;
    let base = vec2<i32>(floor(fpos));
    let frac = clamp(fpos - vec2<f32>(base), vec2<f32>(0.0), vec2<f32>(1.0));
    let bw = array<f32, 4>(
      (1.0 - frac.x) * (1.0 - frac.y),
      frac.x * (1.0 - frac.y),
      (1.0 - frac.x) * frac.y,
      frac.x * frac.y,
    );
    let offs = array<vec2<i32>, 4>(
      vec2<i32>(0, 0), vec2<i32>(1, 0), vec2<i32>(0, 1), vec2<i32>(1, 1),
    );
    for (var k = 0u; k < 4u; k += 1u) {
      let q = base + offs[k];
      if (q.x < 0 || q.y < 0 || q.x > max_prev.x || q.y > max_prev.y) { continue; }
      let pgb = textureLoad(t_prev_gbuf, q, 0);
      if (pgb.w >= 9e3) { continue; }
      let pn = normalize(pgb.xyz + vec3<f32>(1e-7));
      let n_ok = dot(cur_n, pn) > 0.86;
      let z_rel = abs(cur_z - pgb.w) / max(max(cur_z, pgb.w), 0.15);
      let z_ok = z_rel < 0.08;
      if (n_ok && z_ok) {
        let wt = bw[k];
        let pm = textureLoad(t_hist_moments, q, 0);
        hist_diff += textureLoad(t_hist_diff, q, 0).rgb * wt;
        hist_spec += textureLoad(t_hist_spec, q, 0).rgb * wt;
        hist_m += pm.xy * wt;
        hist_len += pm.z * wt;
        valid_w += wt;
      }
    }
  }

  let alpha_min = clamp(dn.step_cfg.y, 0.01, 1.0);
  let max_hist = max(dn.depth_cfg.y, 1.0);
  let cap = dn.depth_cfg.z;

  var out_d = cur_diff;
  var out_s = cur_spec;
  var cur_l = luma(cur_diff);
  var out_m = vec2<f32>(cur_l, cur_l * cur_l);
  var new_len = 1.0;

  if (valid_w > 1e-4) {
    let inv_w = 1.0 / valid_w;
    hist_diff *= inv_w;
    hist_spec *= inv_w;
    hist_m *= inv_w;
    hist_len *= inv_w;

    // Clamp outlier firefly spikes against the running reservoir luminance mean
    // while walking/moving so a single 1000x spike cannot poison history; leave
    // stationary still convergence unbiased.
    let walking_mode = (dn.dims.w & 2048u) != 0u;
    if (walking_mode && !lights_changed && hist_len >= 2.0) {
      let diff_bound = min(max(hist_m.x * 4.0, 0.05), cap);
      if (cur_l > diff_bound && cur_l > 1e-9) {
        cur_diff *= diff_bound / cur_l;
        cur_l = diff_bound;
      }
      let spec_mean = luma(hist_spec);
      let spec_l = luma(cur_spec);
      let spec_bound = min(max(spec_mean * 4.0, 0.15), cap);
      if (spec_l > spec_bound && spec_l > 1e-9) {
        cur_spec *= spec_bound / spec_l;
      }
    }
    let cur_m = vec2<f32>(cur_l, cur_l * cur_l);

    if (lights_changed) {
      // Drop accumulated history length so bounce light tracks a moving lamp within 2-4 frames.
      hist_len = min(hist_len, 1.5);
    } else if (geom_changed) {
      // Moderate history cap on geometry-only refits (e.g. swaying curtain) so bounce updates smoothly without static-wall flicker.
      hist_len = min(hist_len, 6.0);
    } else if (moving_px) {
      hist_len = min(hist_len, 4.0);
    }
    new_len = min(hist_len + 1.0, max_hist);
    let alpha = select(max(1.0 / new_len, alpha_min), max(1.0 / new_len, 0.35), lights_changed);

    out_d = mix(hist_diff, cur_diff, alpha);
    out_s = mix(hist_spec, cur_spec, alpha);
    out_m = mix(hist_m, cur_m, alpha);
  }

  // Variance estimate: use temporal moments once history >= 4, otherwise 3x3 spatial moments.
  var variance = max(out_m.y - out_m.x * out_m.x, 0.0);
  if (new_len < 4.0) {
    var m1 = 0.0;
    var m2 = 0.0;
    var w_sum = 0.0;
    for (var dy = -1; dy <= 1; dy += 1) {
      for (var dx = -1; dx <= 1; dx += 1) {
        let q = clamp(p + vec2<i32>(dx, dy), vec2<i32>(0), max_p);
        let qgb = textureLoad(t_gbuf, q, 0);
        if (qgb.w >= 9e3) { continue; }
        let wn = pow(max(dot(cur_n, normalize(qgb.xyz + vec3<f32>(1e-7))), 0.0), 32.0);
        let wz = exp(-abs(cur_z - qgb.w) / max(0.05 * cur_z, 0.02));
        let wt = wn * wz;
        let ql = luma(textureLoad(t_raw_diff, q, 0).rgb);
        m1 += ql * wt;
        m2 += (ql * ql) * wt;
        w_sum += wt;
      }
    }
    if (w_sum > 1e-4) {
      m1 /= w_sum;
      m2 /= w_sum;
      variance = max(m2 - m1 * m1, 0.0);
    }
  }

  out_d = min(max(out_d, vec3<f32>(0.0)), vec3<f32>(cap));
  out_s = min(max(out_s, vec3<f32>(0.0)), vec3<f32>(cap));
  let spec_var = max(luma(cur_spec - out_s) * luma(cur_spec - out_s), variance * 0.5);

  textureStore(out_diff, p, vec4<f32>(out_d, variance));
  textureStore(out_spec, p, vec4<f32>(out_s, spec_var));
  textureStore(out_moments, p, vec4<f32>(out_m.x, out_m.y, new_len, cur_z));
}

// ============================================================================
// ENTRY POINT 2: Variance-Guided Edge-Stopping À-Trous Wavelet Filter
// ============================================================================

fn filtered_variance_3x3(p: vec2<i32>, max_p: vec2<i32>, use_moments_var: bool) -> f32 {
  const K3 = array<f32, 3>(0.25, 0.5, 0.25);
  var sum = 0.0;
  for (var dy = -1; dy <= 1; dy += 1) {
    for (var dx = -1; dx <= 1; dx += 1) {
      let q = clamp(p + vec2<i32>(dx, dy), vec2<i32>(0), max_p);
      let k = K3[dx + 1] * K3[dy + 1];
      let v_buf = max(textureLoad(t_raw_diff, q, 0).a, 0.0);
      var v_eff = v_buf;
      if (use_moments_var) {
        let hm_q = textureLoad(t_hist_moments, q, 0);
        let v_mom = max(hm_q.y - hm_q.x * hm_q.x, 0.0);
        v_eff = max(v_buf, v_mom);
      }
      sum += v_eff * k;
    }
  }
  return sum;
}

@compute @workgroup_size(8, 8, 1)
fn denoise_atrous(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = dn.dims.x;
  let h = dn.dims.y;
  if (gid.x >= w || gid.y >= h) { return; }
  let p = vec2<i32>(gid.xy);
  let max_p = vec2<i32>(i32(w) - 1, i32(h) - 1);

  let center_d = textureLoad(t_raw_diff, p, 0);
  let center_s = textureLoad(t_raw_spec, p, 0);
  let gb = textureLoad(t_gbuf, p, 0);
  if (gb.w >= 9e3) {
    textureStore(out_diff, p, vec4<f32>(0.0));
    textureStore(out_spec, p, vec4<f32>(0.0));
    return;
  }

  let cur_n = normalize(gb.xyz + vec3<f32>(1e-7));
  let cur_z = gb.w;
  let step_px = max(i32(round(dn.step_cfg.x)), 1);
  let phi_c = max(dn.step_cfg.z, 0.2);
  let phi_n = max(dn.step_cfg.w, 16.0);
  let phi_z = max(dn.depth_cfg.x, 0.2);
  let phi_s = max(dn.depth_cfg.w, 0.2);

  let uv = (vec2<f32>(f32(gid.x), f32(gid.y)) + 0.5) / vec2<f32>(f32(w), f32(h));
  let s_dim = textureDimensions(t_surface);
  let s_coord = clamp(vec2<i32>(floor(uv * vec2<f32>(s_dim))), vec2<i32>(0), vec2<i32>(s_dim) - vec2<i32>(1));
  let raw_surf_a = textureLoad(t_surface, s_coord, 0).a;
  let rough = clamp(select(raw_surf_a, raw_surf_a / 0.45, (dn.dims.w & 8u) != 0u), 0.045, 1.0);

  // Keep tight edge-stopping SVGF (steps 1-2 px) active on converged still frames to
  // eliminate residual Monte Carlo variance while tapering wide steps (>= 4 px) so
  // fine bounce-light gradients remain bias-free.
  let hm = textureLoad(t_hist_moments, p, 0);
  let hist_len = max(hm.z, 1.0);
  let mom_mean = max(hm.x, 0.0);
  let mom_var = max(hm.y - mom_mean * mom_mean, 0.0);
  let conv_scale = clamp(sqrt(12.0 / hist_len), 0.35, 1.0);
  var still_relax = 1.0;
  if (step_px >= 4) {
    still_relax = clamp((20.0 - hist_len) / 12.0, 0.0, 1.0);
  } else if (step_px >= 2) {
    still_relax = mix(1.0, 0.25, clamp((hist_len - 12.0) / 12.0, 0.0, 1.0));
  }

  let walking_mode = (dn.dims.w & 2048u) != 0u;
  let center_l = luma(center_d.rgb);
  let center_sl = luma(center_s.rgb);
  let filt_var = max(
    filtered_variance_3x3(p, max_p, walking_mode),
    select(0.0, mom_var, walking_mode),
  );
  // While walking, anchor outlier spikes above 3x the running mean to the mean so
  // clean neighbors suppress fireflies; leave stationary still convergence unbiased.
  let is_firefly_center = walking_mode && hist_len >= 2.0 && mom_mean > 1e-4 && center_l > mom_mean * 3.0;
  let ref_l = select(center_l, mom_mean * 1.5, is_firefly_center);
  let d_floor = 0.05 * ref_l + 1e-3;
  let s_floor = 0.04 * center_sl + 1e-3;
  let sigma_l = phi_c * conv_scale * sqrt(max(filt_var, 0.0) + d_floor * d_floor) + 1e-4;
  let sigma_sl = phi_s * conv_scale * sqrt(max(center_s.a, 0.0) + s_floor * s_floor) + 1e-4;

  // Approximate local depth gradient for slope-aware depth stopping.
  let zr = textureLoad(t_gbuf, clamp(p + vec2<i32>(1, 0), vec2<i32>(0), max_p), 0).w;
  let zl = textureLoad(t_gbuf, clamp(p - vec2<i32>(1, 0), vec2<i32>(0), max_p), 0).w;
  let zd = textureLoad(t_gbuf, clamp(p + vec2<i32>(0, 1), vec2<i32>(0), max_p), 0).w;
  let zu = textureLoad(t_gbuf, clamp(p - vec2<i32>(0, 1), vec2<i32>(0), max_p), 0).w;
  let grad_z = vec2<f32>(
    min(abs(zr - cur_z), abs(cur_z - zl)),
    min(abs(zd - cur_z), abs(cur_z - zu)),
  );

  // Skip wide specular blur on near-mirror surfaces so floor/metal reflections stay sharp.
  let blur_spec = rough > 0.09 && (rough > 0.20 || step_px <= 2);

  // 3x3 B-spline à-trous kernel [1/4, 1/2, 1/4] with proper 0.25 center weight.
  const K = array<f32, 3>(0.25, 0.5, 0.25);
  let c_w = K[1] * K[1];
  var sum_d = center_d.rgb * c_w;
  var sum_dv = center_d.a * (c_w * c_w);
  var w_d = c_w;

  var sum_s = center_s.rgb * c_w;
  var sum_sv = center_s.a * (c_w * c_w);
  var w_s = c_w;

  for (var dy = -1; dy <= 1; dy += 1) {
    for (var dx = -1; dx <= 1; dx += 1) {
      if (dx == 0 && dy == 0) { continue; }
      let q = p + vec2<i32>(dx * step_px, dy * step_px);
      if (q.x < 0 || q.y < 0 || q.x > max_p.x || q.y > max_p.y) { continue; }
      let qgb = textureLoad(t_gbuf, q, 0);
      if (qgb.w >= 9e3) { continue; }

      let qn = normalize(qgb.xyz + vec3<f32>(1e-7));
      let wn = pow(max(dot(cur_n, qn), 0.0), phi_n);
      let z_tol = phi_z * (abs(grad_z.x * f32(dx * step_px)) + abs(grad_z.y * f32(dy * step_px))) + max(0.02 * cur_z, 0.01);
      let wz = exp(-abs(cur_z - qgb.w) / z_tol);
      let k_w = K[dx + 1] * K[dy + 1] * wn * wz;
      if (k_w <= 1e-6) { continue; }

      let qd = textureLoad(t_raw_diff, q, 0);
      let wl = exp(-abs(ref_l - luma(qd.rgb)) / sigma_l);
      let wd = k_w * wl * still_relax;
      sum_d += qd.rgb * wd;
      sum_dv += qd.a * (wd * wd);
      w_d += wd;

      if (blur_spec) {
        let qs = textureLoad(t_raw_spec, q, 0);
        let wsl = exp(-abs(center_sl - luma(qs.rgb)) / sigma_sl);
        let ws = k_w * wsl * clamp(rough * 2.5, 0.0, 1.0) * still_relax;
        sum_s += qs.rgb * ws;
        sum_sv += qs.a * (ws * ws);
        w_s += ws;
      }
    }
  }

  let inv_wd = 1.0 / max(w_d, 1e-6);
  let inv_ws = 1.0 / max(w_s, 1e-6);
  textureStore(out_diff, p, vec4<f32>(sum_d * inv_wd, sum_dv * (inv_wd * inv_wd)));
  textureStore(out_spec, p, vec4<f32>(sum_s * inv_ws, sum_sv * (inv_ws * inv_ws)));
}
