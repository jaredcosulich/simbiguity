// caustic_photons.wgsl — Deterministic light-space sun caustic photon tracer
// matching `crates/simbiguity-render/src/trace/caustic_map.rs`.
//
// Traces against the packed WGPT triangle BVH already uploaded for ReSTIR GI
// and WebGPU Photo Mode using fixed-point `u32` atomic accumulation
// (`ACCUM_SCALE = 65536`) so GPU thread order never changes a bit.
//
// Entry points:
//   - clear_caustics : zeros `accum_rgb` fixed-point accumulator buffer
//   - trace_photons  : emits 1 photon per texel per pass, refracts through up to
//                      8 dielectric interfaces with exact Fresnel + Beer-Lambert
//                      + optional Cauchy RGB dispersion, bilinearly splats onto
//                      the first opaque receiver hit
//   - resolve_ratio  : resolves `accum_rgb / (ACCUM_SCALE * pass_count)` into an
//                      `rgba16float` light-space transmittance-ratio texture

const EPSILON: f32 = 1e-4;
const MAX_DISTANCE: f32 = 1e6;
const ACCUM_SCALE: f32 = 65536.0;
const ACCUM_SCALE_U: u32 = 65536u;
const MAX_INTERFACES: u32 = 8u;
const FRAUNHOFER_D_UM: f32 = 0.5893;
const DISP_R_NM: f32 = 628.0;
const DISP_G_NM: f32 = 550.0;
const DISP_B_NM: f32 = 459.0;

struct CausticParams {
  // u0: (texels, pass_index, total_passes_accum, seed)
  u0: vec4<u32>,
  // u1: (tri_count, bvh_node_count, jitter_flag, 0)
  u1: vec4<u32>,
  // Exact Uniform::CausticMap matrix:
  //   col 0 = (u_axis / span_u, -u_min / span_u)
  //   col 1 = (v_axis / span_v, -v_min / span_v)
  //   col 2 = (sun_dir.xyz, w_emit)
  //   col 3 = (active_mode, texels, span_u, span_v)
  frame_mat: mat4x4<f32>,
};

struct BvhNode {
  bmin: vec3<f32>,
  left_or_start: u32,
  bmax: vec3<f32>,
  right_or_count: u32,
};

struct Triangle {
  p0_mat: vec4<f32>,
  e1_flg: vec4<f32>,
  e2_idx: vec4<f32>,
  n0: vec4<f32>,
  n1: vec4<f32>,
  n2: vec4<f32>,
  face_n: vec4<f32>,
};

struct Material {
  v0: vec4<f32>, // kind, roughness, metallic, ior
  v1: vec4<f32>, // color.rgb, clearcoat
  v2: vec4<f32>, // emission.rgb, clearcoat_roughness
  v3: vec4<f32>, // sheen_color.rgb, sheen_roughness
  v4: vec4<f32>, // sigma_a.rgb, dispersion
  v5: vec4<f32>, // sigma_s.rgb, sss_g
  v6: vec4<f32>, // anisotropy, aniso_rot, multiscatter, casts_shadow
  v7: vec4<f32>, // fresnel_lut_idx, alpha_cutoff, 0, 0
};

@group(0) @binding(0) var<uniform> params: CausticParams;
@group(0) @binding(1) var<storage, read> bvh_nodes: array<BvhNode>;
@group(0) @binding(2) var<storage, read> triangles: array<Triangle>;
@group(0) @binding(3) var<storage, read> materials: array<Material>;
@group(0) @binding(4) var<storage, read_write> accum_rgb: array<atomic<u32>>;
@group(0) @binding(5) var ratio_out: texture_storage_2d<rgba16float, write>;

// --- Deterministic 64-bit PCG + SplitMix64 pixel_seed_with (matches pathtrace.wgsl & CPU) ---

const U64_PCG_MUL = vec2<u32>(0x4C957F2Du, 0x5851F42Du);
const U64_PCG_INC = vec2<u32>(0x2972B7B7u, 0xB47C7397u);
const U64_SM_C1   = vec2<u32>(0x7F4A7C15u, 0x9E3779B9u);
const U64_SM_C2   = vec2<u32>(0x1CE4E5B9u, 0xBF58476Du);
const U64_SM_C3   = vec2<u32>(0x133111EBu, 0x94D049BBu);

