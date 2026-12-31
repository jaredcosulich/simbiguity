// Production WebGPU WGSL compute path tracer for simbiguity Photo Mode.
//
// Mirrors crates/simbiguity-render/src/trace/{photo,integrator,bsdf,vndf,subsurface}.rs,
// brdf.rs, brdf_layers.rs, ltc.rs, and tonemap.rs across all 9 Bsdf variants
// (Lambert, Ggx, Dielectric, Clearcoat, Sheen, AnisoGgx, Layered, Spectral,
// Subsurface random-walk) using <= 8 storage buffers and zero optional WebGPU
// features.

const PI: f32 = 3.141592653589793;
const TWO_PI: f32 = 6.283185307179586;
const INV_PI: f32 = 0.3183098861837907;
const EPSILON: f32 = 1e-4;
const WALK_EPS: f32 = 1e-6;
const MAX_DISTANCE: f32 = 1e6;
const MIN_ROUGHNESS: f32 = 0.045;
const DIELECTRIC_F0: f32 = 0.04;
const SMOOTH_DIELECTRIC: f32 = 0.025;
const MAX_BOUNCES: u32 = 12u;
const MIN_BOUNCES: u32 = 3u;
const MICROFACET_MAX_BOUNCES: u32 = 16u;
const MAX_WALK_STEPS: u32 = 1024u;
const FRESNEL_LUT_SAMPLES: u32 = 64u;
const IES_SAMPLES: u32 = 192u;
const SPECTRAL_SAMPLES: u32 = 81u;
const SPECTRAL_STRIDE: u32 = 7u;
const SPECTRAL_START_NM: f32 = 380.0;
const SPECTRAL_STEP_NM: f32 = 5.0;
const SPECTRAL_RANGE_NM: f32 = 400.0;
const FRAUNHOFER_D_UM: f32 = 0.5893;

struct Params {
  dims: vec4<u32>,          // width, height, pass_index, seed_lo
  counts: vec4<u32>,        // tri_count, bvh_node_count, light_count, area_light_count
  lut_offsets: vec4<u32>,   // ess_off_f32, fresnel_off_f32, ies_off_f32, flags
  eye_exp: vec4<f32>,       // eye.xyz, exposure_scale
  fallback_ev: vec4<f32>,   // fallback_dir.xyz, ev100
  sky_pad: vec4<f32>,       // sky.rgb, indirect_cap
  inv_vp: mat4x4<f32>,
  spectral: vec4<u32>,      // spectral_off_f32, spectral_mode (0=Rgb, 1=Hero), fixed_lambda_bits, 0
  caustic_mat: mat4x4<f32>, // col 0/1 light-space uv, col 2 sun+w_emit, col 3.x active (>0.5)
};

struct BvhNode {
  bmin: vec3<f32>,
  left_or_start: u32,
  bmax: vec3<f32>,
  right_or_count: u32,
};

struct Triangle {
  p0_mat: vec4<f32>,   // p0.xyz, mat_idx (bitcast u32)
  e1_flg: vec4<f32>,   // e1.xyz, flags (bit 0 = casts_shadow, bit 1 = has_alpha_mask, bits 2..32 = 10x3-bit barycentric alpha)
  e2_idx: vec4<f32>,   // e2.xyz, orig_idx (bitcast u32)
  n0: vec4<f32>,       // n0.xyz, tangent.x
  n1: vec4<f32>,       // n1.xyz, tangent.y
  n2: vec4<f32>,       // n2.xyz, tangent.z
  face_n: vec4<f32>,   // face_normal.xyz, bitangent_sign (+1/-1, 0 = auto)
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
@group(0) @binding(9) var caustic_map: texture_2d<f32>;
@group(0) @binding(10) var caustic_sampler: sampler;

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
  return v / sqrt(len2);
}

fn exact_normalize(v: vec3<f32>) -> vec3<f32> {
  return v / sqrt(dot(v, v));
}

// Full 23-bit (sin(2*PI*u), cos(2*PI*u)) avoiding Vulkan/SwiftShader fast-trig error.
fn sincos_turns(u: f32) -> vec2<f32> {
  let t = fract(u);
  let kf = floor(t * 4.0 + 0.5);
  let x = (t * 4.0 - kf) * (0.5 * PI);
  let x2 = x * x;
  let s = x * (1.0 + x2 * (-0.16666667 + x2 * (0.0083333315 + x2 * (-0.0001984090 + x2 * 0.0000027526))));
  let c = 1.0 + x2 * (-0.5 + x2 * (0.041666668 + x2 * (-0.0013888889 + x2 * 0.0000248016)));
  let q = u32(kf) & 3u;
  if (q == 0u) { return vec2<f32>(s, c); }
  if (q == 1u) { return vec2<f32>(c, -s); }
  if (q == 2u) { return vec2<f32>(-s, -c); }
  return vec2<f32>(-c, s);
}

struct Basis {
  t: vec3<f32>,
  b: vec3<f32>,
};

fn build_basis(n: vec3<f32>) -> Basis {
  let helper = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.x) < 0.9);
  let t = safe_normalize(cross(n, helper), vec3<f32>(0.0, 0.0, 1.0));
  let b = cross(n, t);
  return Basis(t, b);
}

fn rotate_tangent(t: vec3<f32>, b: vec3<f32>, rotation: f32) -> Basis {
  if (abs(rotation) <= 1e-7) {
    return Basis(t, b);
  }
  let sr = sin(rotation);
  let cr = cos(rotation);
  return Basis(t * cr + b * sr, b * cr - t * sr);
}

// --- Ray / BVH intersection ---

struct Hit {
  hit: bool,
  t: f32,
  point: vec3<f32>,
  normal: vec3<f32>,
  geo_normal: vec3<f32>,
  tangent: vec3<f32>,
  bitangent: vec3<f32>,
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

  var stack_idx: array<u32, 64>;
  var stack_t: array<f32, 64>;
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

  let bas = build_basis(normal);
  var tangent = bas.t;
  var bitangent = bas.b;
  let raw_t = vec3<f32>(tri.n0.w, tri.n1.w, tri.n2.w);
  let b_sign = tri.face_n.w;
  if (dot(raw_t, raw_t) > 0.25 && abs(b_sign) > 0.5) {
    let ortho = raw_t - normal * dot(normal, raw_t);
    if (dot(ortho, ortho) > 1e-12) {
      tangent = exact_normalize(ortho);
      bitangent = cross(normal, tangent) * select(1.0, -1.0, b_sign < 0.0);
    }
  }

  res.hit = true;
  res.t = best_t;
  res.point = ro + rd * best_t;
  res.normal = normal;
  res.geo_normal = geo_normal;
  res.tangent = tangent;
  res.bitangent = bitangent;
  res.front_face = front_face;
  res.mat_idx = bitcast<u32>(tri.p0_mat.w);
  return res;
}

