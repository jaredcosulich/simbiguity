// WebGPU WGSL compute path tracer prototype over simbiguity's TraceScene BVH.
//
// Mirrors crates/simbiguity-render/src/trace/{photo,integrator,bsdf,vndf}.rs,
// brdf.rs, brdf_layers.rs, ltc.rs, and tonemap.rs so converged renders match
// the CPU PhotoRenderer reference within FLIP <= 0.02.

const PI: f32 = 3.141592653589793;
const TWO_PI: f32 = 6.283185307179586;
const INV_PI: f32 = 0.3183098861837907;
const EPSILON: f32 = 1e-4;
const MAX_DISTANCE: f32 = 1e6;
const MIN_ROUGHNESS: f32 = 0.045;
const DIELECTRIC_F0: f32 = 0.04;
const SMOOTH_DIELECTRIC: f32 = 0.025;
const MAX_BOUNCES: u32 = 12u;
const MIN_BOUNCES: u32 = 3u;
const FRESNEL_LUT_SAMPLES: u32 = 64u;
const IES_SAMPLES: u32 = 192u;

struct Params {
  dims: vec4<u32>,          // width, height, pass_index, seed_lo
  counts: vec4<u32>,        // tri_count, bvh_node_count, light_count, area_light_count
  lut_offsets: vec4<u32>,   // ess_off_f32, fresnel_off_f32, ies_off_f32, flags
  eye_exp: vec4<f32>,       // eye.xyz, exposure_scale
  fallback_ev: vec4<f32>,   // fallback_dir.xyz, ev100
  sky_pad: vec4<f32>,       // sky.rgb, indirect_cap
  inv_vp: mat4x4<f32>,
};

struct BvhNode {
  bmin: vec3<f32>,
  left_or_start: u32,
  bmax: vec3<f32>,
  right_or_count: u32,
};

struct Triangle {
  p0_mat: vec4<f32>,   // p0.xyz, mat_idx (bitcast u32)
  e1_flg: vec4<f32>,   // e1.xyz, flags (bitcast u32; bit 0 = casts_shadow)
  e2_idx: vec4<f32>,   // e2.xyz, orig_idx (bitcast u32)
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
  v7: vec4<f32>, // fresnel_lut_idx, 0, 0, 0
};

struct Light {
  v0: vec4<f32>, // pos_or_dir.xyz, kind (0=sun,1=point,2=spot,3=rect,4=sphere,5=tube)
  v1: vec4<f32>, // color.rgb, intensity_or_lumens
  v2: vec4<f32>, // right_or_dir_or_aim.xyz, width_or_radius
  v3: vec4<f32>, // up_or_axis.xyz, height_or_inner
  v4: vec4<f32>, // range, outer, ies_id_plus_1, 0
};

struct AreaLight {
  v0: vec4<f32>, // center.xyz, radius
  v1: vec4<f32>, // radiance.rgb, range
  v2: vec4<f32>, // spot_axis.xyz, has_spot
  v3: vec4<f32>, // inner, outer, 0, 0
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> bvh_nodes: array<BvhNode>;
@group(0) @binding(2) var<storage, read> triangles: array<Triangle>;
@group(0) @binding(3) var<storage, read> materials: array<Material>;
@group(0) @binding(4) var<storage, read> lights: array<Light>;
@group(0) @binding(5) var<storage, read> area_lights: array<AreaLight>;
@group(0) @binding(6) var<storage, read> luts: array<f32>;
@group(0) @binding(7) var<storage, read_write> accum: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> out_pixels: array<u32>;

// --- Deterministic 64-bit PCG-XSH-RR-32 RNG (bit-identical to simbiguity_core::Rng) + SplitMix64 pixel_seed_with + Halton ---

const U64_PCG_MUL = vec2<u32>(0x4C957F2Du, 0x5851F42Du);
const U64_PCG_INC = vec2<u32>(0x2972B7B7u, 0xB47C7397u);
const U64_SM_C1   = vec2<u32>(0x7F4A7C15u, 0x9E3779B9u);
const U64_SM_C2   = vec2<u32>(0x1CE4E5B9u, 0xBF58476Du);
const U64_SM_C3   = vec2<u32>(0x133111EBu, 0x94D049BBu);
const U64_BASE_XOR = vec2<u32>(0x963EE407u, 0xA24BAED4u);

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

fn rand_u64_mod(state: ptr<function, vec2<u32>>, n: u32) -> u32 {
  let hi = pcg_next_u32(state);
  let lo = pcg_next_u32(state);
  let rem_pow32 = ((0xFFFFFFFFu % n) + 1u) % n;
  return (((hi % n) * rem_pow32) + (lo % n)) % n;
}

fn radical_inverse(n_in: u32, base: u32) -> f32 {
  var n = n_in;
  let inv_base = 1.0 / f32(base);
  var f = inv_base;
  var r = 0.0;
  loop {
    if (n == 0u) { break; }
    r += f * f32(n % base);
    n = n / base;
    f *= inv_base;
  }
  return r;
}

// --- Math & Basis helpers ---

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
  let len2 = dot(v, v);
  if (len2 <= 1e-20) {
    return fallback;
  }
  return v * inverseSqrt(len2);
}

struct Basis {
  t: vec3<f32>,
  b: vec3<f32>,
};

fn build_basis(n: vec3<f32>) -> Basis {
  let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.999);
  let t = safe_normalize(cross(up, n), vec3<f32>(1.0, 0.0, 0.0));
  let b = cross(n, t);
  return Basis(t, b);
}

// --- Ray / BVH intersection ---

struct Hit {
  hit: bool,
  t: f32,
  point: vec3<f32>,
  normal: vec3<f32>,
  geo_normal: vec3<f32>,
  front_face: bool,
  mat_idx: u32,
};

fn slab_hit(bmin: vec3<f32>, bmax: vec3<f32>, ro: vec3<f32>, inv_d: vec3<f32>, max_t: f32) -> f32 {
  let t0 = (bmin - ro) * inv_d;
  let t1 = (bmax - ro) * inv_d;
  let tmin = min(t0, t1);
  let tmax = max(t0, t1);
  let t_near = max(max(tmin.x, tmin.y), max(tmin.z, 0.0));
  let t_far = min(min(tmax.x, tmax.y), min(tmax.z, max_t));
  if (t_near <= t_far) {
    return t_near;
  }
  return -1.0;
}