fn u64_add(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
  let lo = a.x + b.x;
  let carry = select(0u, 1u, lo < a.x);
  return vec2<u32>(lo, a.y + b.y + carry);
}

fn u32_mul_hi(a: u32, b: u32) -> u32 {
  let a0 = a & 0xFFFFu;
  let a1 = a >> 16u;
  let b0 = b & 0xFFFFu;
  let b1 = b >> 16u;
  let p00 = a0 * b0;
  let p01 = a0 * b1;
  let p10 = a1 * b0;
  let p11 = a1 * b1;
  let mid = (p00 >> 16u) + (p01 & 0xFFFFu) + (p10 & 0xFFFFu);
  return p11 + (p01 >> 16u) + (p10 >> 16u) + (mid >> 16u);
}

fn u64_mul(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
  let lo = a.x * b.x;
  let hi = u32_mul_hi(a.x, b.x) + a.x * b.y + a.y * b.x;
  return vec2<u32>(lo, hi);
}

fn u64_shr(a: vec2<u32>, shift: u32) -> vec2<u32> {
  if (shift == 0u) { return a; }
  if (shift < 32u) {
    return vec2<u32>((a.x >> shift) | (a.y << (32u - shift)), a.y >> shift);
  }
  return vec2<u32>(a.y >> (shift - 32u), 0u);
}

fn rotr32(v: u32, r: u32) -> u32 {
  let s = r & 31u;
  if (s == 0u) { return v; }
  return (v >> s) | (v << (32u - s));
}

fn pcg_next_u32(state: ptr<function, vec2<u32>>) -> u32 {
  let old = *state;
  *state = u64_add(u64_mul(old, U64_PCG_MUL), U64_PCG_INC);
  let x = u64_shr(old, 18u) ^ old;
  let xorshifted = u64_shr(x, 27u).x;
  let rot = old.y >> 27u;
  return rotr32(xorshifted, rot);
}

fn pcg_seed(seed: vec2<u32>) -> vec2<u32> {
  var st = vec2<u32>(0u, 0u);
  let _d0 = pcg_next_u32(&st);
  st = u64_add(st, seed);
  let _d1 = pcg_next_u32(&st);
  return st;
}

fn pixel_seed_with(idx: u32, pass_idx: u32, seed: u32) -> vec2<u32> {
  var z = u64_mul(vec2<u32>(idx, 0u), U64_SM_C1);
  z = u64_add(z, u64_mul(vec2<u32>(pass_idx + 1u, 0u), U64_SM_C2));
  z = u64_add(z, u64_mul(vec2<u32>(seed, 0u), U64_SM_C3));
  z = u64_mul(z ^ u64_shr(z, 30u), U64_SM_C2);
  z = u64_mul(z ^ u64_shr(z, 27u), U64_SM_C3);
  let out = z ^ u64_shr(z, 31u);
  if (out.x == 0u && out.y == 0u) {
    return vec2<u32>(1u, 0u);
  }
  return out;
}

fn rand_f32(state: ptr<function, vec2<u32>>) -> f32 {
  let hi = pcg_next_u32(state);
  let _lo = pcg_next_u32(state);
  return f32(hi >> 8u) * (1.0 / 16777216.0);
}

// --- Ray / BVH intersection (copied from pathtrace.wgsl) ---

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
  let len2 = dot(v, v);
  if (len2 <= 1e-20) {
    return fallback;
  }
  return v / sqrt(len2);
}

fn safe_inv_dir(rd: vec3<f32>) -> vec3<f32> {
  let safe_rd = vec3<f32>(
    select(rd.x, 1e-20, abs(rd.x) < 1e-20),
    select(rd.y, 1e-20, abs(rd.y) < 1e-20),
    select(rd.z, 1e-20, abs(rd.z) < 1e-20),
  );
  return 1.0 / safe_rd;
}