fn occluded_scene_inner(ro: vec3<f32>, rd: vec3<f32>, max_t: f32, skip_transmissive: bool) -> bool {
  if (max_t <= EPSILON || params.counts.y == 0u) {
    return false;
  }
  let inv_d = safe_inv_dir(rd);
  let root = bvh_nodes[0u];
  if (slab_hit(root.bmin, root.bmax, ro, inv_d, max_t) < 0.0) {
    return false;
  }

  var stack_idx: array<u32, 64>;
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
        if (skip_transmissive) {
          let mat_idx = bitcast<u32>(tri.p0_mat.w);
          if (u32(round(materials[mat_idx].v0.x)) == 2u) {
            continue;
          }
        }
        let th = intersect_triangle_mt(ro, rd, tri, EPSILON, max_t);
        if (th.hit && triangle_alpha_passes(tri, th.u, th.v)) {
          return true;
        }
      }
    } else {
      let left = node.left_or_start;
      let right = node.right_or_count;
      let ln = bvh_nodes[left];
      let rn = bvh_nodes[right];
      if (slab_hit(ln.bmin, ln.bmax, ro, inv_d, max_t) >= 0.0 && sp < 64u) {
        stack_idx[sp] = left;
        sp += 1u;
      }
      if (slab_hit(rn.bmin, rn.bmax, ro, inv_d, max_t) >= 0.0 && sp < 64u) {
        stack_idx[sp] = right;
        sp += 1u;
      }
    }
  }
  return false;
}

fn occluded_scene(ro: vec3<f32>, rd: vec3<f32>, max_t: f32) -> bool {
  return occluded_scene_inner(ro, rd, max_t, false);
}

fn occluded_opaque_scene(ro: vec3<f32>, rd: vec3<f32>, max_t: f32) -> bool {
  return occluded_scene_inner(ro, rd, max_t, true);
}

fn sample_caustic_ratio(world_pt: vec3<f32>) -> vec3<f32> {
  if (params.caustic_mat[3].x <= 0.5) {
    return vec3<f32>(1.0);
  }
  let cu = dot(world_pt, params.caustic_mat[0].xyz) + params.caustic_mat[0].w;
  let cv = dot(world_pt, params.caustic_mat[1].xyz) + params.caustic_mat[1].w;
  if (cu < 0.0 || cu > 1.0 || cv < 0.0 || cv > 1.0) {
    return vec3<f32>(1.0);
  }
  return textureSampleLevel(caustic_map, caustic_sampler, vec2<f32>(cu, cv), 0.0).rgb;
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

// --- Hero-wavelength spectral tables & uplift (Wilkie et al. 2014) ---

struct SpectralSample {
  obs: vec3<f32>,
  basis: vec3<f32>,
  d65: f32,
};

struct HeroCtx {
  enabled: bool,
  fixed_nm: bool,
  lambdas: vec3<f32>,
  b0: vec3<f32>,
  b1: vec3<f32>,
  b2: vec3<f32>,
  d65: vec3<f32>,
};

fn spectral_sample(nm: f32) -> SpectralSample {
  let base = params.spectral.x;
  let t = clamp((nm - SPECTRAL_START_NM) / SPECTRAL_STEP_NM, 0.0, f32(SPECTRAL_SAMPLES - 1u));
  let i0 = min(u32(floor(t)), SPECTRAL_SAMPLES - 1u);
  let i1 = min(i0 + 1u, SPECTRAL_SAMPLES - 1u);
  let f = t - f32(i0);
  let o0 = base + i0 * SPECTRAL_STRIDE;
  let o1 = base + i1 * SPECTRAL_STRIDE;
  let obs0 = vec3<f32>(luts[o0], luts[o0 + 1u], luts[o0 + 2u]);
  let obs1 = vec3<f32>(luts[o1], luts[o1 + 1u], luts[o1 + 2u]);
  let bas0 = vec3<f32>(luts[o0 + 3u], luts[o0 + 4u], luts[o0 + 5u]);
  let bas1 = vec3<f32>(luts[o1 + 3u], luts[o1 + 4u], luts[o1 + 5u]);
  let d0 = luts[o0 + 6u];
  let d1 = luts[o1 + 6u];
  return SpectralSample(mix(obs0, obs1, f), mix(bas0, bas1, f), mix(d0, d1, f));
}

fn hero_wavelengths(u_in: f32) -> vec3<f32> {
  let u0 = fract(u_in);
  let u1_raw = u0 + (1.0 / 3.0);
  let u1 = select(u1_raw, u1_raw - 1.0, u1_raw >= 1.0);
  let u2_raw = u0 + (2.0 / 3.0);
  let u2 = select(u2_raw, u2_raw - 1.0, u2_raw >= 1.0);
  return vec3<f32>(
    SPECTRAL_START_NM + SPECTRAL_RANGE_NM * u0,
    SPECTRAL_START_NM + SPECTRAL_RANGE_NM * u1,
    SPECTRAL_START_NM + SPECTRAL_RANGE_NM * u2,
  );
}

fn make_hero_ctx(wave_u: f32) -> HeroCtx {
  if (params.spectral.y == 0u) {
    return HeroCtx(
      false,
      false,
      vec3<f32>(589.3),
      vec3<f32>(1.0, 0.0, 0.0),
      vec3<f32>(0.0, 1.0, 0.0),
      vec3<f32>(0.0, 0.0, 1.0),
      vec3<f32>(1.0),
    );
  }
  if (params.spectral.z != 0u) {
    let nm = bitcast<f32>(params.spectral.z);
    let s = spectral_sample(nm);
    return HeroCtx(true, true, vec3<f32>(nm), s.basis, s.basis, s.basis, vec3<f32>(s.d65));
  }
  let lam = hero_wavelengths(wave_u);
  let s0 = spectral_sample(lam.x);
  let s1 = spectral_sample(lam.y);
  let s2 = spectral_sample(lam.z);
  return HeroCtx(true, false, lam, s0.basis, s1.basis, s2.basis, vec3<f32>(s0.d65, s1.d65, s2.d65));
}

fn lift_refl(rgb: vec3<f32>, hero: HeroCtx) -> vec3<f32> {
  if (!hero.enabled) { return rgb; }
  return vec3<f32>(dot(rgb, hero.b0), dot(rgb, hero.b1), dot(rgb, hero.b2));
}

fn lift_emit(rgb: vec3<f32>, hero: HeroCtx) -> vec3<f32> {
  if (!hero.enabled) { return rgb; }
  return vec3<f32>(dot(rgb, hero.b0), dot(rgb, hero.b1), dot(rgb, hero.b2)) * hero.d65;
}

fn dispersed_ior(ior_d: f32, b_um2: f32, wavelength_nm: f32) -> f32 {
  if (b_um2 <= 0.0) { return ior_d; }
  let lam_um = max(wavelength_nm * 1e-3, 1e-3);
  let inv_d2 = 1.0 / (FRAUNHOFER_D_UM * FRAUNHOFER_D_UM);
  return max(1.0, ior_d + b_um2 * (1.0 / (lam_um * lam_um) - inv_d2));
}

// --- BRDF, Anisotropic GGX & Fresnel ---

fn alpha_from_roughness(r: f32) -> f32 {
  let rc = clamp(r, MIN_ROUGHNESS, 1.0);
  return rc * rc;
}

fn aniso_alphas(a: f32, anisotropy: f32) -> vec2<f32> {
  let k = clamp(anisotropy, -1.0, 1.0);
  let fl = MIN_ROUGHNESS * MIN_ROUGHNESS;
  return vec2<f32>(max(a * (1.0 + k), fl), max(a * (1.0 - k), fl));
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

fn ggx_d_aniso(n_dot_h: f32, t_dot_h: f32, b_dot_h: f32, at: f32, ab: f32) -> f32 {
  let a2 = at * ab;
  let x = ab * t_dot_h;
  let y = at * b_dot_h;
  let z = a2 * n_dot_h;
  let d = x * x + y * y + z * z;
  if (d <= 1e-20) { return 0.0; }
  return (a2 * a2 * a2) / (PI * d * d);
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

fn smith_g1_aniso(v: vec3<f32>, n: vec3<f32>, t: vec3<f32>, b: vec3<f32>, at: f32, ab: f32) -> f32 {
  let nv = dot(n, v);
  if (nv <= 0.0) { return 0.0; }
  let tv = at * dot(t, v);
  let bv = ab * dot(b, v);
  let a2_tan2 = (tv * tv + bv * bv) / max(nv * nv, 1e-12);
  let lam = 0.5 * (-1.0 + sqrt(1.0 + a2_tan2));
  return 1.0 / (1.0 + lam);
}

fn visibility_ggx(n_dot_v: f32, n_dot_l: f32, a: f32) -> f32 {
  let a2 = a * a;
  let gv = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
  let gl = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
  return 0.5 / max(gv + gl, 1e-12);
}

fn smith_v_aniso(
  n_dot_v: f32,
  n_dot_l: f32,
  t_dot_v: f32,
  b_dot_v: f32,
  t_dot_l: f32,
  b_dot_l: f32,
  at: f32,
  ab: f32,
) -> f32 {
  let tv = at * t_dot_v;
  let bv = ab * b_dot_v;
  let tl = at * t_dot_l;
  let bl = ab * b_dot_l;
  let gv = n_dot_l * sqrt(tv * tv + bv * bv + n_dot_v * n_dot_v);
  let gl = n_dot_v * sqrt(tl * tl + bl * bl + n_dot_l * n_dot_l);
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
  let h = exact_normalize(hl);
  let nh = clamp(dot(n, h), 0.0, 1.0);
  return smith_g1(nv, a) * ggx_d(nh, a) / (4.0 * nv);
}

fn ggx_vndf_aniso_pdf(
  n: vec3<f32>,
  t: vec3<f32>,
  b: vec3<f32>,
  v: vec3<f32>,
  l: vec3<f32>,
  at: f32,
  ab: f32,
) -> f32 {
  let nv = dot(n, v);
  let nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) { return 0.0; }
  let hl = v + l;
  if (dot(hl, hl) <= 1e-20) { return 0.0; }
  let h = exact_normalize(hl);
  let nh = clamp(dot(n, h), 0.0, 1.0);
  let d = ggx_d_aniso(nh, dot(t, h), dot(b, h), at, ab);
  return smith_g1_aniso(v, n, t, b, at, ab) * d / (4.0 * nv);
}

fn sample_ggx_vndf_aniso(
  n: vec3<f32>,
  t: vec3<f32>,
  b: vec3<f32>,
  v: vec3<f32>,
  at: f32,
  ab: f32,
  u1: f32,
  u2: f32,
) -> vec3<f32> {
  let ve = vec3<f32>(dot(v, t), dot(v, b), dot(v, n));
  if (ve.z <= 0.0) { return n; }
  let vh = safe_normalize(vec3<f32>(at * ve.x, ab * ve.y, ve.z), vec3<f32>(0.0, 0.0, 1.0));
  let lensq = vh.x * vh.x + vh.y * vh.y;
  let t1 = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-vh.y, vh.x, 0.0) / sqrt(lensq), lensq > 1e-12);
  let t2 = cross(vh, t1);
  let r = sqrt(clamp(u1, 0.0, 1.0 - 1e-6));
  let sc = sincos_turns(u2);
  let p1 = r * sc.y;
  var p2 = r * sc.x;
  let s = 0.5 * (1.0 + vh.z);
  p2 = (1.0 - s) * sqrt(max(0.0, 1.0 - p1 * p1)) + s * p2;
  let pz = sqrt(max(0.0, 1.0 - p1 * p1 - p2 * p2));
  let nh = t1 * p1 + t2 * p2 + vh * pz;
  let ne = safe_normalize(vec3<f32>(at * nh.x, ab * nh.y, max(0.0, nh.z)), vec3<f32>(0.0, 0.0, 1.0));
  return safe_normalize(t * ne.x + b * ne.y + n * ne.z, n);
}

