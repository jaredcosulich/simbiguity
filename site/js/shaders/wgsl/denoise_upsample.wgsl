// denoise_upsample.wgsl — Depth- and normal-guided 2x2 joint-bilateral GI
// upsample from scaled (e.g. half-resolution) denoised diffuse + specular GI
// to full shading resolution without light bleeding across depth/normal edges.
//
// Core WebGPU 1.0 (zero storage buffers, 4 sampled textures, 2 storage textures):
//   t_raw_diff / t_raw_spec = low-res denoised GI
//   t_hist_diff = full-res raster depth (unfilterable-float, textureLoad only)
//   t_gbuf = low-res world normal + linear depth

struct DenoiseParams {
  dims: vec4<u32>,       // full_w, full_h, frame_idx, flags (bit4=standalone)
  step_cfg: vec4<f32>,   // active_gi_w, active_gi_h, phi_color, phi_normal
  depth_cfg: vec4<f32>,  // phi_depth, max_history, indirect_cap, spec_phi_color
  eye_pad: vec4<f32>,    // eye.xyz, 0
  inv_vp: mat4x4<f32>,
  prev_vp: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> dn: DenoiseParams;

@group(1) @binding(0) var t_raw_diff: texture_2d<f32>;
@group(1) @binding(1) var t_raw_spec: texture_2d<f32>;
@group(1) @binding(2) var t_hist_diff: texture_2d<f32>;
@group(1) @binding(5) var t_gbuf: texture_2d<f32>;
@group(1) @binding(9) var out_diff: texture_storage_2d<rgba16float, write>;
@group(1) @binding(10) var out_spec: texture_storage_2d<rgba16float, write>;

fn safe_normalize_dn(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
  let l2 = dot(v, v);
  if (l2 <= 1e-20) { return fallback; }
  return v / sqrt(l2);
}

fn reconstruct_depth_normal(
  d_coord: vec2<i32>,
  d_dim: vec2<u32>,
  max_d: vec2<i32>,
  raster_depth: f32,
  p_raster: vec3<f32>,
  ray_dir: vec3<f32>,
) -> vec3<f32> {
  let dc_r = min(d_coord + vec2<i32>(1, 0), max_d);
  let dc_l = max(d_coord - vec2<i32>(1, 0), vec2<i32>(0));
  let dc_d = min(d_coord + vec2<i32>(0, 1), max_d);
  let dc_u = max(d_coord - vec2<i32>(0, 1), vec2<i32>(0));
  let dr_z = textureLoad(t_hist_diff, dc_r, 0).r;
  let dl_z = textureLoad(t_hist_diff, dc_l, 0).r;
  let dd_z = textureLoad(t_hist_diff, dc_d, 0).r;
  let du_z = textureLoad(t_hist_diff, dc_u, 0).r;
  let dl_diff = select(abs(dl_z - raster_depth), 1e9, d_coord.x == 0);
  let dr_diff = select(abs(dr_z - raster_depth), 1e9, d_coord.x == max_d.x);
  let du_diff = select(abs(du_z - raster_depth), 1e9, d_coord.y == 0);
  let dd_diff = select(abs(dd_z - raster_depth), 1e9, d_coord.y == max_d.y);
  let use_l = dl_diff < dr_diff;
  let use_u = du_diff < dd_diff;
  let cx = select(dc_r, dc_l, use_l);
  let cy = select(dc_d, dc_u, use_u);
  let zx = select(dr_z, dl_z, use_l);
  let zy = select(dd_z, du_z, use_u);
  let uv_x = (vec2<f32>(cx) + 0.5) / vec2<f32>(d_dim);
  let uv_y = (vec2<f32>(cy) + 0.5) / vec2<f32>(d_dim);
  let px_w = dn.inv_vp * vec4<f32>(uv_x.x * 2.0 - 1.0, 1.0 - uv_x.y * 2.0, zx * 2.0 - 1.0, 1.0);
  let py_w = dn.inv_vp * vec4<f32>(uv_y.x * 2.0 - 1.0, 1.0 - uv_y.y * 2.0, zy * 2.0 - 1.0, 1.0);
  let dx_v = select(px_w.xyz / px_w.w - p_raster, p_raster - px_w.xyz / px_w.w, use_l);
  let dy_v = select(p_raster - py_w.xyz / py_w.w, py_w.xyz / py_w.w - p_raster, use_u);
  var cur_n = safe_normalize_dn(cross(dx_v, dy_v), -ray_dir);
  if (dot(cur_n, -ray_dir) < 0.0) { cur_n = -cur_n; }
  return cur_n;
}

@compute @workgroup_size(8, 8, 1)
fn denoise_upsample(@builtin(global_invocation_id) gid: vec3<u32>) {
  let full_w = dn.dims.x;
  let full_h = dn.dims.y;
  if (gid.x >= full_w || gid.y >= full_h) { return; }
  let p = vec2<i32>(gid.xy);
  let uv = (vec2<f32>(f32(gid.x), f32(gid.y)) + 0.5) / vec2<f32>(f32(full_w), f32(full_h));

  let tex_dim = textureDimensions(t_raw_diff);
  let active_dim = vec2<u32>(
    select(tex_dim.x, u32(round(dn.step_cfg.x)), dn.step_cfg.x > 0.5),
    select(tex_dim.y, u32(round(dn.step_cfg.y)), dn.step_cfg.y > 0.5),
  );
  let gi_dim = min(active_dim, tex_dim);
  let max_gi = vec2<i32>(gi_dim) - vec2<i32>(1);
  let standalone = (dn.dims.w & 16u) != 0u;

  let fpos = uv * vec2<f32>(gi_dim) - 0.5;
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

  if (standalone) {
    var sum_d = vec3<f32>(0.0);
    var sum_s = vec3<f32>(0.0);
    var w_sum = 0.0;
    for (var k = 0u; k < 4u; k += 1u) {
      let q = clamp(base + offs[k], vec2<i32>(0), max_gi);
      let qgb = textureLoad(t_gbuf, q, 0);
      if (qgb.w >= 9e3) { continue; }
      let wt = bw[k];
      sum_d += textureLoad(t_raw_diff, q, 0).rgb * wt;
      sum_s += textureLoad(t_raw_spec, q, 0).rgb * wt;
      w_sum += wt;
    }
    let inv = select(0.0, 1.0 / w_sum, w_sum > 1e-6);
    textureStore(out_diff, p, vec4<f32>(sum_d * inv, 0.0));
    textureStore(out_spec, p, vec4<f32>(sum_s * inv, 0.0));
    return;
  }

  let d_dim = textureDimensions(t_hist_diff);
  let max_d = vec2<i32>(d_dim) - vec2<i32>(1);
  let d_coord = clamp(vec2<i32>(floor(uv * vec2<f32>(d_dim))), vec2<i32>(0), max_d);
  let raster_depth = textureLoad(t_hist_diff, d_coord, 0).r;
  if (raster_depth >= 0.99999) {
    textureStore(out_diff, p, vec4<f32>(0.0));
    textureStore(out_spec, p, vec4<f32>(0.0));
    return;
  }

  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  let rw = dn.inv_vp * vec4<f32>(ndc, raster_depth * 2.0 - 1.0, 1.0);
  let p_raster = rw.xyz / rw.w;
  let eye = dn.eye_pad.xyz;
  let ray_dir = safe_normalize_dn(p_raster - eye, vec3<f32>(0.0, 0.0, -1.0));
  let cur_z = length(p_raster - eye);
  let cur_n = reconstruct_depth_normal(d_coord, d_dim, max_d, raster_depth, p_raster, ray_dir);

  var sum_d = vec3<f32>(0.0);
  var sum_s = vec3<f32>(0.0);
  var w_sum = 0.0;
  var fb_d = vec3<f32>(0.0);
  var fb_s = vec3<f32>(0.0);
  var fb_w = 0.0;
  var best_dz = 1e20;
  var best_d = vec3<f32>(0.0);
  var best_s = vec3<f32>(0.0);

  let plane_denom = max(0.03 * cur_z, 0.015);
  let z_denom = max(0.08 * cur_z, 0.03);
  for (var k = 0u; k < 4u; k += 1u) {
    let q = clamp(base + offs[k], vec2<i32>(0), max_gi);
    let qgb = textureLoad(t_gbuf, q, 0);
    if (qgb.w >= 9e3) { continue; }
    let qd = textureLoad(t_raw_diff, q, 0).rgb;
    let qs = textureLoad(t_raw_spec, q, 0).rgb;
    let qn = safe_normalize_dn(qgb.xyz, cur_n);
    let q_uv = (vec2<f32>(q) + 0.5) / vec2<f32>(gi_dim);
    let q_ndc = vec2<f32>(q_uv.x * 2.0 - 1.0, 1.0 - q_uv.y * 2.0);
    let q_far = dn.inv_vp * vec4<f32>(q_ndc, 1.0, 1.0);
    let q_dir = safe_normalize_dn(q_far.xyz / q_far.w - eye, ray_dir);
    let p_q = eye + q_dir * qgb.w;
    let plane_d = max(abs(dot(p_raster - p_q, qn)), abs(dot(p_raster - p_q, cur_n)));
    let dz = abs(cur_z - qgb.w);
    let metric = min(dz, plane_d * 2.0);
    if (metric < best_dz) {
      best_dz = metric;
      best_d = qd;
      best_s = qs;
    }
    let wz = max(exp(-plane_d / plane_denom), exp(-dz / z_denom));
    let wn = pow(max(dot(cur_n, qn), 0.0), 8.0);
    let wt = bw[k] * wz * wn;
    sum_d += qd * wt;
    sum_s += qs * wt;
    w_sum += wt;
    let w_z = bw[k] * wz;
    fb_d += qd * w_z;
    fb_s += qs * w_z;
    fb_w += w_z;
  }

  var final_d = best_d;
  var final_s = best_s;
  if (w_sum > 1e-4) {
    let inv = 1.0 / w_sum;
    final_d = sum_d * inv;
    final_s = sum_s * inv;
  } else if (fb_w > 1e-4) {
    let inv = 1.0 / fb_w;
    final_d = fb_d * inv;
    final_s = fb_s * inv;
  }

  let cap = dn.depth_cfg.z;
  final_d = min(max(final_d, vec3<f32>(0.0)), vec3<f32>(cap));
  final_s = min(max(final_s, vec3<f32>(0.0)), vec3<f32>(cap));
  textureStore(out_diff, p, vec4<f32>(final_d, 0.0));
  textureStore(out_spec, p, vec4<f32>(final_s, 0.0));
}