fn slab_hit(bmin: vec3<f32>, bmax: vec3<f32>, ro: vec3<f32>, inv_d: vec3<f32>, max_t: f32) -> f32 {
  let t0 = (bmin - ro) * inv_d;
  let t1 = (bmax - ro) * inv_d;
  let tmin = min(t0, t1);
  let tmax = max(t0, t1);
  let t_near = max(max(tmin.x, tmin.y), max(tmin.z, 0.0));
  let t_far = min(min(tmax.x, tmax.y), min(tmax.z, max_t));
  return select(-1.0, t_near, t_near <= t_far);
}

struct TriHit {
  hit: bool,
  t: f32,
  u: f32,
  v: f32,
};

fn intersect_triangle_mt(ro: vec3<f32>, rd: vec3<f32>, tri: Triangle, min_t: f32, max_t: f32) -> TriHit {
  var out: TriHit;
  out.hit = false;
  let p0 = tri.p0_mat.xyz;
  let e1 = tri.e1_flg.xyz;
  let e2 = tri.e2_idx.xyz;
  let h = cross(rd, e2);
  let a = dot(e1, h);
  if (abs(a) < 1e-12) {
    return out;
  }
  let f = 1.0 / a;
  let s = ro - p0;
  let u = f * dot(s, h);
  if (u < 0.0 || u > 1.0) {
    return out;
  }
  let q = cross(s, e1);
  let v = f * dot(rd, q);
  if (v < 0.0 || u + v > 1.0) {
    return out;
  }
  let t = f * dot(e2, q);
  if (t > min_t && t < max_t) {
    out.hit = true;
    out.t = t;
    out.u = u;
    out.v = v;
  }
  return out;
}

fn triangle_alpha_passes(tri: Triangle, u: f32, v: f32) -> bool {
  let flags = bitcast<u32>(tri.e1_flg.w);
  if ((flags & 2u) == 0u) {
    return true;
  }
  let mat_idx = bitcast<u32>(tri.p0_mat.w);
  let cutoff = materials[mat_idx].v7.y;
  if (cutoff <= 0.0) {
    return true;
  }
  let iu = min(u32(floor(max(u, 0.0) * 4.0)), 3u);
  let iv = min(u32(floor(max(v, 0.0) * 4.0)), 3u - iu);
  let cell = (iu * (9u - iu)) / 2u + iv;
  let q = (flags >> (2u + cell * 3u)) & 7u;
  return (f32(q) / 7.0) >= cutoff;
}

struct Hit {
  hit: bool,
  t: f32,
  point: vec3<f32>,
  normal: vec3<f32>,
  geo_normal: vec3<f32>,
  front_face: bool,
  mat_idx: u32,
};