fn sample_ggx_vndf(n: vec3<f32>, v: vec3<f32>, a: f32, u1: f32, u2: f32) -> vec3<f32> {
  let bas = build_basis(n);
  return sample_ggx_vndf_aniso(n, bas.t, bas.b, v, a, a, u1, u2);
}

fn cosine_hemisphere(n: vec3<f32>, u1: f32, u2: f32) -> vec3<f32> {
  let r = sqrt(clamp(u1, 0.0, 1.0));
  let sc = sincos_turns(u2);
  let z = sqrt(max(0.0, 1.0 - u1));
  let bas = build_basis(n);
  return safe_normalize(bas.t * (r * sc.y) + bas.b * (r * sc.x) + n * z, n);
}

fn uniform_hemisphere(n: vec3<f32>, u1: f32, u2: f32) -> vec3<f32> {
  let sin_t = sqrt(max(0.0, 1.0 - u1 * u1));
  let sc = sincos_turns(u2);
  let bas = build_basis(n);
  return safe_normalize(bas.t * (sin_t * sc.y) + bas.b * (sin_t * sc.x) + n * u1, n);
}

fn eval_bsdf(
  mat: Material,
  n: vec3<f32>,
  t: vec3<f32>,
  b: vec3<f32>,
  v: vec3<f32>,
  l: vec3<f32>,
  min_r: f32,
  hero: HeroCtx,
) -> vec3<f32> {
  let nv = dot(n, v);
  let nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) { return vec3<f32>(0.0); }
  let kind = u32(round(mat.v0.x));
  if (kind == 0u) {
    return lift_refl(mat.v1.xyz, hero) * INV_PI;
  }
  if (kind == 2u || kind == 8u) {
    let r = clamp(mat.v0.y, 0.0, 1.0);
    if (r <= SMOOTH_DIELECTRIC) { return vec3<f32>(0.0); }
    let ior = mat.v0.w;
    if (kind == 8u && ior <= 1.0 + 1e-6) { return vec3<f32>(0.0); }
    let hl = v + l;
    if (dot(hl, hl) <= 1e-20) { return vec3<f32>(0.0); }
    let h = exact_normalize(hl);
    let nh = clamp(dot(n, h), 0.0, 1.0);
    let vh = clamp(dot(v, h), 0.0, 1.0);
    let a = max(r * r, 1e-6);
    let f = fresnel_dielectric_exact(vh, 1.0, ior);
    let val = ggx_d(nh, a) * visibility_ggx(nv, nl, a) * f;
    return vec3<f32>(val);
  }
  let hl = v + l;
  if (dot(hl, hl) <= 1e-20) { return vec3<f32>(0.0); }
  let h = exact_normalize(hl);
  let nh = clamp(dot(n, h), 0.0, 1.0);
  let vh = clamp(dot(v, h), 0.0, 1.0);
  let r_raw = max(mat.v0.y, min_r);
  let r = clamp(r_raw, MIN_ROUGHNESS, 1.0);
  let a = r * r;
  let metallic = clamp(mat.v0.z, 0.0, 1.0);
  let color = lift_refl(mat.v1.xyz, hero);
  let df0 = dielectric_f0(mat.v0.w);
  let f0 = mix(vec3<f32>(df0), color, metallic);
  var f = schlick_f(f0, vh);
  if (mat.v7.x >= 0.0) {
    let f_rgb = sample_fresnel_lut(u32(round(mat.v7.x)), vh);
    f = select(f_rgb, clamp(lift_refl(f_rgb, hero), vec3<f32>(0.0), vec3<f32>(1.0)), hero.enabled);
  }
  var dv = 0.0;
  let aniso = mat.v6.x;
  if (abs(aniso) > 1e-6) {
    let rot = rotate_tangent(t, b, mat.v6.y);
    let ab = aniso_alphas(a, aniso);
    let d_a = ggx_d_aniso(nh, dot(rot.t, h), dot(rot.b, h), ab.x, ab.y);
    let v_a = smith_v_aniso(
      nv, nl,
      dot(rot.t, v), dot(rot.b, v),
      dot(rot.t, l), dot(rot.b, l),
      ab.x, ab.y,
    );
    dv = d_a * v_a;
  } else {
    dv = ggx_d(nh, a) * visibility_ggx(nv, nl, a);
  }
  var ms = vec3<f32>(1.0);
  if (mat.v6.z > 0.5) {
    let e_ss = sample_ess_lut(nv, r);
    ms = vec3<f32>(1.0) + f0 * (1.0 / e_ss - 1.0);
  }
  let diff = color * ((1.0 - metallic) * INV_PI);
  var out = (vec3<f32>(1.0) - f) * diff + (dv * ms) * f;

  let sheen_rgb = mat.v3.xyz;
  if (max(sheen_rgb.x, max(sheen_rgb.y, sheen_rgb.z)) > 0.0) {
    let sheen = select(sheen_rgb, clamp(lift_refl(sheen_rgb, hero), vec3<f32>(0.0), vec3<f32>(1.0)), hero.enabled);
    let sheen_max = max(sheen.x, max(sheen.y, sheen.z));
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

fn pdf_bsdf(
  mat: Material,
  n: vec3<f32>,
  t: vec3<f32>,
  b: vec3<f32>,
  v: vec3<f32>,
  l: vec3<f32>,
  min_r: f32,
) -> f32 {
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
    let a = alpha_from_roughness(max(mat.v0.y, min_r));
    let aniso = mat.v6.x;
    if (abs(aniso) > 1e-6) {
      let rot = rotate_tangent(t, b, mat.v6.y);
      let ab = aniso_alphas(a, aniso);
      pdf += probs.z * ggx_vndf_aniso_pdf(n, rot.t, rot.b, v, l, ab.x, ab.y);
    } else {
      pdf += probs.z * ggx_vndf_pdf(n, v, l, a);
    }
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
    unit[i] = clipped[i] / sqrt(len2);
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

fn srgb_u8_to_linear(v: f32) -> f32 {
  let s = v / 255.0;
  if (s <= 0.04045) { return s / 12.92; }
  return pow((s + 0.055) / 1.055, 2.4);
}

fn sample_projector_tex(base: u32, w: u32, h: u32, is_srgb: bool, uv: vec2<f32>) -> vec3<f32> {
  let fw = f32(w);
  let fh = f32(h);
  let fx = clamp(uv.x * fw - 0.5, 0.0, fw - 1.0);
  let fy = clamp(uv.y * fh - 0.5, 0.0, fh - 1.0);
  let x0 = u32(floor(fx));
  let y0 = u32(floor(fy));
  let x1 = min(x0 + 1u, w - 1u);
  let y1 = min(y0 + 1u, h - 1u);
  let tx = fx - f32(x0);
  let ty = fy - f32(y0);

  // Texels are packed as `0x3f000000 | r | (g << 8) | (b << 16)` (normal finite f32 in [0.5, 2)).
  let p00 = bitcast<u32>(luts[base + y0 * w + x0]);
  let p10 = bitcast<u32>(luts[base + y0 * w + x1]);
  let p01 = bitcast<u32>(luts[base + y1 * w + x0]);
  let p11 = bitcast<u32>(luts[base + y1 * w + x1]);

  var c00 = vec3<f32>(f32(p00 & 255u), f32((p00 >> 8u) & 255u), f32((p00 >> 16u) & 255u));
  var c10 = vec3<f32>(f32(p10 & 255u), f32((p10 >> 8u) & 255u), f32((p10 >> 16u) & 255u));
  var c01 = vec3<f32>(f32(p01 & 255u), f32((p01 >> 8u) & 255u), f32((p01 >> 16u) & 255u));
  var c11 = vec3<f32>(f32(p11 & 255u), f32((p11 >> 8u) & 255u), f32((p11 >> 16u) & 255u));
  if (is_srgb) {
    c00 = vec3<f32>(srgb_u8_to_linear(c00.x), srgb_u8_to_linear(c00.y), srgb_u8_to_linear(c00.z));
    c10 = vec3<f32>(srgb_u8_to_linear(c10.x), srgb_u8_to_linear(c10.y), srgb_u8_to_linear(c10.z));
    c01 = vec3<f32>(srgb_u8_to_linear(c01.x), srgb_u8_to_linear(c01.y), srgb_u8_to_linear(c01.z));
    c11 = vec3<f32>(srgb_u8_to_linear(c11.x), srgb_u8_to_linear(c11.y), srgb_u8_to_linear(c11.z));
  } else {
    let inv = 1.0 / 255.0;
    c00 *= inv;
    c10 *= inv;
    c01 *= inv;
    c11 *= inv;
  }
  let top = mix(c00, c10, tx);
  let bot = mix(c01, c11, tx);
  return mix(top, bot, ty);
}

fn projected_light_color(light: Light, hit_pt: vec3<f32>) -> vec3<f32> {
  let axis = light.v2.xyz;
  let tw = light.v2.w;
  let th = light.v3.x;
  if (tw <= 0.0 || th <= 0.0) { return vec3<f32>(0.0); }
  let raw_r = cross(axis, vec3<f32>(0.0, 1.0, 0.0));
  let r2 = dot(raw_r, raw_r);
  if (r2 <= 1e-18) { return vec3<f32>(0.0); }
  let right = raw_r * inverseSqrt(r2);
  let up = cross(right, axis);
  let q = hit_pt - light.v0.xyz;
  let z = dot(q, axis);
  if (z <= 0.0) { return vec3<f32>(0.0); }
  let uv = vec2<f32>(0.5 + 0.5 * dot(q, right) / (z * tw), 0.5 + 0.5 * dot(q, up) / (z * th));
  if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) { return vec3<f32>(0.0); }
  let tex_w = u32(round(light.v3.z));
  let tex_h = u32(round(light.v3.w));
  let rel_off = u32(round(light.v4.y));
  if (tex_w == 0u || tex_h == 0u || rel_off == 0u) { return vec3<f32>(1.0); }
  let base = params.spectral.x + rel_off;
  let is_srgb = light.v4.w > 0.5;
  let blur = light.v3.y;
  if (blur <= 0.0) {
    return sample_projector_tex(base, tex_w, tex_h, is_srgb, uv);
  }
  let rad = vec2<f32>(blur, blur * tw / th);
  var sum = sample_projector_tex(base, tex_w, tex_h, is_srgb, uv);
  for (var k = 0; k < 6; k += 1) {
    let a = f32(k) * 1.0471976;
    let d = vec2<f32>(cos(a), sin(a));
    sum += sample_projector_tex(base, tex_w, tex_h, is_srgb, uv + d * rad * 0.5);
    let a2 = a + 0.5235988;
    sum += sample_projector_tex(base, tex_w, tex_h, is_srgb, uv + vec2<f32>(cos(a2), sin(a2)) * rad);
  }
  return sum / 13.0;
}

fn eval_direct_analytic(
  mat: Material,
  hit_pt: vec3<f32>,
  origin: vec3<f32>,
  n: vec3<f32>,
  t: vec3<f32>,
  b: vec3<f32>,
  v: vec3<f32>,
  min_r: f32,
  hero: HeroCtx,
) -> vec3<f32> {
  var out = vec3<f32>(0.0);
  let n_lights = params.counts.z;
  for (var li = 0u; li < n_lights; li += 1u) {
    let light = lights[li];
    let kind = u32(round(light.v0.w));
    var col = lift_emit(light.v1.xyz, hero);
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
    } else if (kind == 6u) {
      let proj_rgb = projected_light_color(light, hit_pt);
      if (proj_rgb.x > 0.0 || proj_rgb.y > 0.0 || proj_rgb.z > 0.0) {
        e = intensity * nl / (dist * dist) * range_window(dist, range);
        col = col * lift_refl(proj_rgb, hero);
      }
    }

    if (e > 0.0 && light.v4.z > 0.5) {
      let ies_idx = u32(round(light.v4.z)) - 1u;
      let from_light = -l_dir;
      let cos_theta = clamp(dot(from_light, light.v2.xyz), -1.0, 1.0);
      e *= sample_ies_table(ies_idx, acos(cos_theta));
    }

    if (e <= 0.0) { continue; }
    var caustic_ratio = vec3<f32>(1.0);
    if (kind == 0u && params.caustic_mat[3].x > 0.5) {
      if (occluded_opaque_scene(origin, l_dir, max(dist - EPSILON, 0.0))) { continue; }
      caustic_ratio = sample_caustic_ratio(hit_pt);
    } else {
      if (occluded_scene(origin, l_dir, max(dist - EPSILON, 0.0))) { continue; }
    }
    let f = eval_bsdf(mat, n, t, b, v, l_dir, min_r, hero);
    out += f * (e * col * caustic_ratio);
  }
  return out;
}