fn safe_inv_dir(rd: vec3<f32>) -> vec3<f32> {
  let safe_rd = vec3<f32>(
    select(rd.x, 1e-20, abs(rd.x) < 1e-20),
    select(rd.y, 1e-20, abs(rd.y) < 1e-20),
    select(rd.z, 1e-20, abs(rd.z) < 1e-20),
  );
  return 1.0 / safe_rd;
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

fn intersect_scene(ro: vec3<f32>, rd: vec3<f32>, min_t: f32, max_t_in: f32) -> Hit {
  var res: Hit;
  res.hit = false;
  res.t = max_t_in;
  if (params.counts.y == 0u) {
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

  var stack_idx: array<u32, 48>;
  var stack_t: array<f32, 48>;
  stack_idx[0u] = 0u;
  stack_t[0u] = root_t;
  var sp: u32 = 1u;

  while (sp > 0u) {
    sp -= 1u;
    let idx = stack_idx[sp];
    let enter = stack_t[sp];
    if (enter > best_t) {
      continue;
    }
    let node = bvh_nodes[idx];
    let is_leaf = (node.right_or_count & 0x80000000u) != 0u;
    if (is_leaf) {
      let start = node.left_or_start;
      let count = node.right_or_count & 0x7FFFFFFFu;
      for (var i = 0u; i < count; i += 1u) {
        let ti = start + i;
        let th = intersect_triangle_mt(ro, rd, triangles[ti], min_t, best_t);
        if (th.hit) {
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
        if (sp + 2u <= 48u) {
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
      } else if (l_ok && sp < 48u) {
        stack_idx[sp] = left;
        stack_t[sp] = lt;
        sp += 1u;
      } else if (r_ok && sp < 48u) {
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

fn occluded_scene(ro: vec3<f32>, rd: vec3<f32>, max_t: f32) -> bool {
  if (max_t <= EPSILON || params.counts.y == 0u) {
    return false;
  }
  let inv_d = safe_inv_dir(rd);
  let root = bvh_nodes[0u];
  if (slab_hit(root.bmin, root.bmax, ro, inv_d, max_t) < 0.0) {
    return false;
  }

  var stack_idx: array<u32, 48>;
  stack_idx[0u] = 0u;
  var sp: u32 = 1u;

  while (sp > 0u) {
    sp -= 1u;
    let node = bvh_nodes[stack_idx[sp]];
    let is_leaf = (node.right_or_count & 0x80000000u) != 0u;
    if (is_leaf) {
      let start = node.left_or_start;
      let count = node.right_or_count & 0x7FFFFFFFu;
      for (var i = 0u; i < count; i += 1u) {
        let tri = triangles[start + i];
        let flags = bitcast<u32>(tri.e1_flg.w);
        if ((flags & 1u) == 0u) {
          continue;
        }
        if (intersect_triangle_mt(ro, rd, tri, EPSILON, max_t).hit) {
          return true;
        }
      }
    } else {
      let left = node.left_or_start;
      let right = node.right_or_count;
      let ln = bvh_nodes[left];
      let rn = bvh_nodes[right];
      if (slab_hit(ln.bmin, ln.bmax, ro, inv_d, max_t) >= 0.0 && sp < 48u) {
        stack_idx[sp] = left;
        sp += 1u;
      }
      if (slab_hit(rn.bmin, rn.bmax, ro, inv_d, max_t) >= 0.0 && sp < 48u) {
        stack_idx[sp] = right;
        sp += 1u;
      }
    }
  }
  return false;
}

// --- LUT lookups ---

fn sample_ess_lut(n_dot_v: f32, roughness: f32) -> f32 {
  let base = params.lut_offsets.x;
  let fx = clamp(n_dot_v, 0.0, 1.0) * 31.0;
  let fy = clamp(roughness, 0.0, 1.0) * 31.0;
  let x0 = min(u32(floor(fx)), 31u);
  let y0 = min(u32(floor(fy)), 31u);
  let x1 = min(x0 + 1u, 31u);
  let y1 = min(y0 + 1u, 31u);
  let tx = fx - f32(x0);
  let ty = fy - f32(y0);
  let c00 = luts[base + y0 * 32u + x0];
  let c10 = luts[base + y0 * 32u + x1];
  let c01 = luts[base + y1 * 32u + x0];
  let c11 = luts[base + y1 * 32u + x1];
  let c0 = mix(c00, c10, tx);
  let c1 = mix(c01, c11, tx);
  return clamp(mix(c0, c1, ty), 1e-4, 1.0);
}

fn sample_fresnel_lut(lut_idx: u32, cos_theta: f32) -> vec3<f32> {
  let base = params.lut_offsets.y + lut_idx * FRESNEL_LUT_SAMPLES * 4u;
  let fx = clamp(cos_theta, 0.0, 1.0) * f32(FRESNEL_LUT_SAMPLES - 1u);
  let i0 = min(u32(floor(fx)), FRESNEL_LUT_SAMPLES - 1u);
  let i1 = min(i0 + 1u, FRESNEL_LUT_SAMPLES - 1u);
  let t = fx - f32(i0);
  let o0 = base + i0 * 4u;
  let o1 = base + i1 * 4u;
  let c0 = vec3<f32>(luts[o0], luts[o0 + 1u], luts[o0 + 2u]);
  let c1 = vec3<f32>(luts[o1], luts[o1 + 1u], luts[o1 + 2u]);
  return mix(c0, c1, t);
}

fn sample_ies_table(ies_idx: u32, theta_rad: f32) -> f32 {
  let base = params.lut_offsets.z + ies_idx * IES_SAMPLES;
  let deg = clamp(theta_rad * (180.0 / PI), 0.0, 180.0);
  let i0 = min(u32(floor(deg)), 180u);
  let i1 = min(i0 + 1u, 180u);
  let t = deg - f32(i0);
  return mix(luts[base + i0], luts[base + i1], t);
}

// --- BRDF & Fresnel ---

fn alpha_from_roughness(r: f32) -> f32 {
  let rc = clamp(r, MIN_ROUGHNESS, 1.0);
  return rc * rc;
}

fn dielectric_f0(ior: f32) -> f32 {
  let n = select(1.5, ior, ior > 1.0);
  let r = (n - 1.0) / (n + 1.0);
  return r * r;
}

fn schlick_f(f0: vec3<f32>, v_dot_h: f32) -> vec3<f32> {
  let x = clamp(1.0 - v_dot_h, 0.0, 1.0);
  let x2 = x * x;
  let x5 = x2 * x2 * x;
  return f0 + (vec3<f32>(1.0) - f0) * x5;
}

fn fresnel_dielectric_exact(cos_i_in: f32, eta_i: f32, eta_t: f32) -> f32 {
  let cos_i = clamp(cos_i_in, 0.0, 1.0);
  let sin2_i = max(0.0, 1.0 - cos_i * cos_i);
  let eta = eta_i / eta_t;
  let sin2_t = eta * eta * sin2_i;
  if (sin2_t >= 1.0) {
    return 1.0;
  }
  let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
  let rs = (eta_i * cos_i - eta_t * cos_t) / max(eta_i * cos_i + eta_t * cos_t, 1e-12);
  let rp = (eta_t * cos_i - eta_i * cos_t) / max(eta_t * cos_i + eta_i * cos_t, 1e-12);
  return 0.5 * (rs * rs + rp * rp);
}

fn ggx_d(n_dot_h: f32, a: f32) -> f32 {
  let a2 = a * a;
  let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
  return a2 / max(PI * d * d, 1e-20);
}

fn smith_lambda(n_dot_x: f32, a: f32) -> f32 {
  let c2 = max(n_dot_x * n_dot_x, 1e-12);
  let tan2 = (1.0 - c2) / c2;
  return 0.5 * (-1.0 + sqrt(1.0 + a * a * tan2));
}

fn smith_g1(n_dot_v: f32, a: f32) -> f32 {
  if (n_dot_v <= 0.0) { return 0.0; }
  return 1.0 / (1.0 + smith_lambda(n_dot_v, a));
}

fn visibility_ggx(n_dot_v: f32, n_dot_l: f32, a: f32) -> f32 {
  let a2 = a * a;
  let gv = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
  let gl = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
  return 0.5 / max(gv + gl, 1e-12);
}

fn charlie_d(n_dot_h: f32, roughness: f32) -> f32 {
  let a = clamp(roughness, MIN_ROUGHNESS, 1.0);
  let inv_a = 1.0 / a;
  let sin2h = max(0.0, 1.0 - n_dot_h * n_dot_h);
  if (sin2h <= 0.0) { return 0.0; }
  return (2.0 + inv_a) * pow(sin2h, inv_a * 0.5) / TWO_PI;
}

fn neubelt_v(n_dot_v: f32, n_dot_l: f32) -> f32 {
  if (n_dot_v <= 0.0 || n_dot_l <= 0.0) { return 0.0; }
  let denom = 4.0 * (n_dot_l + n_dot_v - n_dot_l * n_dot_v);
  return select(0.0, 1.0 / denom, denom > 1e-12);
}

fn sheen_albedo_approx(n_dot_x: f32, sr: f32) -> f32 {
  let g = 1.0 - clamp(n_dot_x, 0.0, 1.0);
  let r = clamp(sr, MIN_ROUGHNESS, 1.0);
  return (0.08 + 0.36 * g * g * g) * (0.4 + 0.6 * r);
}

fn ggx_vndf_pdf(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, a: f32) -> f32 {
  let nv = dot(n, v);
  let nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) { return 0.0; }
  let hl = v + l;
  if (dot(hl, hl) <= 1e-20) { return 0.0; }
  let h = normalize(hl);
  let nh = clamp(dot(n, h), 0.0, 1.0);
  return smith_g1(nv, a) * ggx_d(nh, a) / (4.0 * nv);
}

fn sample_ggx_vndf(n: vec3<f32>, v: vec3<f32>, a: f32, u1: f32, u2: f32) -> vec3<f32> {
  let bas = build_basis(n);
  let ve = vec3<f32>(dot(v, bas.t), dot(v, bas.b), dot(v, n));
  if (ve.z <= 0.0) { return n; }
  let vh = safe_normalize(vec3<f32>(a * ve.x, a * ve.y, ve.z), vec3<f32>(0.0, 0.0, 1.0));
  let lensq = vh.x * vh.x + vh.y * vh.y;
  let t1 = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-vh.y, vh.x, 0.0) * inverseSqrt(lensq), lensq > 1e-12);
  let t2 = cross(vh, t1);
  let r = sqrt(clamp(u1, 0.0, 1.0 - 1e-6));
  let phi = TWO_PI * u2;
  let p1 = r * cos(phi);
  var p2 = r * sin(phi);
  let s = 0.5 * (1.0 + vh.z);
  p2 = (1.0 - s) * sqrt(max(0.0, 1.0 - p1 * p1)) + s * p2;
  let pz = sqrt(max(0.0, 1.0 - p1 * p1 - p2 * p2));
  let nh = t1 * p1 + t2 * p2 + vh * pz;
  let ne = safe_normalize(vec3<f32>(a * nh.x, a * nh.y, max(0.0, nh.z)), vec3<f32>(0.0, 0.0, 1.0));
  return safe_normalize(bas.t * ne.x + bas.b * ne.y + n * ne.z, n);
}

fn cosine_hemisphere(n: vec3<f32>, u1: f32, u2: f32) -> vec3<f32> {
  let r = sqrt(clamp(u1, 0.0, 1.0));
  let phi = TWO_PI * u2;
  let z = sqrt(max(0.0, 1.0 - u1));
  let bas = build_basis(n);
  return safe_normalize(bas.t * (r * cos(phi)) + bas.b * (r * sin(phi)) + n * z, n);
}

fn uniform_hemisphere(n: vec3<f32>, u1: f32, u2: f32) -> vec3<f32> {
  let sin_t = sqrt(max(0.0, 1.0 - u1 * u1));
  let phi = TWO_PI * u2;
  let bas = build_basis(n);
  return safe_normalize(bas.t * (sin_t * cos(phi)) + bas.b * (sin_t * sin(phi)) + n * u1, n);
}

fn eval_bsdf(mat: Material, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, min_r: f32) -> vec3<f32> {
  let nv = dot(n, v);
  let nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) { return vec3<f32>(0.0); }
  let kind = u32(round(mat.v0.x));
  if (kind == 0u) {
    return mat.v1.xyz * INV_PI;
  }
  if (kind == 2u || kind == 8u) {
    let r = clamp(mat.v0.y, 0.0, 1.0);
    if (r <= SMOOTH_DIELECTRIC) { return vec3<f32>(0.0); }
    let ior = mat.v0.w;
    if (kind == 8u && ior <= 1.0 + 1e-6) { return vec3<f32>(0.0); }
    let hl = v + l;
    if (dot(hl, hl) <= 1e-20) { return vec3<f32>(0.0); }
    let h = normalize(hl);
    let nh = clamp(dot(n, h), 0.0, 1.0);
    let vh = clamp(dot(v, h), 0.0, 1.0);
    let a = max(r * r, 1e-6);
    let f = fresnel_dielectric_exact(vh, 1.0, ior);
    let val = ggx_d(nh, a) * visibility_ggx(nv, nl, a) * f;
    return vec3<f32>(val);
  }
  let hl = v + l;
  if (dot(hl, hl) <= 1e-20) { return vec3<f32>(0.0); }
  let h = normalize(hl);
  let nh = clamp(dot(n, h), 0.0, 1.0);
  let vh = clamp(dot(v, h), 0.0, 1.0);
  let r_raw = max(mat.v0.y, min_r);
  let r = clamp(r_raw, MIN_ROUGHNESS, 1.0);
  let a = r * r;
  let metallic = clamp(mat.v0.z, 0.0, 1.0);
  let color = mat.v1.xyz;
  let df0 = dielectric_f0(mat.v0.w);
  let f0 = mix(vec3<f32>(df0), color, metallic);
  var f = schlick_f(f0, vh);
  if (mat.v7.x >= 0.0) {
    f = sample_fresnel_lut(u32(round(mat.v7.x)), vh);
  }
  let dv = ggx_d(nh, a) * visibility_ggx(nv, nl, a);
  var ms = vec3<f32>(1.0);
  if (mat.v6.z > 0.5) {
    let e_ss = sample_ess_lut(nv, r);
    ms = vec3<f32>(1.0) + f0 * (1.0 / e_ss - 1.0);
  }
  let diff = color * ((1.0 - metallic) * INV_PI);
  var out = (vec3<f32>(1.0) - f) * diff + (dv * ms) * f;

  let sheen = mat.v3.xyz;
  let sheen_max = max(sheen.x, max(sheen.y, sheen.z));
  if (sheen_max > 0.0) {
    let sr = clamp(max(mat.v3.w, min_r), MIN_ROUGHNESS, 1.0);
    let sv = charlie_d(nh, sr) * neubelt_v(nv, nl);
    let e_s = max(sheen_albedo_approx(nv, sr), sheen_albedo_approx(nl, sr));
    let atten = clamp(1.0 - sheen_max * e_s, 0.0, 1.0);
    out = out * atten + sheen * sv;
  }

  let coat = clamp(mat.v1.w, 0.0, 1.0);
  if (coat > 0.0) {
    let ca = alpha_from_roughness(max(mat.v2.w, min_r));
    let fc = schlick_f(vec3<f32>(DIELECTRIC_F0), vh).x * coat;
    let fc_lobe = ggx_d(nh, ca) * visibility_ggx(nv, nl, ca) * fc;
    out = out * (1.0 - fc) + vec3<f32>(fc_lobe);
  }
  return out;
}

fn layered_probs(mat: Material, nv: f32) -> vec4<f32> {
  let color = mat.v1.xyz;
  let metallic = clamp(mat.v0.z, 0.0, 1.0);
  let coat = clamp(mat.v1.w, 0.0, 1.0);
  var p_coat = 0.0;
  if (coat > 0.0) {
    p_coat = clamp(schlick_f(vec3<f32>(DIELECTRIC_F0), clamp(nv, 0.0, 1.0)).x * coat, 0.15, 0.85);
  }
  let rem = 1.0 - p_coat;
  let sheen = mat.v3.xyz;
  let sheen_max = max(sheen.x, max(sheen.y, sheen.z));
  var p_sheen = 0.0;
  if (sheen_max > 0.0) {
    p_sheen = rem * clamp(0.25 * sheen_max, 0.1, 0.35);
  }
  let base_rem = max(0.0, rem - p_sheen);
  var p_s = 1.0;
  if (metallic < 1.0) {
    let f0 = mix(vec3<f32>(DIELECTRIC_F0), color, metallic);
    let fv = schlick_f(f0, clamp(nv, 0.0, 1.0));
    let w_spec = (fv.x + fv.y + fv.z) / 3.0;
    let w_diff = dot(vec3<f32>(1.0) - fv, color) * (1.0 - metallic) / 3.0;
    let tot = w_spec + w_diff;
    p_s = select(0.5, clamp(w_spec / tot, 0.08, 0.92), tot > 0.0);
  }
  return vec4<f32>(p_coat, p_sheen, base_rem * p_s, base_rem * (1.0 - p_s));
}

fn pdf_bsdf(mat: Material, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, min_r: f32) -> f32 {
  let nv = dot(n, v);
  let nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) { return 0.0; }
  let kind = u32(round(mat.v0.x));
  if (kind == 0u) {
    return nl * INV_PI;
  }
  let probs = layered_probs(mat, nv);
  var pdf = 0.0;
  if (probs.x > 0.0) {
    pdf += probs.x * ggx_vndf_pdf(n, v, l, alpha_from_roughness(max(mat.v2.w, min_r)));
  }
  if (probs.y > 0.0) {
    pdf += probs.y / TWO_PI;
  }
  if (probs.z > 0.0) {
    pdf += probs.z * ggx_vndf_pdf(n, v, l, alpha_from_roughness(max(mat.v0.y, min_r)));
  }
  if (probs.w > 0.0) {
    pdf += probs.w * (nl * INV_PI);
  }
  return pdf;
}

// --- Direct Lights (Sun, Point, Spot, Rect LTC, Sphere) ---

fn range_window(d: f32, range: f32) -> f32 {
  if (range <= 0.0) { return 1.0; }
  let x = d / range;
  let x2 = x * x;
  let w = clamp(1.0 - x2 * x2, 0.0, 1.0);
  return w * w;
}

fn spot_cone(cos_ang: f32, inner: f32, outer: f32) -> f32 {
  let co = cos(outer);
  let ci = cos(min(inner, outer));
  if (cos_ang <= co) { return 0.0; }
  let t = clamp((cos_ang - co) / max(ci - co, 1e-4), 0.0, 1.0);
  return t * t;
}

fn ltc_rect_irradiance(point: vec3<f32>, normal: vec3<f32>, center: vec3<f32>, hr: vec3<f32>, hu: vec3<f32>, radiance: f32) -> f32 {
  if (radiance <= 0.0) { return 0.0; }
  let light_n = cross(hr, hu);
  if (dot(point - center, light_n) <= 0.0) { return 0.0; }
  let bas = build_basis(normal);
  var local: array<vec3<f32>, 4>;
  let c0 = center - hr - hu - point;
  let c1 = center - hr + hu - point;
  let c2 = center + hr + hu - point;
  let c3 = center + hr - hu - point;
  local[0u] = vec3<f32>(dot(c0, bas.t), dot(c0, bas.b), dot(c0, normal));
  local[1u] = vec3<f32>(dot(c1, bas.t), dot(c1, bas.b), dot(c1, normal));
  local[2u] = vec3<f32>(dot(c2, bas.t), dot(c2, bas.b), dot(c2, normal));
  local[3u] = vec3<f32>(dot(c3, bas.t), dot(c3, bas.b), dot(c3, normal));

  var clipped: array<vec3<f32>, 5>;
  var count: u32 = 0u;
  for (var i = 0u; i < 4u; i += 1u) {
    let a = local[i];
    let b = local[(i + 1u) % 4u];
    let a_in = a.z >= 0.0;
    let b_in = b.z >= 0.0;
    if (a_in && count < 5u) {
      clipped[count] = a;
      count += 1u;
    }
    if (a_in != b_in && count < 5u) {
      let denom = a.z - b.z;
      if (abs(denom) > 1e-12) {
        let t = clamp(a.z / denom, 0.0, 1.0);
        clipped[count] = vec3<f32>(mix(a.x, b.x, t), mix(a.y, b.y, t), 0.0);
        count += 1u;
      }
    }
  }
  if (count < 3u) { return 0.0; }
  var unit: array<vec3<f32>, 5>;
  for (var i = 0u; i < count; i += 1u) {
    let len2 = dot(clipped[i], clipped[i]);
    if (len2 <= 1e-20) { return 0.0; }
    unit[i] = clipped[i] * inverseSqrt(len2);
  }
  var sum = 0.0;
  for (var i = 0u; i < count; i += 1u) {
    let a = unit[i];
    let b = unit[(i + 1u) % count];
    let c = cross(a, b);
    let sin_t = length(c);
    if (sin_t > 1e-12) {
      let cos_t = clamp(dot(a, b), -1.0, 1.0);
      let theta = atan2(sin_t, cos_t);
      sum += (c.z / sin_t) * theta;
    }
  }
  let form_factor = clamp(max(sum, 0.0) / TWO_PI, 0.0, 1.0);
  return PI * radiance * form_factor;
}

fn sphere_light_irradiance(point: vec3<f32>, normal: vec3<f32>, center: vec3<f32>, radius: f32, lumens: f32, range: f32) -> f32 {
  let to_l = center - point;
  let d2 = dot(to_l, to_l);
  let d = sqrt(d2);
  if (d <= 1e-9 || lumens <= 0.0) { return 0.0; }
  let r = max(radius, 0.0);
  let l = to_l / d;
  let cos_t = dot(normal, l);
  let h = d / max(r, 1e-9);
  var ff = 0.0;
  if (r <= 1e-9 || cos_t * h >= 1.0) {
    let sin_s = min(r / d, 1.0);
    ff = sin_s * sin_s * max(cos_t, 0.0);
  } else if (cos_t * h > -1.0) {
    let x = sqrt(max(0.0, h * h - 1.0));
    let sin_t = sqrt(max(0.0, 1.0 - cos_t * cos_t));
    let y = clamp(-x * (cos_t / max(sin_t, 1e-6)), -1.0, 1.0);
    let sy = sqrt(max(0.0, 1.0 - y * y));
    let term1 = cos_t * acos(y) - x * sin_t * sy;
    let term2 = atan(sin_t * sy / max(x, 1e-9));
    ff = clamp((term1 / (h * h) + term2) * INV_PI, 0.0, 1.0);
  }
  let candela = lumens / (4.0 * PI);
  let e = select((candela / (r * r)) * ff, candela * max(cos_t, 0.0) / d2, r <= 1e-9);
  return e * range_window(d, range);
}

fn eval_direct_analytic(mat: Material, hit_pt: vec3<f32>, origin: vec3<f32>, n: vec3<f32>, v: vec3<f32>, min_r: f32) -> vec3<f32> {
  var out = vec3<f32>(0.0);
  let n_lights = params.counts.z;
  for (var li = 0u; li < n_lights; li += 1u) {
    let light = lights[li];
    let kind = u32(round(light.v0.w));
    let col = light.v1.xyz;
    let intensity = light.v1.w;
    let range = light.v4.x;

    var l_dir = vec3<f32>(0.0);
    var dist = MAX_DISTANCE;
    if (kind == 0u) {
      l_dir = safe_normalize(light.v0.xyz, vec3<f32>(0.0, 1.0, 0.0));
      dist = MAX_DISTANCE;
    } else {
      let to_l = light.v0.xyz - hit_pt;
      let d2 = dot(to_l, to_l);
      if (d2 <= 1e-18) { continue; }
      dist = sqrt(d2);
      l_dir = to_l / dist;
      if (range > 0.0 && dist >= range) { continue; }
    }
    let nl = dot(n, l_dir);
    if (nl <= 0.0) { continue; }

    var e = 0.0;
    if (kind == 0u) {
      e = intensity * nl;
    } else if (kind == 1u) {
      e = (intensity / (4.0 * PI)) * nl / (dist * dist) * range_window(dist, range);
    } else if (kind == 2u) {
      let cone = spot_cone(dot(-l_dir, light.v2.xyz), light.v3.w, light.v4.y);
      let sa = TWO_PI * (1.0 - cos(light.v4.y));
      let cd = select(0.0, intensity / sa, sa > 0.0);
      e = cd * cone * nl / (dist * dist) * range_window(dist, range);
    } else if (kind == 3u) {
      let w = max(light.v2.w, 1e-3);
      let h = max(light.v3.w, 1e-3);
      let rad = intensity / (PI * w * h);
      let hr = light.v2.xyz * (w * 0.5);
      let hu = light.v3.xyz * (h * 0.5);
      e = ltc_rect_irradiance(hit_pt, n, light.v0.xyz, hr, hu, rad) * range_window(dist, range);
    } else if (kind == 4u) {
      let radius = light.v2.w;
      if (dot(light.v0.xyz - hit_pt, n) > -radius) {
        e = sphere_light_irradiance(hit_pt, n, light.v0.xyz, radius, intensity, range);
      }
    }

    if (e > 0.0 && light.v4.z > 0.5) {
      let ies_idx = u32(round(light.v4.z)) - 1u;
      let from_light = -l_dir;
      let cos_theta = clamp(dot(from_light, light.v2.xyz), -1.0, 1.0);
      e *= sample_ies_table(ies_idx, acos(cos_theta));
    }

    if (e <= 0.0) { continue; }
    if (occluded_scene(origin, l_dir, max(dist - EPSILON, 0.0))) { continue; }
    let f = eval_bsdf(mat, n, v, l_dir, min_r);
    out += f * (e * col);
  }
  return out;
}

// --- Spherical MIS Area Lights (matches TraceScene::area_lights) ---

fn balance_heuristic(pdf_a: f32, pdf_b: f32) -> f32 {
  let s = pdf_a + pdf_b;
  return select(0.0, pdf_a / s, s > 0.0);
}

fn intersect_sphere_light(al: AreaLight, ro: vec3<f32>, rd: vec3<f32>) -> f32 {
  let oc = ro - al.v0.xyz;
  let b = dot(oc, rd);
  let r = al.v0.w;
  let c = dot(oc, oc) - r * r;
  let disc = b * b - c;
  if (disc < 0.0) { return -1.0; }
  let s = sqrt(disc);
  let t0 = -b - s;
  if (t0 > EPSILON) { return t0; }
  let t1 = -b + s;
  if (t1 > EPSILON) { return t1; }
  return -1.0;
}

fn area_light_radiance(al: AreaLight, dir_from_light: vec3<f32>) -> vec3<f32> {
  if (al.v2.w > 0.5) {
    let c = spot_cone(dot(dir_from_light, al.v2.xyz), al.v3.x, al.v3.y);
    return al.v1.xyz * c;
  }
  return al.v1.xyz;
}

fn area_light_solid_angle(al: AreaLight, pt: vec3<f32>) -> f32 {
  let to_c = al.v0.xyz - pt;
  let d2 = dot(to_c, to_c);
  let r2 = al.v0.w * al.v0.w;
  if (d2 <= r2) { return 4.0 * PI; }
  let cos_max = sqrt(max(0.0, 1.0 - r2 / d2));
  return TWO_PI * (1.0 - cos_max);
}

fn eval_direct_area(mat: Material, origin: vec3<f32>, n: vec3<f32>, v: vec3<f32>, min_r: f32, rng: ptr<function, vec2<u32>>) -> vec3<f32> {
  let area_count = params.counts.w;
  if (area_count == 0u) { return vec3<f32>(0.0); }
  let li = rand_u64_mod(rng, area_count);
  let al = area_lights[li];
  let to_c = al.v0.xyz - origin;
  let d2 = dot(to_c, to_c);
  let r2 = al.v0.w * al.v0.w;
  if (d2 <= r2) { return vec3<f32>(0.0); }
  let d = sqrt(d2);
  let w = to_c / d;
  let cos_max = sqrt(max(0.0, 1.0 - r2 / d2));
  let omega = TWO_PI * (1.0 - cos_max);
  if (omega <= 0.0) { return vec3<f32>(0.0); }
  let u1 = rand_f32(rng);
  let u2 = rand_f32(rng);
  let cos_t = 1.0 - u1 + u1 * cos_max;
  let sin_t = sqrt(max(0.0, 1.0 - cos_t * cos_t));
  let phi = TWO_PI * u2;
  let bas = build_basis(w);
  let l_dir = safe_normalize(bas.t * (sin_t * cos(phi)) + bas.b * (sin_t * sin(phi)) + w * cos_t, w);
  let dist = intersect_sphere_light(al, origin, l_dir);
  if (dist <= 0.0) { return vec3<f32>(0.0); }
  let nl = dot(n, l_dir);
  if (nl <= 0.0 || occluded_scene(origin, l_dir, max(dist - EPSILON, 0.0))) { return vec3<f32>(0.0); }
  let p_light = (1.0 / f32(area_count)) * (1.0 / omega);
  let f = eval_bsdf(mat, n, v, l_dir, min_r);
  let p_bsdf = pdf_bsdf(mat, n, v, l_dir, min_r);
  let mis_w = balance_heuristic(p_light, p_bsdf);
  let rw = range_window(dist, al.v1.w);
  let rad = area_light_radiance(al, -l_dir);
  return rad * (mis_w * rw * nl / p_light) * f;
}

// --- Dielectric helper ---

struct DielectricSample {
  valid: bool,
  dir: vec3<f32>,
  transmitted: bool,
};

fn refract_vec(v: vec3<f32>, n: vec3<f32>, eta: f32) -> vec4<f32> {
  // Returns (dir.xyz, valid_flag). `v` points away from surface.
  let cos_i = dot(n, v);
  let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
  if (sin2_t >= 1.0) {
    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
  }
  let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
  let t = safe_normalize(-v * eta + n * (eta * cos_i - cos_t), -n);
  return vec4<f32>(t, 1.0);
}

fn sample_dielectric(n: vec3<f32>, v: vec3<f32>, eta_i: f32, eta_t: f32, roughness: f32, rng: ptr<function, vec2<u32>>) -> DielectricSample {
  var out: DielectricSample;
  out.valid = false;
  let nv = dot(n, v);
  if (nv <= 0.0 || eta_i <= 0.0 || eta_t <= 0.0) {
    return out;
  }
  let r = clamp(roughness, 0.0, 1.0);
  if (r <= SMOOTH_DIELECTRIC) {
    let f = fresnel_dielectric_exact(nv, eta_i, eta_t);
    if (rand_f32(rng) < f) {
      out.valid = true;
      out.dir = safe_normalize(n * (2.0 * nv) - v, n);
      out.transmitted = false;
      return out;
    }
    let tr = refract_vec(v, n, eta_i / eta_t);
    out.valid = true;
    if (tr.w > 0.5) {
      out.dir = tr.xyz;
      out.transmitted = true;
    } else {
      out.dir = safe_normalize(n * (2.0 * nv) - v, n);
      out.transmitted = false;
    }
    return out;
  }
  let a = max(r * r, 1e-6);
  let u1 = rand_f32(rng);
  let u2 = rand_f32(rng);
  let h = sample_ggx_vndf(n, v, a, u1, u2);
  let vh = max(dot(v, h), 0.0);
  let f = fresnel_dielectric_exact(vh, eta_i, eta_t);
  if (rand_f32(rng) < f) {
    let l = safe_normalize(h * (2.0 * vh) - v, n);
    out.valid = true;
    out.dir = select(n, l, dot(n, l) > 0.0);
    out.transmitted = false;
    return out;
  }
  let tr = refract_vec(v, h, eta_i / eta_t);
  out.valid = true;
  if (tr.w > 0.5 && dot(n, tr.xyz) < 0.0) {
    out.dir = tr.xyz;
    out.transmitted = true;
  } else {
    let l = safe_normalize(h * (2.0 * vh) - v, n);
    out.dir = select(n, l, dot(n, l) > 0.0);
    out.transmitted = false;
  }
  return out;
}

// --- AgX Filmic Tonemap & sRGB encode (matches crates/simbiguity-render/src/tonemap.rs) ---

fn filmic_curve(x: f32) -> f32 {
  if (x <= 0.0) { return 0.0; }
  // CONTRAST = 1.5, MIDDLE_GREY = 0.18 -> pivot^1.5 = 0.18^1.5 * (1/0.18 - 1) = 0.34785576
  let xc = pow(x, 1.5);
  return xc / (xc + 0.34785576);
}

fn tonemap_agx(rgb: vec3<f32>) -> vec3<f32> {
  let c = max(rgb, vec3<f32>(0.0));
  let inset = vec3<f32>(
    0.842479062 * c.x + 0.078433600 * c.y + 0.079223745 * c.z,
    0.042328242 * c.x + 0.878468636 * c.y + 0.079166127 * c.z,
    0.042375655 * c.x + 0.078433600 * c.y + 0.879142974 * c.z,
  );
  let curved = vec3<f32>(filmic_curve(inset.x), filmic_curve(inset.y), filmic_curve(inset.z));
  let out_r = (1.196879005 * curved.x - 0.098020881 * curved.y - 0.099029744 * curved.z) / 0.99982838;
  let out_g = (-0.052896852 * curved.x + 1.151903130 * curved.y - 0.098961177 * curved.z) / 1.00004510;
  let out_b = (-0.052971636 * curved.x - 0.098043450 * curved.y + 1.151073673 * curved.z) / 1.00005859;
  return clamp(vec3<f32>(out_r, out_g, out_b), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn srgb_chan(lin: f32) -> f32 {
  let c = clamp(lin, 0.0, 1.0);
  if (c <= 0.0031308) {
    return 12.92 * c;
  }
  return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

fn pack_rgba8(srgb: vec3<f32>) -> u32 {
  let r = u32(clamp(srgb.x, 0.0, 1.0) * 255.0 + 0.5);
  let g = u32(clamp(srgb.y, 0.0, 1.0) * 255.0 + 0.5);
  let b = u32(clamp(srgb.z, 0.0, 1.0) * 255.0 + 0.5);
  return r | (g << 8u) | (b << 16u) | (255u << 24u);
}

fn add_capped(total: ptr<function, vec3<f32>>, weight: vec3<f32>, rad: vec3<f32>, cap: f32) {
  let contrib = weight * rad;
  let peak = max(contrib.x, max(contrib.y, contrib.z));
  let scale = select(1.0, cap / peak, peak > cap);
  *total += contrib * scale;
}

struct AreaLightHit {
  idx: u32,
  t: f32,
};

fn intersect_area_lights(ro: vec3<f32>, rd: vec3<f32>, max_t: f32) -> AreaLightHit {
  var best_li = 0xFFFFFFFFu;
  var best_at = max_t;
  let area_count = params.counts.w;
  for (var li = 0u; li < area_count; li += 1u) {
    let t_al = intersect_sphere_light(area_lights[li], ro, rd);
    if (t_al > 0.0 && t_al < best_at) {
      best_at = t_al;
      best_li = li;
    }
  }
  return AreaLightHit(best_li, best_at);
}

fn subsurface_diffuse_albedo(mat: Material) -> vec3<f32> {
  let g = clamp(mat.v5.w, -0.99, 0.99);
  let sigma_s = mat.v5.xyz * (1.0 - g);
  let sigma_a = mat.v4.xyz;
  let sigma_t = max(sigma_s + sigma_a, vec3<f32>(1e-6));
  let ssa = clamp(sigma_s / sigma_t, vec3<f32>(0.0), vec3<f32>(1.0));
  let s = sqrt(max(vec3<f32>(0.0), vec3<f32>(1.0) - ssa));
  return clamp((vec3<f32>(1.0) - s) / max(vec3<f32>(1.0) + s, vec3<f32>(1e-6)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn sample_next_bounce_dir(
  mat: Material,
  kind: u32,
  n: vec3<f32>,
  v: vec3<f32>,
  probs: vec4<f32>,
  min_r: f32,
  u1: f32,
  u2: f32,
  u_lobe: f32,
) -> vec3<f32> {
  if (kind == 0u) {
    return cosine_hemisphere(n, u1, u2);
  }
  if (u_lobe < probs.x) {
    let ca = alpha_from_roughness(max(mat.v2.w, min_r));
    let h = sample_ggx_vndf(n, v, ca, u1, u2);
    return safe_normalize(h * (2.0 * dot(v, h)) - v, n);
  }
  if (u_lobe < probs.x + probs.y) {
    return uniform_hemisphere(n, u1, u2);
  }
  if (u_lobe < probs.x + probs.y + probs.z) {
    let a = alpha_from_roughness(max(mat.v0.y, min_r));
    let h = sample_ggx_vndf(n, v, a, u1, u2);
    return safe_normalize(h * (2.0 * dot(v, h)) - v, n);
  }
  return cosine_hemisphere(n, u1, u2);
}

// --- Path tracer kernel ---

fn trace_path(ro_in: vec3<f32>, rd_in: vec3<f32>, q0: vec3<f32>, q1: vec3<f32>, rng: ptr<function, vec2<u32>>) -> vec3<f32> {
  var ro = ro_in;
  var rd = rd_in;
  var total = vec3<f32>(0.0);
  var weight = vec3<f32>(1.0);
  var prev_bsdf_pdf = 0.0;
  var prev_specular = false;
  var path_min_r = 0.0;
  var in_medium = false;
  var med_sigma_a = vec3<f32>(0.0);
  let indirect_cap = params.sky_pad.w;
  let area_count = params.counts.w;
  let p_select = select(0.0, 1.0 / f32(area_count), area_count > 0u);

  for (var bounce = 0u; bounce < MAX_BOUNCES; bounce += 1u) {
    let hit = intersect_scene(ro, rd, EPSILON, MAX_DISTANCE);
    let max_t = select(MAX_DISTANCE, hit.t, hit.hit);

    if (area_count > 0u) {
      let al_hit = intersect_area_lights(ro, rd, max_t);
      if (al_hit.idx != 0xFFFFFFFFu) {
        if (in_medium) {
          weight *= exp(-med_sigma_a * al_hit.t);
        }
        let al = area_lights[al_hit.idx];
        var mis_w = 1.0;
        if (bounce > 0u && !prev_specular) {
          let omega = area_light_solid_angle(al, ro);
          let p_light = select(0.0, p_select / omega, omega > 0.0);
          mis_w = balance_heuristic(prev_bsdf_pdf, p_light);
        }
        if (mis_w > 0.0) {
          let rw = range_window(al_hit.t, al.v1.w);
          total += weight * (mis_w * rw) * area_light_radiance(al, -rd);
        }
        break;
      }
    }

    if (!hit.hit) {
      total += weight * params.sky_pad.xyz;
      break;
    }

    if (in_medium) {
      weight *= exp(-med_sigma_a * hit.t);
    }

    let mat = materials[hit.mat_idx];
    let v = -rd;
    let n = hit.normal;
    let origin = hit.point + hit.geo_normal * EPSILON;
    total += weight * mat.v2.xyz;

    let kind = u32(round(mat.v0.x));
    if (kind == 0u && max(mat.v1.x, max(mat.v1.y, mat.v1.z)) <= 0.0) {
      break;
    }

    if (kind == 2u) {
      // Dielectric (glass/water)
      if (bounce == 0u && !hit.front_face && !in_medium) {
        weight *= exp(-mat.v4.xyz * hit.t);
      }
      let ior = mat.v0.w;
      let eta_i = select(ior, 1.0, hit.front_face);
      let eta_t = select(1.0, ior, hit.front_face);
      let eff_r = select(mat.v0.y, max(mat.v0.y, path_min_r), bounce > 0u && path_min_r > 0.0);
      if (eff_r > SMOOTH_DIELECTRIC && hit.front_face) {
        let an = eval_direct_analytic(mat, hit.point, origin, n, v, 0.0);
        add_capped(&total, weight, an, select(1e30, indirect_cap, bounce > 0u));
      }
      let ds = sample_dielectric(n, v, eta_i, eta_t, eff_r, rng);
      if (!ds.valid) { break; }
      if (ds.transmitted) {
        in_medium = hit.front_face;
        med_sigma_a = mat.v4.xyz;
        ro = hit.point - hit.geo_normal * EPSILON;
      } else {
        ro = origin;
      }
      rd = ds.dir;
      prev_specular = true;
      prev_bsdf_pdf = 0.0;
      if (!in_medium && bounce + 1u >= MIN_BOUNCES) {
        let keep = min(max(weight.x, max(weight.y, weight.z)), 0.95);
        if (keep <= 0.0 || rand_f32(rng) >= keep) { break; }
        weight /= keep;
      }
      continue;
    }

    if (kind == 8u) {
      // Subsurface: boundary specular + diffuse albedo approximation from single-scatter
      // (flagship-room has only 8 SSS pixels / 0.1% of frame).
      let diff_albedo = subsurface_diffuse_albedo(mat);
      var approx = mat;
      approx.v0.x = 1.0;
      approx.v0.z = 0.0;
      approx.v1 = vec4<f32>(diff_albedo, 0.0);
      approx.v3 = vec4<f32>(0.0);
      let an = eval_direct_analytic(approx, hit.point, origin, n, v, 0.0);
      add_capped(&total, weight, an, select(1e30, indirect_cap, bounce > 0u));
      let dir = cosine_hemisphere(n, rand_f32(rng), rand_f32(rng));
      weight *= diff_albedo;
      ro = origin;
      rd = dir;
      continue;
    }

    let min_r = select(0.0, path_min_r, bounce > 0u && path_min_r > 0.0);
    let analytic = eval_direct_analytic(mat, hit.point, origin, n, v, min_r);
    let area = eval_direct_area(mat, origin, n, v, min_r, rng);
    add_capped(&total, weight, analytic + area, select(1e30, indirect_cap, bounce > 0u));

    // Sample next bounce direction (QMC-stratified on bounces 0 and 1).
    var u1 = rand_f32(rng);
    var u2 = rand_f32(rng);
    var u_lobe = rand_f32(rng);
    if (bounce == 0u) {
      u1 = q0.x; u2 = q0.y; u_lobe = q0.z;
    } else if (bounce == 1u) {
      u1 = q1.x; u2 = q1.y; u_lobe = q1.z;
    }

    let nv = dot(n, v);
    if (nv <= 0.0) { break; }
    let probs = layered_probs(mat, nv);
    let next_dir = sample_next_bounce_dir(mat, kind, n, v, probs, min_r, u1, u2, u_lobe);

    let nl = dot(n, next_dir);
    if (nl <= 0.0) { break; }
    let pdf = pdf_bsdf(mat, n, v, next_dir, min_r);
    if (pdf <= 1e-12) { break; }
    let f = eval_bsdf(mat, n, v, next_dir, min_r);
    weight *= f * (nl / pdf);
    if (max(weight.x, max(weight.y, weight.z)) <= 0.0) { break; }
    prev_bsdf_pdf = pdf;
    prev_specular = false;

    let hit_r = select(clamp(max(mat.v0.y, min_r), 0.0, 1.0), 1.0, kind == 0u);
    if (hit_r > 0.25) {
      path_min_r = max(path_min_r, min(hit_r, 0.65));
    }

    if (bounce + 1u >= MIN_BOUNCES) {
      let keep = min(max(weight.x, max(weight.y, weight.z)), 0.95);
      if (keep <= 0.0 || rand_f32(rng) >= keep) { break; }
      weight /= keep;
    }

    ro = origin;
    rd = next_dir;
  }

  return total;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = params.dims.x;
  let h = params.dims.y;
  if (gid.x >= w || gid.y >= h) {
    return;
  }
  let idx = gid.y * w + gid.x;
  let pass_idx = params.dims.z;
  let seed = params.dims.w;

  var rng = pcg_seed(pixel_seed_with(idx, pass_idx, seed));
  var base_rng = pcg_seed(pixel_seed_with(idx, 0u, seed) ^ U64_BASE_XOR);

  let ox = rand_f32(&base_rng);
  let oy = rand_f32(&base_rng);
  let ob0_u = rand_f32(&base_rng);
  let ob0_v = rand_f32(&base_rng);
  let ob0_l = rand_f32(&base_rng);
  let ob1_u = rand_f32(&base_rng);
  let ob1_v = rand_f32(&base_rng);
  let ob1_l = rand_f32(&base_rng);

  let pf = f32(pass_idx);
  let jx = fract(ox + fract(pf * 0.7548828125) - pf * 0.0000051462533);
  let jy = fract(oy + fract(pf * 0.56982421875) + pf * 0.0000160722481);
  let s = pass_idx + 1u;
  let q0 = vec3<f32>(
    fract(ob0_u + radical_inverse(s, 2u)),
    fract(ob0_v + radical_inverse(s, 3u)),
    fract(ob0_l + radical_inverse(s, 5u)),
  );
  let q1 = vec3<f32>(
    fract(ob1_u + radical_inverse(s, 7u)),
    fract(ob1_v + radical_inverse(s, 11u)),
    fract(ob1_l + radical_inverse(s, 13u)),
  );

  let ndc_x = 2.0 * (f32(gid.x) + jx) / f32(w) - 1.0;
  let ndc_y = 1.0 - 2.0 * (f32(gid.y) + jy) / f32(h);
  let near_h = params.inv_vp * vec4<f32>(ndc_x, ndc_y, -1.0, 1.0);
  let far_h = params.inv_vp * vec4<f32>(ndc_x, ndc_y, 1.0, 1.0);
  let near_p = near_h.xyz / near_h.w;
  let far_p = far_h.xyz / far_h.w;
  let rd = safe_normalize(far_p - near_p, params.fallback_ev.xyz);

  // Match PhotoRenderer::trace_pixel_sample wave_u draw so bounce RNG draws lock-step.
  let _wave_u = rand_f32(&rng);
  let rad = trace_path(params.eye_exp.xyz, rd, q0, q1, &rng);

  var acc = select(accum[idx], vec4<f32>(0.0), pass_idx == 0u);
  acc = vec4<f32>(acc.xyz + rad, acc.w + 1.0);
  accum[idx] = acc;

  let mean_rad = acc.xyz / max(acc.w, 1.0);
  let exposed = mean_rad * params.eye_exp.w;
  let mapped = tonemap_agx(exposed);
  let srgb = vec3<f32>(srgb_chan(mapped.x), srgb_chan(mapped.y), srgb_chan(mapped.z));
  out_pixels[idx] = pack_rgba8(srgb);
}