fn intersect_scene(ro: vec3<f32>, rd: vec3<f32>, min_t: f32, max_t_in: f32) -> Hit {
  var res: Hit;
  res.hit = false;
  res.t = max_t_in;
  if (params.u1.y == 0u) {
    return res;
  }
  let inv_d = safe_inv_dir(rd);
  var best_t = max_t_in;
  var best_tri = 0xFFFFFFFFu;
  var best_u = 0.0;
  var best_v = 0.0;

  let root = bvh_nodes[0u];
  let root_t = slab_hit(root.bmin, root.bmax, ro, inv_d, best_t);
  if (root_t < 0.0) {
    return res;
  }

  var stack_idx: array<u32, 64>;
  var stack_t: array<f32, 64>;
  stack_idx[0u] = 0u;
  stack_t[0u] = root_t;
  var sp: u32 = 1u;

  while (sp > 0u) {
    sp -= 1u;
    let idx = stack_idx[sp];
    if (stack_t[sp] > best_t) {
      continue;
    }
    let node = bvh_nodes[idx];
    let is_leaf = (node.right_or_count & 0x80000000u) != 0u;
    if (is_leaf) {
      let start = node.left_or_start;
      let count = node.right_or_count & 0x7FFFFFFFu;
      for (var i = 0u; i < count; i += 1u) {
        let ti = start + i;
        let tri = triangles[ti];
        let th = intersect_triangle_mt(ro, rd, tri, min_t, best_t);
        if (th.hit && triangle_alpha_passes(tri, th.u, th.v)) {
          best_t = th.t;
          best_tri = ti;
          best_u = th.u;
          best_v = th.v;
        }
      }
    } else {
      let left = node.left_or_start;
      let right = node.right_or_count;
      let ln = bvh_nodes[left];
      let rn = bvh_nodes[right];
      let lt = slab_hit(ln.bmin, ln.bmax, ro, inv_d, best_t);
      let rt = slab_hit(rn.bmin, rn.bmax, ro, inv_d, best_t);
      let l_ok = lt >= 0.0;
      let r_ok = rt >= 0.0;
      if (l_ok && r_ok) {
        if (sp + 2u <= 64u) {
          if (lt <= rt) {
            stack_idx[sp] = right;
            stack_t[sp] = rt;
            stack_idx[sp + 1u] = left;
            stack_t[sp + 1u] = lt;
          } else {
            stack_idx[sp] = left;
            stack_t[sp] = lt;
            stack_idx[sp + 1u] = right;
            stack_t[sp + 1u] = rt;
          }
          sp += 2u;
        }
      } else if (l_ok && sp < 64u) {
        stack_idx[sp] = left;
        stack_t[sp] = lt;
        sp += 1u;
      } else if (r_ok && sp < 64u) {
        stack_idx[sp] = right;
        stack_t[sp] = rt;
        sp += 1u;
      }
    }
  }

  if (best_tri == 0xFFFFFFFFu) {
    return res;
  }

  let tri = triangles[best_tri];
  let w = 1.0 - best_u - best_v;
  let face_n = tri.face_n.xyz;
  let front_face = dot(face_n, rd) < 0.0;
  let geo_normal = select(-face_n, face_n, front_face);
  var normal = safe_normalize(tri.n0.xyz * w + tri.n1.xyz * best_u + tri.n2.xyz * best_v, geo_normal);
  if (dot(normal, geo_normal) < 0.0) {
    normal = -normal;
  }

  res.hit = true;
  res.t = best_t;
  res.point = ro + rd * best_t;
  res.normal = normal;
  res.geo_normal = geo_normal;
  res.front_face = front_face;
  res.mat_idx = bitcast<u32>(tri.p0_mat.w);
  return res;
}

// --- Optics helpers ---

fn fresnel_dielectric_exact(cos_i_in: f32, eta_i: f32, eta_t: f32) -> f32 {
  if (eta_i <= 0.0 || eta_t <= 0.0) { return 1.0; }
  let ci = clamp(abs(cos_i_in), 0.0, 1.0);
  let sin_i = sqrt(max(1.0 - ci * ci, 0.0));
  let sin_t = (eta_i / eta_t) * sin_i;
  if (sin_t >= 1.0) { return 1.0; }
  let ct = sqrt(max(1.0 - sin_t * sin_t, 0.0));
  let r_par = (eta_t * ci - eta_i * ct) / (eta_t * ci + eta_i * ct);
  let r_perp = (eta_i * ci - eta_t * ct) / (eta_i * ci + eta_t * ct);
  return 0.5 * (r_par * r_par + r_perp * r_perp);
}

fn refract_vec(v: vec3<f32>, n: vec3<f32>, eta: f32) -> vec4<f32> {
  let cos_i = clamp(dot(n, v), 0.0, 1.0);
  let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
  if (sin2_t >= 1.0) {
    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
  }
  let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
  let t = safe_normalize(-v * eta + n * (eta * cos_i - cos_t), -n);
  return vec4<f32>(t, 1.0);
}

fn dispersed_ior(ior_d: f32, b_um2: f32, wavelength_nm: f32) -> f32 {
  if (b_um2 <= 0.0 || wavelength_nm <= 0.0) {
    return ior_d;
  }
  let lam_um = wavelength_nm * 1e-3;
  let inv_d2 = 1.0 / (FRAUNHOFER_D_UM * FRAUNHOFER_D_UM);
  let inv_l2 = 1.0 / (lam_um * lam_um);
  return max(1.0, ior_d + b_um2 * (inv_l2 - inv_d2));
}