// --- Spherical MIS Area Lights (matches TraceScene::area_lights) ---

fn balance_heuristic(pdf_a: f32, pdf_b: f32) -> f32 {
  let s = pdf_a + pdf_b;
  return select(0.0, pdf_a / s, s > 0.0);
}

fn intersect_sphere_light(al: AreaLight, ro: vec3<f32>, rd: vec3<f32>) -> f32 {
  let f = ro - al.v0.xyz;
  let b = dot(-f, rd);
  let r = al.v0.w;
  let closest = f + b * rd;
  let disc = r * r - dot(closest, closest);
  if (disc < 0.0) { return -1.0; }
  let s = sqrt(disc);
  let t0 = b - s;
  if (t0 > EPSILON) { return t0; }
  let t1 = b + s;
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
  let sin2_max = r2 / d2;
  let cos_max = sqrt(max(0.0, 1.0 - sin2_max));
  return TWO_PI * (sin2_max / (1.0 + cos_max));
}

fn eval_direct_area(
  mat: Material,
  origin: vec3<f32>,
  n: vec3<f32>,
  t: vec3<f32>,
  b: vec3<f32>,
  v: vec3<f32>,
  min_r: f32,
  hero: HeroCtx,
  rng: ptr<function, vec2<u32>>,
) -> vec3<f32> {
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
  let sin2_max = r2 / d2;
  let cos_max = sqrt(max(0.0, 1.0 - sin2_max));
  let one_minus_cos_max = sin2_max / (1.0 + cos_max);
  let omega = TWO_PI * one_minus_cos_max;
  if (omega <= 0.0) { return vec3<f32>(0.0); }
  let u1 = rand_f32(rng);
  let u2 = rand_f32(rng);
  let delta_cos = u1 * one_minus_cos_max;
  let cos_t = 1.0 - delta_cos;
  let sin_t = sqrt(max(0.0, delta_cos * (2.0 - delta_cos)));
  let sc = sincos_turns(u2);
  let bas = build_basis(w);
  let l_dir = safe_normalize(bas.t * (sin_t * sc.y) + bas.b * (sin_t * sc.x) + w * cos_t, w);
  let dist = intersect_sphere_light(al, origin, l_dir);
  if (dist <= 0.0) { return vec3<f32>(0.0); }
  let nl = dot(n, l_dir);
  if (nl <= 0.0 || occluded_scene(origin, l_dir, max(dist - EPSILON, 0.0))) { return vec3<f32>(0.0); }
  let p_light = (1.0 / f32(area_count)) * (1.0 / omega);
  let f = eval_bsdf(mat, n, t, b, v, l_dir, min_r, hero);
  let p_bsdf = pdf_bsdf(mat, n, t, b, v, l_dir, min_r);
  let mis_w = balance_heuristic(p_light, p_bsdf);
  let rw = range_window(dist, al.v1.w);
  let rad = lift_emit(area_light_radiance(al, -l_dir), hero);
  return rad * (mis_w * rw * nl / p_light) * f;
}

// --- Dielectric & Henyey-Greenstein helpers ---

struct DielectricSample {
  valid: bool,
  dir: vec3<f32>,
  transmitted: bool,
};

fn refract_vec(v: vec3<f32>, n: vec3<f32>, eta: f32) -> vec4<f32> {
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
  var wi = v;
  var side = 1.0;
  for (var b = 0u; b < MICROFACET_MAX_BOUNCES; b += 1u) {
    let nn = select(-n, n, side > 0.0);
    let cur_ei = select(eta_t, eta_i, side > 0.0);
    let cur_et = select(eta_i, eta_t, side > 0.0);
    if (dot(nn, wi) <= 0.0) {
      wi = nn;
    }
    let u1 = rand_f32(rng);
    let u2 = rand_f32(rng);
    let h = sample_ggx_vndf(nn, wi, a, u1, u2);
    let vh = dot(wi, h);
    if (vh <= 0.0) {
      wi = nn;
      continue;
    }
    let f = fresnel_dielectric_exact(vh, cur_ei, cur_et);
    if (rand_f32(rng) < f) {
      let refl = h * (2.0 * vh) - wi;
      if (dot(refl, refl) <= 1e-20) {
        wi = nn;
        continue;
      }
      let l = exact_normalize(refl);
      let nl = dot(nn, l);
      if (nl > 0.0 && rand_f32(rng) < smith_g1(nl, a)) {
        out.valid = true;
        out.dir = l;
        out.transmitted = side < 0.0;
        return out;
      }
      wi = -l;
    } else {
      let tr = refract_vec(wi, h, cur_ei / cur_et);
      if (tr.w > 0.5) {
        side = -side;
        let nn2 = select(-n, n, side > 0.0);
        let nl = dot(nn2, tr.xyz);
        if (nl > 0.0 && rand_f32(rng) < smith_g1(nl, a)) {
          out.valid = true;
          out.dir = tr.xyz;
          out.transmitted = side < 0.0;
          return out;
        }
        wi = -tr.xyz;
      } else {
        let refl = h * (2.0 * vh) - wi;
        if (dot(refl, refl) <= 1e-20) {
          wi = nn;
          continue;
        }
        let l = exact_normalize(refl);
        let nl = dot(nn, l);
        if (nl > 0.0 && rand_f32(rng) < smith_g1(nl, a)) {
          out.valid = true;
          out.dir = l;
          out.transmitted = side < 0.0;
          return out;
        }
        wi = -l;
      }
    }
  }
  out.valid = true;
  out.dir = select(-n, n, side > 0.0);
  out.transmitted = side < 0.0;
  return out;
}