fn atomic_splat_bilinear_ch(n: i32, u: f32, v: f32, energy: f32, ch: u32) {
  if (energy <= 0.0) {
    return;
  }
  let nf = f32(n);
  let fx = u * nf - 0.5;
  let fy = v * nf - 0.5;
  let ix0 = i32(floor(fx));
  let iy0 = i32(floor(fy));
  let fu = clamp(fx - f32(ix0), 0.0, 1.0);
  let fv = clamp(fy - f32(iy0), 0.0, 1.0);

  let total_q = u32(floor(energy * ACCUM_SCALE + 0.5));
  if (total_q == 0u) {
    return;
  }
  let tq = f32(total_q);
  let w00 = u32(floor(tq * (1.0 - fu) * (1.0 - fv) + 0.5));
  let w10 = u32(floor(tq * fu * (1.0 - fv) + 0.5));
  let w01 = u32(floor(tq * (1.0 - fu) * fv + 0.5));
  let sum3 = w00 + w10 + w01;
  let w11 = select(0u, total_q - sum3, total_q >= sum3);

  let max_i = n - 1;
  let x0 = u32(clamp(ix0, 0, max_i));
  let x1 = u32(clamp(ix0 + 1, 0, max_i));
  let y0 = u32(clamp(iy0, 0, max_i));
  let y1 = u32(clamp(iy0 + 1, 0, max_i));
  let un = u32(n);

  atomicAdd(&accum_rgb[(y0 * un + x0) * 3u + ch], w00);
  atomicAdd(&accum_rgb[(y0 * un + x1) * 3u + ch], w10);
  atomicAdd(&accum_rgb[(y1 * un + x0) * 3u + ch], w01);
  atomicAdd(&accum_rgb[(y1 * un + x1) * 3u + ch], w11);
}

fn trace_glass_single(
  ro_in: vec3<f32>,
  rd_in: vec3<f32>,
  wavelength_nm: f32,
  only_ch: i32,
  n: i32,
) {
  var ro = ro_in;
  var rd = rd_in;
  var weight = vec3<f32>(1.0, 1.0, 1.0);
  var in_medium = false;
  var med_sigma_a = vec3<f32>(0.0);

  for (var bounce = 0u; bounce <= MAX_INTERFACES; bounce += 1u) {
    let hit = intersect_scene(ro, rd, EPSILON, MAX_DISTANCE);
    if (!hit.hit) {
      return;
    }
    if (in_medium) {
      weight *= exp(-max(med_sigma_a, vec3<f32>(0.0)) * max(hit.t, 0.0));
    }
    let mat = materials[hit.mat_idx];
    let kind = u32(round(mat.v0.x));
    if (kind == 2u) {
      let ior = max(mat.v0.w, 1.0);
      let sigma_a = mat.v4.xyz;
      let disp = max(mat.v4.w, 0.0);
      let n_mat = select(ior, dispersed_ior(ior, disp, wavelength_nm), wavelength_nm > 0.0 && disp > 0.0);
      let eta_i = select(n_mat, 1.0, hit.front_face);
      let eta_t = select(1.0, n_mat, hit.front_face);
      let v_inc = -rd;
      let cos_i = clamp(dot(hit.normal, v_inc), 0.0, 1.0);
      let f = fresnel_dielectric_exact(cos_i, eta_i, eta_t);
      let tr = refract_vec(v_inc, hit.normal, eta_i / eta_t);
      if (tr.w > 0.5) {
        weight *= (1.0 - f);
        in_medium = hit.front_face;
        med_sigma_a = select(vec3<f32>(0.0), sigma_a, hit.front_face);
        ro = hit.point - hit.geo_normal * EPSILON;
        rd = tr.xyz;
      } else {
        let r_dir = safe_normalize(hit.normal * (2.0 * dot(hit.normal, v_inc)) - v_inc, hit.normal);
        ro = hit.point + hit.geo_normal * EPSILON;
        rd = r_dir;
      }
      continue;
    }

    // First opaque receiver hit: project into light-space UV and bilinearly splat.
    let uh = dot(hit.point, params.frame_mat[0].xyz) + params.frame_mat[0].w;
    let vh = dot(hit.point, params.frame_mat[1].xyz) + params.frame_mat[1].w;
    if (uh >= 0.0 && uh <= 1.0 && vh >= 0.0 && vh <= 1.0) {
      if (only_ch >= 0) {
        let ch = u32(only_ch);
        let e = select(select(weight.x, weight.y, ch == 1u), weight.z, ch == 2u);
        atomic_splat_bilinear_ch(n, uh, vh, e, ch);
      } else {
        atomic_splat_bilinear_ch(n, uh, vh, weight.x, 0u);
        atomic_splat_bilinear_ch(n, uh, vh, weight.y, 1u);
        atomic_splat_bilinear_ch(n, uh, vh, weight.z, 2u);
      }
    }
    return;
  }
}