fn hg_sample_cos_theta(g_in: f32, u_in: f32) -> f32 {
  let g = clamp(g_in, -0.99, 0.99);
  let u = clamp(u_in, 0.0, 1.0);
  if (abs(g) < 1e-4) {
    return 1.0 - 2.0 * u;
  }
  let s = (1.0 - g * g) / (1.0 - g + 2.0 * g * u);
  return clamp((1.0 + g * g - s * s) / (2.0 * g), -1.0, 1.0);
}

fn hg_sample(g: f32, dir: vec3<f32>, rng: ptr<function, vec2<u32>>) -> vec3<f32> {
  let cos_t = hg_sample_cos_theta(g, rand_f32(rng));
  let sin_t = sqrt(max(0.0, 1.0 - cos_t * cos_t));
  let sc = sincos_turns(rand_f32(rng));
  let bas = build_basis(dir);
  return safe_normalize(bas.t * (sin_t * sc.y) + bas.b * (sin_t * sc.x) + dir * cos_t, dir);
}

// --- AgX Filmic Tonemap & sRGB encode (matches crates/simbiguity-render/src/tonemap.rs) ---

fn filmic_curve(x: f32) -> f32 {
  if (x <= 0.0) { return 0.0; }
  let xc = pow(x, 1.5);
  return xc / (xc + 0.34785576);
}

fn tonemap_agx(rgb: vec3<f32>) -> vec3<f32> {
  // Apply AGX_INSET to unclamped linear sRGB (matching tonemap.rs, composite.frag,
  // and composite.wgsl) so out-of-gamut spectral colours rotate cleanly into the
  // working inset gamut before filmic_curve clamps negative values to 0.
  let inset = vec3<f32>(
    0.842479062 * rgb.x + 0.078433600 * rgb.y + 0.079223745 * rgb.z,
    0.042328242 * rgb.x + 0.878468636 * rgb.y + 0.079166127 * rgb.z,
    0.042375655 * rgb.x + 0.078433600 * rgb.y + 0.879142974 * rgb.z,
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

fn sample_next_bounce_dir(
  mat: Material,
  kind: u32,
  n: vec3<f32>,
  t: vec3<f32>,
  b: vec3<f32>,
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
    let h = sample_ggx_vndf_aniso(n, t, b, v, ca, ca, u1, u2);
    let vh = dot(v, h);
    if (vh <= 0.0) { return vec3<f32>(0.0); }
    let refl = h * (2.0 * vh) - v;
    if (dot(refl, refl) <= 1e-20) { return vec3<f32>(0.0); }
    return exact_normalize(refl);
  }
  if (u_lobe < probs.x + probs.y) {
    return uniform_hemisphere(n, u1, u2);
  }
  if (u_lobe < probs.x + probs.y + probs.z) {
    let a = alpha_from_roughness(max(mat.v0.y, min_r));
    let aniso = mat.v6.x;
    var h = n;
    if (abs(aniso) > 1e-6) {
      let rot = rotate_tangent(t, b, mat.v6.y);
      let ab = aniso_alphas(a, aniso);
      h = sample_ggx_vndf_aniso(n, rot.t, rot.b, v, ab.x, ab.y, u1, u2);
    } else {
      h = sample_ggx_vndf_aniso(n, t, b, v, a, a, u1, u2);
    }
    let vh = dot(v, h);
    if (vh <= 0.0) { return vec3<f32>(0.0); }
    let refl = h * (2.0 * vh) - v;
    if (dot(refl, refl) <= 1e-20) { return vec3<f32>(0.0); }
    return exact_normalize(refl);
  }
  return cosine_hemisphere(n, u1, u2);
}

// --- Volumetric Subsurface Random Walk (Chiang, Kutz & Burley 2016) ---

struct WalkOutcome {
  continued: bool,
  ro: vec3<f32>,
  rd: vec3<f32>,
  prev_bsdf_pdf: f32,
  prev_specular: bool,
};

fn trace_subsurface_walk(
  mat: Material,
  hit: Hit,
  incoming_dir: vec3<f32>,
  origin: vec3<f32>,
  cap: f32,
  hero: HeroCtx,
  weight: ptr<function, vec3<f32>>,
  total: ptr<function, vec3<f32>>,
  rng: ptr<function, vec2<u32>>,
) -> WalkOutcome {
  var out: WalkOutcome;
  out.continued = false;

  if (!hit.front_face) {
    out.continued = true;
    out.ro = hit.point - hit.geo_normal * EPSILON;
    out.rd = incoming_dir;
    out.prev_bsdf_pdf = 0.0;
    out.prev_specular = true;
    return out;
  }

  let n = hit.normal;
  let v = -incoming_dir;
  let ior = mat.v0.w;
  let roughness = mat.v0.y;
  let index_matched = ior <= 1.0 + 1e-6;
  var d = incoming_dir;

  if (!index_matched) {
    if (roughness > SMOOTH_DIELECTRIC) {
      let an = eval_direct_analytic(mat, hit.point, origin, n, hit.tangent, hit.bitangent, v, 0.0, hero);
      *total += (*weight) * an;
    }
    let ds = sample_dielectric(n, v, 1.0, ior, roughness, rng);
    if (!ds.valid) {
      return out;
    }
    if (!ds.transmitted) {
      out.continued = true;
      out.ro = origin;
      out.rd = ds.dir;
      out.prev_bsdf_pdf = 0.0;
      out.prev_specular = true;
      return out;
    }
    d = ds.dir;
  }

  var p = hit.point - hit.geo_normal * 1e-5;
  let sigma_s_raw = max(lift_refl(mat.v5.xyz, hero), vec3<f32>(0.0));
  let sigma_a = max(lift_refl(mat.v4.xyz, hero), vec3<f32>(0.0));
  let sigma_t_raw = sigma_s_raw + sigma_a;
  let sss_g = mat.v5.w;
  let use_similarity = sss_g > 0.85;
  let sigma_s_iso = sigma_s_raw * max(1.0 - sss_g, 1e-6);
  let sigma_t_iso = sigma_s_iso + sigma_a;
  let has_abs = sigma_a.x > 0.0 || sigma_a.y > 0.0 || sigma_a.z > 0.0;

  for (var step = 0u; step < MAX_WALK_STEPS; step += 1u) {
    let iso_step = use_similarity && step >= 4u;
    let sigma_s = select(sigma_s_raw, sigma_s_iso, iso_step);
    let sigma_t = select(sigma_t_raw, sigma_t_iso, iso_step);
    let walk_g = select(sss_g, 0.0, iso_step);
    let exit_hit = intersect_scene(p, d, WALK_EPS, MAX_DISTANCE);
    if (!exit_hit.hit) {
      return out;
    }
    let t_exit = exit_hit.t;
    let w = *weight;
    let a0 = select(0.0, w.x, sigma_t.x > 0.0 && w.x > 0.0);
    let a1 = select(0.0, w.y, sigma_t.y > 0.0 && w.y > 0.0);
    let a2 = select(0.0, w.z, sigma_t.z > 0.0 && w.z > 0.0);
    let w_sum = a0 + a1 + a2;

    var p_ch = vec3<f32>(0.0);
    var t_sample = 1e30;
    if (w_sum > 1e-20) {
      p_ch = vec3<f32>(a0 / w_sum, a1 / w_sum, a2 / w_sum);
      let u_ch = rand_f32(rng);
      var st_ch = sigma_t.x;
      if (u_ch < p_ch.x) {
        st_ch = sigma_t.x;
      } else if (u_ch < p_ch.x + p_ch.y) {
        st_ch = sigma_t.y;
      } else if (p_ch.z > 0.0) {
        st_ch = sigma_t.z;
      } else if (p_ch.y > 0.0) {
        st_ch = sigma_t.y;
      }
      t_sample = -log(max(1.0 - rand_f32(rng), 1e-7)) / max(st_ch, 1e-12);
    }

    if (t_sample < t_exit) {
      p += d * t_sample;
      let tr = exp(-sigma_t * t_sample);
      let pdf = dot(p_ch * sigma_t, tr);
      if (pdf <= 1e-20) {
        *weight = vec3<f32>(0.0);
        return out;
      }
      *weight = (*weight) * (sigma_s * tr / pdf);
      d = hg_sample(walk_g, d, rng);
      let max_w = max((*weight).x, max((*weight).y, (*weight).z));
      if (max_w <= 1e-12) {
        *weight = vec3<f32>(0.0);
        return out;
      }
      if (has_abs && step >= 12u && (max_w < 0.95 || step >= 64u)) {
        let keep = min(max_w, 0.95);
        if (keep <= 0.0 || rand_f32(rng) >= keep) {
          *weight = vec3<f32>(0.0);
          return out;
        }
        *weight /= keep;
      }
    } else {
      if (w_sum > 1e-20) {
        let tr = exp(-sigma_t * t_exit);
        let surv_pdf = dot(p_ch, tr);
        if (surv_pdf <= 1e-20) {
          *weight = vec3<f32>(0.0);
          return out;
        }
        *weight = (*weight) * (tr / surv_pdf);
      }
      let exit_origin = exit_hit.point - exit_hit.geo_normal * EPSILON;
      if (index_matched) {
        out.continued = true;
        out.ro = exit_origin;
        out.rd = d;
        out.prev_bsdf_pdf = 0.0;
        out.prev_specular = true;
        return out;
      }
      let n_in = exit_hit.normal;
      let cos_i = clamp(dot(n_in, -d), 0.0, 1.0);
      let f_int = fresnel_dielectric_exact(cos_i, ior, 1.0);
      if (rand_f32(rng) < f_int) {
        p = exit_hit.point + exit_hit.geo_normal * WALK_EPS;
        d = safe_normalize(n_in * (2.0 * cos_i) + d, n_in);
        continue;
      }
      let n_out = -exit_hit.normal;
      let out_bas = build_basis(n_out);
      var exit_mat: Material;
      exit_mat.v0 = vec4<f32>(0.0, 0.5, 0.0, 1.5);
      exit_mat.v1 = vec4<f32>(1.0, 1.0, 1.0, 0.0);
      exit_mat.v2 = vec4<f32>(0.0);
      exit_mat.v3 = vec4<f32>(0.0, 0.0, 0.0, 0.5);
      exit_mat.v4 = vec4<f32>(0.0);
      exit_mat.v5 = vec4<f32>(0.0);
      exit_mat.v6 = vec4<f32>(0.0, 0.0, 0.0, 1.0);
      exit_mat.v7 = vec4<f32>(-1.0, 0.0, 0.0, 0.0);
      let an = eval_direct_analytic(exit_mat, exit_hit.point, exit_origin, n_out, out_bas.t, out_bas.b, n_out, 0.0, hero);
      let ar = eval_direct_area(exit_mat, exit_origin, n_out, out_bas.t, out_bas.b, n_out, 0.0, hero, rng);
      *total += (*weight) * (an + ar);
      let exit_dir = cosine_hemisphere(n_out, rand_f32(rng), rand_f32(rng));
      let cos_out = max(dot(n_out, exit_dir), 0.0);
      if (cos_out <= 0.0) {
        return out;
      }
      out.continued = true;
      out.ro = exit_origin;
      out.rd = exit_dir;
      out.prev_bsdf_pdf = cos_out * INV_PI;
      out.prev_specular = false;
      return out;
    }
  }

  return out;
}

// --- Path tracer kernel ---

fn trace_path(
  ro_in: vec3<f32>,
  rd_in: vec3<f32>,
  q0: vec3<f32>,
  q1: vec3<f32>,
  hero: HeroCtx,
  rng: ptr<function, vec2<u32>>,
) -> vec3<f32> {
  var ro = ro_in;
  var rd = rd_in;
  var total = vec3<f32>(0.0);
  var weight = vec3<f32>(1.0);
  var prev_bsdf_pdf = 0.0;
  var prev_specular = false;
  var path_min_r = 0.0;
  var in_medium = false;
  var med_sigma_a = vec3<f32>(0.0);
  var hero_only = false;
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
          total += weight * (mis_w * rw) * lift_emit(area_light_radiance(al, -rd), hero);
        }
        break;
      }
    }

    if (!hit.hit) {
      total += weight * lift_emit(params.sky_pad.xyz, hero);
      break;
    }

    if (in_medium) {
      weight *= exp(-med_sigma_a * hit.t);
    }

    let mat = materials[hit.mat_idx];
    let v = -rd;
    let n = hit.normal;
    let t = hit.tangent;
    let b = hit.bitangent;
    let origin = hit.point + hit.geo_normal * EPSILON;
    let cap = select(1e30, indirect_cap, bounce > 0u);
    let emit_on_bounce = bounce == 0u || prev_specular || params.counts.z == 0u || mat.v6.w > 0.5;
    if (emit_on_bounce) {
      add_capped(&total, weight, lift_emit(mat.v2.xyz, hero), cap);
    }

    let kind = u32(round(mat.v0.x));
    if (kind == 0u && max(mat.v1.x, max(mat.v1.y, mat.v1.z)) <= 0.0) {
      break;
    }

    if (kind == 2u) {
      let sigma_a = max(lift_refl(mat.v4.xyz, hero), vec3<f32>(0.0));
      if (bounce == 0u && !hit.front_face && !in_medium) {
        weight *= exp(-sigma_a * hit.t);
      }
      var ior = mat.v0.w;
      var eff_r = select(mat.v0.y, max(mat.v0.y, path_min_r), bounce > 0u && path_min_r > 0.0);
      let dispersion = mat.v4.w;
      if (hero.enabled && dispersion > 0.0 && mat.v0.y <= SMOOTH_DIELECTRIC) {
        if (!hero_only && !hero.fixed_nm) {
          weight = vec3<f32>(weight.x * 3.0, 0.0, 0.0);
          hero_only = true;
        }
        ior = dispersed_ior(ior, dispersion, hero.lambdas.x);
        eff_r = mat.v0.y;
      }
      let eta_i = select(ior, 1.0, hit.front_face);
      let eta_t = select(1.0, ior, hit.front_face);
      if (eff_r > SMOOTH_DIELECTRIC && hit.front_face) {
        let an = eval_direct_analytic(mat, hit.point, origin, n, t, b, v, 0.0, hero);
        add_capped(&total, weight, an, cap);
      }
      let ds = sample_dielectric(n, v, eta_i, eta_t, eff_r, rng);
      if (!ds.valid) { break; }
      if (ds.transmitted) {
        in_medium = hit.front_face;
        med_sigma_a = sigma_a;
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
      let walk = trace_subsurface_walk(mat, hit, rd, origin, cap, hero, &weight, &total, rng);
      if (!walk.continued) { break; }
      ro = walk.ro;
      rd = walk.rd;
      prev_bsdf_pdf = walk.prev_bsdf_pdf;
      prev_specular = walk.prev_specular;
      continue;
    }

    let min_r = select(0.0, path_min_r, bounce > 0u && path_min_r > 0.0);
    let analytic = eval_direct_analytic(mat, hit.point, origin, n, t, b, v, min_r, hero);
    let area = eval_direct_area(mat, origin, n, t, b, v, min_r, hero, rng);
    add_capped(&total, weight, analytic + area, cap);

    let nv = dot(n, v);
    if (nv <= 0.0) { break; }
    let probs = layered_probs(mat, nv);
    let has_qmc = bounce <= 1u;
    let q = select(q1, q0, bounce == 0u);
    var u_lobe = 0.0;
    if (kind != 0u && !(probs.x == 0.0 && probs.y == 0.0 && probs.z >= 1.0)) {
      if (has_qmc) {
        u_lobe = q.z;
      } else {
        u_lobe = rand_f32(rng);
      }
    }
    var u1 = 0.0;
    var u2 = 0.0;
    let is_sheen = kind != 0u && u_lobe >= probs.x && u_lobe < probs.x + probs.y;
    if (is_sheen || !has_qmc) {
      u1 = rand_f32(rng);
      u2 = rand_f32(rng);
    } else {
      u1 = q.x;
      u2 = q.y;
    }
    let next_dir = sample_next_bounce_dir(mat, kind, n, t, b, v, probs, min_r, u1, u2, u_lobe);

    let nl = dot(n, next_dir);
    if (nl <= 0.0) { break; }
    let pdf = pdf_bsdf(mat, n, t, b, v, next_dir, min_r);
    if (pdf <= 1e-12) { break; }
    let f = eval_bsdf(mat, n, t, b, v, next_dir, min_r, hero);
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

  if (hero.enabled) {
    let w0 = spectral_sample(hero.lambdas.x).obs;
    if (hero.fixed_nm) {
      return w0 * ((total.x + total.y + total.z) * (1.0 / 3.0));
    }
    let w1 = spectral_sample(hero.lambdas.y).obs;
    let w2 = spectral_sample(hero.lambdas.z).obs;
    return (w0 * total.x + w1 * total.y + w2 * total.z) * (1.0 / 3.0);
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

  // Match PhotoRenderer::trace_pixel_sample wave_u draw so all bounce RNG draws lock-step.
  let wave_u = (f32(pass_idx % 4u) + rand_f32(&rng)) * 0.25;
  let hero = make_hero_ctx(wave_u);
  let rad = trace_path(params.eye_exp.xyz, rd, q0, q1, hero, &rng);

  var acc = select(accum[idx], vec4<f32>(0.0), pass_idx == 0u);
  acc = vec4<f32>(acc.xyz + rad, acc.w + 1.0);
  accum[idx] = acc;

  let mean_rad = acc.xyz / max(acc.w, 1.0);
  let exposed = mean_rad * params.eye_exp.w;
  let mapped = tonemap_agx(exposed);
  let srgb = vec3<f32>(srgb_chan(mapped.x), srgb_chan(mapped.y), srgb_chan(mapped.z));
  out_pixels[idx] = pack_rgba8(srgb);
}