@compute @workgroup_size(256, 1, 1)
fn clear_caustics(@builtin(global_invocation_id) gid: vec3<u32>) {
  let total = params.u0.x * params.u0.x * 3u;
  if (gid.x >= total) {
    return;
  }
  atomicStore(&accum_rgb[gid.x], 0u);
}

@compute @workgroup_size(8, 8, 1)
fn trace_photons(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n_u = params.u0.x;
  if (gid.x >= n_u || gid.y >= n_u) {
    return;
  }
  let n = i32(n_u);
  let inv_n = 1.0 / f32(n_u);
  let idx = gid.y * n_u + gid.x;

  var jx = 0.5;
  var jy = 0.5;
  if (params.u1.z != 0u) {
    var rng = pcg_seed(pixel_seed_with(idx, params.u0.y, params.u0.w));
    jx = rand_f32(&rng);
    jy = rand_f32(&rng);
  }
  let u = (f32(gid.x) + jx) * inv_n;
  let v = (f32(gid.y) + jy) * inv_n;

  let span_u = params.frame_mat[3].z;
  let span_v = params.frame_mat[3].w;
  let u_axis = params.frame_mat[0].xyz * span_u;
  let v_axis = params.frame_mat[1].xyz * span_v;
  let u_min = -params.frame_mat[0].w * span_u;
  let v_min = -params.frame_mat[1].w * span_v;
  let sun_dir = params.frame_mat[2].xyz;
  let w_emit = params.frame_mat[2].w;

  let ro = u_axis * (u_min + u * span_u) + v_axis * (v_min + v * span_v) + sun_dir * w_emit;
  let rd = -sun_dir;

  let first = intersect_scene(ro, rd, EPSILON, MAX_DISTANCE);
  var is_dielectric = false;
  var has_dispersion = false;
  if (first.hit) {
    let mat = materials[first.mat_idx];
    let kind = u32(round(mat.v0.x));
    if (kind == 2u) {
      is_dielectric = true;
      has_dispersion = mat.v4.w > 0.0;
    }
  }

  if (!is_dielectric) {
    let base = idx * 3u;
    atomicAdd(&accum_rgb[base + 0u], ACCUM_SCALE_U);
    atomicAdd(&accum_rgb[base + 1u], ACCUM_SCALE_U);
    atomicAdd(&accum_rgb[base + 2u], ACCUM_SCALE_U);
    return;
  }

  if (has_dispersion) {
    trace_glass_single(ro, rd, DISP_R_NM, 0, n);
    trace_glass_single(ro, rd, DISP_G_NM, 1, n);
    trace_glass_single(ro, rd, DISP_B_NM, 2, n);
  } else {
    trace_glass_single(ro, rd, 0.0, -1, n);
  }
}

@compute @workgroup_size(8, 8, 1)
fn resolve_ratio(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n_u = params.u0.x;
  if (gid.x >= n_u || gid.y >= n_u) {
    return;
  }
  let idx = gid.y * n_u + gid.x;
  let base = idx * 3u;
  let pass_count = max(params.u0.z, 1u);
  let inv_scale = 1.0 / (ACCUM_SCALE * f32(pass_count));
  let r = f32(atomicLoad(&accum_rgb[base + 0u])) * inv_scale;
  let g = f32(atomicLoad(&accum_rgb[base + 1u])) * inv_scale;
  let b = f32(atomicLoad(&accum_rgb[base + 2u])) * inv_scale;
  textureStore(ratio_out, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(r, g, b, 1.0));
}
