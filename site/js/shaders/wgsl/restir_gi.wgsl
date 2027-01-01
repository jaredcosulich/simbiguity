// restir_gi.wgsl — Live WebGPU ray-traced diffuse bounce light (ReSTIR GI),
// ray-traced glossy reflections (GGX VNDF), and GPU triangle-traced irradiance
// probe updates against the packed WGPT triangle BVH.
//
// Core WebGPU 1.0 only (<= 8 storage buffers, <= 16 textures, <= 4 storage
// textures per compute entry point, zero optional extensions). Reuses the exact
// WGPT binary scene layout, BVH traversal, BSDFs, and analytic/area light
// photometry of site/js/shaders/pathtrace.wgsl.

const PI: f32 = 3.141592653589793;
const TWO_PI: f32 = 6.283185307179586;
const INV_PI: f32 = 0.3183098861837907;
const EPSILON: f32 = 1e-4;
const MAX_DISTANCE: f32 = 1e6;
const MIN_ROUGHNESS: f32 = 0.045;
const DIELECTRIC_F0: f32 = 0.04;
const SMOOTH_DIELECTRIC: f32 = 0.025;
const FRESNEL_LUT_SAMPLES: u32 = 64u;
const IES_SAMPLES: u32 = 192u;
const PROBE_INNER: u32 = 6u;
const PROBE_TILE: u32 = 8u;
const DEPTH_SHARPNESS: f32 = 50.0;
const MAX_RESERVOIR_M: f32 = 4.0;
const BVH_STACK_DEPTH: u32 = 48u;
const FIREFLY_CLAMP_MULT: f32 = 4.0;

struct GiParams {
  dims: vec4<u32>,          // gi_w, gi_h, frame_idx, flags (bit0=vel, bit1=probes, bit2=lights_changed, bit3=standalone_bvh, bit4=sss, bit5=still_settled, bit6=reduced_samples, bits7-8=amort_mode, bits9-10=amort_phase, bit11=walking_mode)
  counts: vec4<u32>,        // tri_count, bvh_node_count, light_count, area_light_count
  lut_offsets: vec4<u32>,   // ess_off_f32, fresnel_off_f32, ies_off_f32, seed
  eye_exp: vec4<f32>,       // eye.xyz, exposure_scale
  sky_cap: vec4<f32>,       // sky.rgb, indirect_cap
  probe_origin: vec4<f32>,  // origin.xyz, normal_bias
  probe_spacing: vec4<f32>, // spacing.xyz, atlas_cols
  probe_counts: vec4<f32>,  // counts.xyz, active (>0.5)
  probe_cfg: vec4<f32>,     // hysteresis, max_dist, rays_per_probe, probe_frame
  depth_proj: vec4<f32>,    // sample_seq, bitcast<f32>(packed_prev_gi_dims), spatial_radius_px, full_w_over_gi_w
  inv_vp: mat4x4<f32>,
  prev_vp: mat4x4<f32>,
  reproject: mat4x4<f32>,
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

// 64-byte self-contained ReSTIR GI reservoir.
struct GiReservoir {
  sample_pos_m: vec4<f32>,  // xyz = hit point x_s (or sky dir if sample_n_w.xyz == 0), w = M
  sample_n_w: vec4<f32>,    // xyz = hit normal n_s (zero vec = sky miss), w = W (contribution weight)
  sample_rad_p: vec4<f32>,  // rgb = L_o(x_s -> x_v) (nits), w = p_hat
  vis_pos_n: vec4<f32>,     // xyz = visible point x_v, w = bitcast<f32>(pack_oct_normal(n_v))
};

// Group 0: Uniforms + 6 read-only WGPT scene storage buffers.
@group(0) @binding(0) var<uniform> gi: GiParams;
@group(0) @binding(1) var<storage, read> bvh_nodes: array<BvhNode>;
@group(0) @binding(2) var<storage, read> triangles: array<Triangle>;
@group(0) @binding(3) var<storage, read> materials: array<Material>;
@group(0) @binding(4) var<storage, read> lights: array<Light>;
@group(0) @binding(5) var<storage, read> area_lights: array<AreaLight>;
@group(0) @binding(6) var<storage, read> luts: array<f32>;

// Group 1: Non-overlapping pass bindings (each entry point stays <= 8 storage buffers).
@group(1) @binding(0) var t_probes: texture_2d<f32>;
@group(1) @binding(1) var s_linear: sampler;
@group(1) @binding(2) var out_probes: texture_storage_2d<rgba16float, write>;
@group(1) @binding(3) var t_depth: texture_2d<f32>;
@group(1) @binding(4) var t_surface: texture_2d<f32>;
@group(1) @binding(5) var<storage, read_write> res_out: array<GiReservoir>;
@group(1) @binding(6) var out_gbuf: texture_storage_2d<rgba16float, write>;
@group(1) @binding(7) var out_raw_spec: texture_storage_2d<rgba16float, write>;
@group(1) @binding(8) var<storage, read> res_in_a: array<GiReservoir>;
@group(1) @binding(9) var<storage, read> res_in_b: array<GiReservoir>;
@group(1) @binding(10) var t_velocity: texture_2d<f32>;
@group(1) @binding(11) var t_gbuf: texture_2d<f32>;
@group(1) @binding(12) var t_prev_gbuf: texture_2d<f32>;
@group(1) @binding(13) var out_raw_diff: texture_storage_2d<rgba16float, write>;

// --- Deterministic PCG32 RNG ---

fn pcg_hash(v_in: u32) -> u32 {
  var state = v_in * 747796405u + 2891336453u;
  let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
  return (word >> 22u) ^ word;
}

fn rng_init(px: u32, py: u32, frame: u32, salt: u32) -> u32 {
  var h = pcg_hash(px + pcg_hash(py + pcg_hash(frame * 1664525u + salt)));
  if (h == 0u) { h = 1u; }
  return h;
}

fn rng_next_u32(st: ptr<function, u32>) -> u32 {
  let prev = *st;
  *st = prev * 747796405u + 2891336453u;
  let word = ((prev >> ((prev >> 28u) + 4u)) ^ prev) * 277803737u;
  return (word >> 22u) ^ word;
}

fn rng_f32(st: ptr<function, u32>) -> f32 {
  return f32(rng_next_u32(st) >> 8u) * (1.0 / 16777216.0);
}

fn amortise_pixel_coord(gx: u32, gy: u32, mode: u32, phase: u32) -> vec2<u32> {
  if (mode == 1u) {
    return vec2<u32>(gx * 2u + ((gy + phase) & 1u), gy);
  }
  if (mode == 2u) {
    let ox = select(0u, 1u, phase == 1u || phase == 2u);
    let oy = select(0u, 1u, phase == 1u || phase == 3u);
    return vec2<u32>(gx * 2u + ox, gy * 2u + oy);
  }
  return vec2<u32>(gx, gy);
}

fn radical_inverse(n_in: u32, base: u32) -> f32 {
  var n = n_in;
  let inv_b = 1.0 / f32(base);
  var f = inv_b;
  var r = 0.0;
  loop {
    if (n == 0u) { break; }
    r += f * f32(n % base);
    n = n / base;
    f *= inv_b;
  }
  return r;
}

// --- Math, Octahedral Encoding, and Basis Helpers ---

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
  let l2 = dot(v, v);
  if (l2 <= 1e-20) { return fallback; }
  return v / sqrt(l2);
}

fn luma(c: vec3<f32>) -> f32 {
  return max(dot(max(c, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
}

struct Basis {
  t: vec3<f32>,
  b: vec3<f32>,
};

fn build_basis(n: vec3<f32>) -> Basis {
  let helper = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.x) < 0.9);
  let t = safe_normalize(cross(n, helper), vec3<f32>(0.0, 0.0, 1.0));
  return Basis(t, cross(n, t));
}

fn oct_encode(d_in: vec3<f32>) -> vec2<f32> {
  let d = d_in / max(abs(d_in.x) + abs(d_in.y) + abs(d_in.z), 1e-12);
  var p = d.xy;
  if (d.z < 0.0) {
    p = (1.0 - abs(p.yx)) * vec2<f32>(select(-1.0, 1.0, p.x >= 0.0), select(-1.0, 1.0, p.y >= 0.0));
  }
  return p;
}

fn oct_decode(p: vec2<f32>) -> vec3<f32> {
  var v = vec3<f32>(p.x, p.y, 1.0 - abs(p.x) - abs(p.y));
  if (v.z < 0.0) {
    let old_x = v.x;
    v.x = (1.0 - abs(v.y)) * select(-1.0, 1.0, old_x >= 0.0);
    v.y = (1.0 - abs(old_x)) * select(-1.0, 1.0, v.y >= 0.0);
  }
  return safe_normalize(v, vec3<f32>(0.0, 1.0, 0.0));
}

fn pack_oct_normal(n: vec3<f32>) -> f32 {
  let o = clamp(oct_encode(n) * 0.5 + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
  let x = u32(round(o.x * 65535.0));
  let y = u32(round(o.y * 65535.0));
  return bitcast<f32>(x | (y << 16u));
}

fn unpack_oct_normal(packed: f32) -> vec3<f32> {
  let bits = bitcast<u32>(packed);
  let o = vec2<f32>(f32(bits & 0xFFFFu), f32(bits >> 16u)) * (2.0 / 65535.0) - 1.0;
  return oct_decode(o);
}

fn cosine_hemisphere(n: vec3<f32>, u1: f32, u2: f32) -> vec3<f32> {
  let r = sqrt(clamp(u1, 0.0, 1.0));
  let phi = TWO_PI * u2;
  let z = sqrt(max(0.0, 1.0 - u1));
  let bas = build_basis(n);
  return safe_normalize(bas.t * (r * cos(phi)) + bas.b * (r * sin(phi)) + n * z, n);
}

fn fibonacci_direction(k: u32, n_rays: u32) -> vec3<f32> {
  let golden = 1.618033988749895;
  let z = 1.0 - 2.0 * (f32(k) + 0.5) / f32(max(n_rays, 1u));
  let r = sqrt(max(0.0, 1.0 - z * z));
  let phi = TWO_PI * fract(f32(k) / golden);
  return vec3<f32>(r * cos(phi), z, r * sin(phi));
}

fn rotate_dir_seeded(d: vec3<f32>, frame: u32, probe_idx: u32) -> vec3<f32> {
  var st = rng_init(probe_idx, frame, 0x9E37u, 17u);
  let u1 = rng_f32(&st);
  let u2 = rng_f32(&st);
  let u3 = rng_f32(&st);
  let sq1 = sqrt(max(0.0, 1.0 - u1));
  let sq2 = sqrt(max(0.0, u1));
  let t1 = TWO_PI * u2;
  let t2 = TWO_PI * u3;
  let q = vec4<f32>(sq1 * sin(t1), sq1 * cos(t1), sq2 * sin(t2), sq2 * cos(t2));
  let uv = cross(q.xyz, d);
  let uuv = cross(q.xyz, uv);
  return safe_normalize(d + (uv * q.w + uuv) * 2.0, d);
}

// --- Ray / Triangle BVH Traversal (matching pathtrace.wgsl) ---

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

struct TriHit {
  hit: bool,
  t: f32,
  u: f32,
  v: f32,
};

fn safe_inv_dir(rd: vec3<f32>) -> vec3<f32> {
  let s = vec3<f32>(
    select(rd.x, 1e-20, abs(rd.x) < 1e-20),
    select(rd.y, 1e-20, abs(rd.y) < 1e-20),
    select(rd.z, 1e-20, abs(rd.z) < 1e-20),
  );
  return 1.0 / s;
}

fn slab_hit(bmin: vec3<f32>, bmax: vec3<f32>, ro: vec3<f32>, inv_d: vec3<f32>, max_t: f32) -> f32 {
  let t0 = (bmin - ro) * inv_d;
  let t1 = (bmax - ro) * inv_d;
  let tmin = min(t0, t1);
  let tmax = max(t0, t1);
  let tn = max(max(tmin.x, tmin.y), max(tmin.z, 0.0));
  let tf = min(min(tmax.x, tmax.y), min(tmax.z, max_t));
  return select(-1.0, tn, tn <= tf);
}

fn slab_hit_fma(bmin: vec3<f32>, bmax: vec3<f32>, inv_d: vec3<f32>, neg_ro_inv_d: vec3<f32>, max_t: f32) -> f32 {
  let t0 = bmin * inv_d + neg_ro_inv_d;
  let t1 = bmax * inv_d + neg_ro_inv_d;
  let tmin = min(t0, t1);
  let tmax = max(t0, t1);
  let tn = max(max(tmin.x, tmin.y), max(tmin.z, 0.0));
  let tf = min(min(tmax.x, tmax.y), min(tmax.z, max_t));
  return select(-1.0, tn, tn <= tf);
}

fn intersect_triangle_mt(ro: vec3<f32>, rd: vec3<f32>, tri: Triangle, min_t: f32, max_t: f32) -> TriHit {
  var out: TriHit;
  out.hit = false;
  let p0 = tri.p0_mat.xyz;
  let e1 = tri.e1_flg.xyz;
  let e2 = tri.e2_idx.xyz;
  let h = cross(rd, e2);
  let a = dot(e1, h);
  if (abs(a) < 1e-12) { return out; }
  let f = 1.0 / a;
  let s = ro - p0;
  let u = f * dot(s, h);
  if (u < 0.0 || u > 1.0) { return out; }
  let q = cross(s, e1);
  let v = f * dot(rd, q);
  if (v < 0.0 || u + v > 1.0) { return out; }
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
  if ((flags & 2u) == 0u) { return true; }
  let mat_idx = bitcast<u32>(tri.p0_mat.w);
  let cutoff = materials[mat_idx].v7.y;
  if (cutoff <= 0.0) { return true; }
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
  if (gi.counts.y == 0u) { return res; }
  let inv_d = safe_inv_dir(rd);
  let neg_ro_inv_d = -ro * inv_d;
  var best_t = max_t_in;
  var best_tri = 0xFFFFFFFFu;
  var best_u = 0.0;
  var best_v = 0.0;

  let root = bvh_nodes[0u];
  let root_t = slab_hit_fma(root.bmin, root.bmax, inv_d, neg_ro_inv_d, best_t);
  if (root_t < 0.0) { return res; }

  var stack_idx: array<u32, 48>;
  var stack_t: array<f32, 48>;
  stack_idx[0u] = 0u;
  stack_t[0u] = root_t;
  var sp: u32 = 1u;

  while (sp > 0u) {
    sp -= 1u;
    let idx = stack_idx[sp];
    if (stack_t[sp] > best_t) { continue; }
    let node = bvh_nodes[idx];
    if ((node.right_or_count & 0x80000000u) != 0u) {
      let start = node.left_or_start;
      let count = node.right_or_count & 0x7FFFFFFFu;
      for (var i = 0u; i < count; i += 1u) {
        let ti = start + i;
        let tri = triangles[ti];
        let th = intersect_triangle_mt(ro, rd, tri, min_t, best_t);
        if (th.hit) {
          let flags = bitcast<u32>(tri.e1_flg.w);
          if ((flags & 2u) == 0u || triangle_alpha_passes(tri, th.u, th.v)) {
            best_t = th.t;
            best_tri = ti;
            best_u = th.u;
            best_v = th.v;
          }
        }
      }
    } else {
      let left = node.left_or_start;
      let right = node.right_or_count;
      let ln = bvh_nodes[left];
      let rn = bvh_nodes[right];
      let lt = slab_hit_fma(ln.bmin, ln.bmax, inv_d, neg_ro_inv_d, best_t);
      let rt = slab_hit_fma(rn.bmin, rn.bmax, inv_d, neg_ro_inv_d, best_t);
      let l_ok = lt >= 0.0;
      let r_ok = rt >= 0.0;
      if (l_ok && r_ok) {
        if (sp + 2u <= BVH_STACK_DEPTH) {
          if (lt <= rt) {
            stack_idx[sp] = right; stack_t[sp] = rt;
            stack_idx[sp + 1u] = left; stack_t[sp + 1u] = lt;
          } else {
            stack_idx[sp] = left; stack_t[sp] = lt;
            stack_idx[sp + 1u] = right; stack_t[sp + 1u] = rt;
          }
          sp += 2u;
        }
      } else if (l_ok && sp < BVH_STACK_DEPTH) {
        stack_idx[sp] = left; stack_t[sp] = lt; sp += 1u;
      } else if (r_ok && sp < BVH_STACK_DEPTH) {
        stack_idx[sp] = right; stack_t[sp] = rt; sp += 1u;
      }
    }
  }

  if (best_tri == 0xFFFFFFFFu) { return res; }
  let tri = triangles[best_tri];
  let w = 1.0 - best_u - best_v;
  let face_n = tri.face_n.xyz;
  let front_face = dot(face_n, rd) < 0.0;
  let geo_normal = select(-face_n, face_n, front_face);
  var normal = safe_normalize(tri.n0.xyz * w + tri.n1.xyz * best_u + tri.n2.xyz * best_v, geo_normal);
  if (dot(normal, geo_normal) < 0.0) { normal = -normal; }

  let bas = build_basis(normal);
  var tangent = bas.t;
  var bitangent = bas.b;
  let raw_t = vec3<f32>(tri.n0.w, tri.n1.w, tri.n2.w);
  let b_sign = tri.face_n.w;
  if (dot(raw_t, raw_t) > 0.25 && abs(b_sign) > 0.5) {
    let ortho = raw_t - normal * dot(normal, raw_t);
    if (dot(ortho, ortho) > 1e-12) {
      tangent = safe_normalize(ortho, bas.t);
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

fn intersect_scene_opaque(ro_in: vec3<f32>, rd: vec3<f32>, min_t_in: f32, max_t_in: f32) -> Hit {
  var ro = ro_in;
  var min_t = min_t_in;
  var rem_t = max_t_in;
  var acc_t = 0.0;
  for (var step = 0u; step < 4u; step += 1u) {
    let h = intersect_scene(ro, rd, min_t, rem_t);
    if (!h.hit) { return h; }
    let mat = materials[h.mat_idx];
    let kind = u32(round(mat.v0.x));
    if (kind == 2u) {
      // Transmit bounce/probe/primary rays straight through thin dielectric glass panes.
      let adv = h.t + 2.0 * EPSILON;
      if (adv >= rem_t) {
        var miss: Hit;
        miss.hit = false;
        miss.t = max_t_in;
        return miss;
      }
      ro = h.point + rd * (2.0 * EPSILON);
      acc_t += adv;
      rem_t -= adv;
      min_t = EPSILON;
      continue;
    }
    var out = h;
    out.t = acc_t + h.t;
    return out;
  }
  var miss: Hit;
  miss.hit = false;
  miss.t = max_t_in;
  return miss;
}

fn occluded_scene(ro: vec3<f32>, rd: vec3<f32>, max_t: f32) -> bool {
  if (max_t <= EPSILON || gi.counts.y == 0u) { return false; }
  let inv_d = safe_inv_dir(rd);
  let neg_ro_inv_d = -ro * inv_d;
  let root = bvh_nodes[0u];
  if (slab_hit_fma(root.bmin, root.bmax, inv_d, neg_ro_inv_d, max_t) < 0.0) { return false; }
  var stack_idx: array<u32, 48>;
  stack_idx[0u] = 0u;
  var sp: u32 = 1u;
  while (sp > 0u) {
    sp -= 1u;
    let node = bvh_nodes[stack_idx[sp]];
    if ((node.right_or_count & 0x80000000u) != 0u) {
      let start = node.left_or_start;
      let count = node.right_or_count & 0x7FFFFFFFu;
      for (var i = 0u; i < count; i += 1u) {
        let tri = triangles[start + i];
        let flags = bitcast<u32>(tri.e1_flg.w);
        if ((flags & 1u) == 0u) { continue; }
        let th = intersect_triangle_mt(ro, rd, tri, EPSILON, max_t);
        if (th.hit && ((flags & 2u) == 0u || triangle_alpha_passes(tri, th.u, th.v))) {
          return true;
        }
      }
    } else {
      let left = node.left_or_start;
      let right = node.right_or_count;
      let ln = bvh_nodes[left];
      let rn = bvh_nodes[right];
      let lt = slab_hit_fma(ln.bmin, ln.bmax, inv_d, neg_ro_inv_d, max_t);
      let rt = slab_hit_fma(rn.bmin, rn.bmax, inv_d, neg_ro_inv_d, max_t);
      let l_ok = lt >= 0.0;
      let r_ok = rt >= 0.0;
      if (l_ok && r_ok) {
        if (sp + 2u <= BVH_STACK_DEPTH) {
          if (lt <= rt) {
            stack_idx[sp] = right;
            stack_idx[sp + 1u] = left;
          } else {
            stack_idx[sp] = left;
            stack_idx[sp + 1u] = right;
          }
          sp += 2u;
        }
      } else if (l_ok && sp < BVH_STACK_DEPTH) {
        stack_idx[sp] = left; sp += 1u;
      } else if (r_ok && sp < BVH_STACK_DEPTH) {
        stack_idx[sp] = right; sp += 1u;
      }
    }
  }
  return false;
}

// --- LUTs & BRDF Helpers ---

fn sample_ess_lut(nv: f32, rough: f32) -> f32 {
  let base = gi.lut_offsets.x;
  let fx = clamp(nv, 0.0, 1.0) * 31.0;
  let fy = clamp(rough, 0.0, 1.0) * 31.0;
  let x0 = min(u32(floor(fx)), 31u);
  let y0 = min(u32(floor(fy)), 31u);
  let x1 = min(x0 + 1u, 31u);
  let y1 = min(y0 + 1u, 31u);
  let tx = fx - f32(x0);
  let ty = fy - f32(y0);
  let c0 = mix(luts[base + y0 * 32u + x0], luts[base + y0 * 32u + x1], tx);
  let c1 = mix(luts[base + y1 * 32u + x0], luts[base + y1 * 32u + x1], tx);
  return clamp(mix(c0, c1, ty), 1e-4, 1.0);
}

fn sample_fresnel_lut(lut_idx: u32, cos_t: f32) -> vec3<f32> {
  let base = gi.lut_offsets.y + lut_idx * FRESNEL_LUT_SAMPLES * 4u;
  let fx = clamp(cos_t, 0.0, 1.0) * f32(FRESNEL_LUT_SAMPLES - 1u);
  let i0 = min(u32(floor(fx)), FRESNEL_LUT_SAMPLES - 1u);
  let i1 = min(i0 + 1u, FRESNEL_LUT_SAMPLES - 1u);
  let t = fx - f32(i0);
  let o0 = base + i0 * 4u;
  let o1 = base + i1 * 4u;
  return mix(
    vec3<f32>(luts[o0], luts[o0 + 1u], luts[o0 + 2u]),
    vec3<f32>(luts[o1], luts[o1 + 1u], luts[o1 + 2u]),
    t,
  );
}

fn sample_ies_table(ies_idx: u32, theta_rad: f32) -> f32 {
  let base = gi.lut_offsets.z + ies_idx * IES_SAMPLES;
  let deg = clamp(theta_rad * (180.0 / PI), 0.0, 180.0);
  let i0 = min(u32(floor(deg)), 180u);
  let i1 = min(i0 + 1u, 180u);
  return mix(luts[base + i0], luts[base + i1], deg - f32(i0));
}

fn dielectric_f0(ior: f32) -> f32 {
  let n = select(1.5, ior, ior > 1.0);
  let r = (n - 1.0) / (n + 1.0);
  return r * r;
}

fn schlick_f(f0: vec3<f32>, vh: f32) -> vec3<f32> {
  let x = clamp(1.0 - vh, 0.0, 1.0);
  let x2 = x * x;
  return f0 + (vec3<f32>(1.0) - f0) * (x2 * x2 * x);
}

fn env_brdf(f0: vec3<f32>, roughness: f32, nv: f32) -> vec3<f32> {
  let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
  let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
  let r = roughness * c0 + c1;
  let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
  let ab = vec2<f32>(-1.04, 1.04) * a004 + r.zw;
  return clamp(f0 * ab.x + ab.y, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn ggx_d(nh: f32, a: f32) -> f32 {
  let a2 = a * a;
  let d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / max(PI * d * d, 1e-20);
}

fn smith_lambda(nx: f32, a: f32) -> f32 {
  let c2 = max(nx * nx, 1e-12);
  return 0.5 * (-1.0 + sqrt(1.0 + a * a * ((1.0 - c2) / c2)));
}

fn visibility_ggx(nv: f32, nl: f32, a: f32) -> f32 {
  let a2 = a * a;
  let gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  let gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / max(gv + gl, 1e-12);
}

fn sample_ggx_vndf(n: vec3<f32>, v: vec3<f32>, a: f32, u1: f32, u2: f32) -> vec3<f32> {
  let bas = build_basis(n);
  let ve = vec3<f32>(dot(v, bas.t), dot(v, bas.b), dot(v, n));
  if (ve.z <= 0.0) { return n; }
  let vh = safe_normalize(vec3<f32>(a * ve.x, a * ve.y, ve.z), vec3<f32>(0.0, 0.0, 1.0));
  let lensq = vh.x * vh.x + vh.y * vh.y;
  let t1 = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-vh.y, vh.x, 0.0) / sqrt(lensq), lensq > 1e-12);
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

fn sheen_albedo_approx(nx: f32, sr: f32) -> f32 {
  let g = 1.0 - clamp(nx, 0.0, 1.0);
  let r = clamp(sr, MIN_ROUGHNESS, 1.0);
  return (0.08 + 0.36 * g * g * g) * (0.4 + 0.6 * r);
}

fn charlie_hemi_albedo(sr: f32) -> f32 {
  let r = clamp(sr, MIN_ROUGHNESS, 1.0);
  let s = r / (r + 0.25);
  return clamp((-0.1296 + 0.3354 * s) + (0.1606 + 0.1137 * s) * 0.5 + (1.2315 - 1.3157 * s) * 0.125, 0.0, 1.0);
}

fn eval_bsdf_gi(mat: Material, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, min_r: f32) -> vec3<f32> {
  let nv = dot(n, v);
  let nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) { return vec3<f32>(0.0); }
  let kind = u32(round(mat.v0.x));
  if (kind == 0u) { return mat.v1.xyz * INV_PI; }
  if (kind == 2u || kind == 8u) {
    let r = clamp(mat.v0.y, 0.0, 1.0);
    var spec_val = 0.0;
    var f_diel = 0.04;
    if (r > SMOOTH_DIELECTRIC) {
      let hl = v + l;
      if (dot(hl, hl) > 1e-20) {
        let h = safe_normalize(hl, n);
        let nh = clamp(dot(n, h), 0.0, 1.0);
        let vh = clamp(dot(v, h), 0.0, 1.0);
        let a = max(r * r, 1e-6);
        f_diel = schlick_f(vec3<f32>(dielectric_f0(mat.v0.w)), vh).x;
        spec_val = ggx_d(nh, a) * visibility_ggx(nv, nl, a) * f_diel;
      }
    }
    if (kind == 8u) {
      let sss_alb = mat_diffuse_albedo(mat);
      return vec3<f32>(spec_val) + sss_alb * ((1.0 - f_diel) * INV_PI);
    }
    return vec3<f32>(spec_val);
  }
  let hl = v + l;
  if (dot(hl, hl) <= 1e-20) { return vec3<f32>(0.0); }
  let h = safe_normalize(hl, n);
  let nh = clamp(dot(n, h), 0.0, 1.0);
  let vh = clamp(dot(v, h), 0.0, 1.0);
  let r = clamp(max(mat.v0.y, min_r), MIN_ROUGHNESS, 1.0);
  let a = r * r;
  let metallic = clamp(mat.v0.z, 0.0, 1.0);
  let color = mat.v1.xyz;
  let f0 = mix(vec3<f32>(dielectric_f0(mat.v0.w)), color, metallic);
  var f = schlick_f(f0, vh);
  if (mat.v7.x >= 0.0) { f = sample_fresnel_lut(u32(round(mat.v7.x)), vh); }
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
    let ca = max(mat.v2.w, min_r);
    let ca2 = clamp(ca, MIN_ROUGHNESS, 1.0) * clamp(ca, MIN_ROUGHNESS, 1.0);
    let fc = schlick_f(vec3<f32>(DIELECTRIC_F0), vh).x * coat;
    out = out * (1.0 - fc) + vec3<f32>(ggx_d(nh, ca2) * visibility_ggx(nv, nl, ca2) * fc);
  }
  return out;
}

fn mat_diffuse_albedo(mat: Material) -> vec3<f32> {
  let kind = u32(round(mat.v0.x));
  if (kind == 2u) { return vec3<f32>(0.0); }
  if (kind == 8u) {
    let s = max(mat.v5.xyz, vec3<f32>(0.0)) * max(1.0 - clamp(mat.v5.w, -0.99, 0.99), 0.0);
    let a = max(mat.v4.xyz, vec3<f32>(0.0));
    return s / max(s + a, vec3<f32>(1e-5));
  }
  let metallic = clamp(mat.v0.z, 0.0, 1.0);
  var alb = mat.v1.xyz * (1.0 - metallic);
  let sheen = mat.v3.xyz;
  let sheen_max = max(sheen.x, max(sheen.y, sheen.z));
  if (sheen_max > 0.0) {
    let es = charlie_hemi_albedo(mat.v3.w);
    let atten = clamp(1.0 - sheen_max * es, 0.0, 1.0);
    alb = alb * atten + sheen * es;
  }
  return min(alb, vec3<f32>(0.98));
}

// --- Direct Lights & Sphere Area Lights ---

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
    if (a_in && count < 5u) { clipped[count] = a; count += 1u; }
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
    let l2 = dot(clipped[i], clipped[i]);
    if (l2 <= 1e-20) { return 0.0; }
    unit[i] = clipped[i] / sqrt(l2);
  }
  var sum = 0.0;
  for (var i = 0u; i < count; i += 1u) {
    let a = unit[i];
    let b = unit[(i + 1u) % count];
    let c = cross(a, b);
    let st = length(c);
    if (st > 1e-12) {
      sum += (c.z / st) * atan2(st, clamp(dot(a, b), -1.0, 1.0));
    }
  }
  return PI * radiance * clamp(max(sum, 0.0) / TWO_PI, 0.0, 1.0);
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
    ff = clamp(((cos_t * acos(y) - x * sin_t * sy) / (h * h) + atan(sin_t * sy / max(x, 1e-9))) * INV_PI, 0.0, 1.0);
  }
  let cd = lumens / (4.0 * PI);
  let e = select((cd / (r * r)) * ff, cd * max(cos_t, 0.0) / d2, r <= 1e-9);
  return e * range_window(d, range);
}

fn projector_in_frustum(light: Light, hit_pt: vec3<f32>) -> bool {
  let axis = light.v2.xyz;
  let tw = light.v2.w;
  let th = light.v3.x;
  if (tw <= 0.0 || th <= 0.0) { return false; }
  let raw_r = cross(axis, vec3<f32>(0.0, 1.0, 0.0));
  let r2 = dot(raw_r, raw_r);
  if (r2 <= 1e-18) { return false; }
  let right = raw_r * inverseSqrt(r2);
  let up = cross(right, axis);
  let q = hit_pt - light.v0.xyz;
  let z = dot(q, axis);
  if (z <= 0.0) { return false; }
  let u = 0.5 + 0.5 * dot(q, right) / (z * tw);
  let v = 0.5 + 0.5 * dot(q, up) / (z * th);
  return u >= 0.0 && u <= 1.0 && v >= 0.0 && v <= 1.0;
}

fn eval_direct_analytic(mat: Material, hit_pt: vec3<f32>, origin: vec3<f32>, n: vec3<f32>, v: vec3<f32>, min_r: f32) -> vec3<f32> {
  var out = vec3<f32>(0.0);
  let n_lights = gi.counts.z;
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
      e = ltc_rect_irradiance(hit_pt, n, light.v0.xyz, light.v2.xyz * (w * 0.5), light.v3.xyz * (h * 0.5), intensity / (PI * w * h)) * range_window(dist, range);
    } else if (kind == 4u) {
      if (dot(light.v0.xyz - hit_pt, n) > -light.v2.w) {
        e = sphere_light_irradiance(hit_pt, n, light.v0.xyz, light.v2.w, intensity, range);
      }
    } else if (kind == 6u) {
      if (projector_in_frustum(light, hit_pt)) {
        e = intensity * nl / (dist * dist) * range_window(dist, range);
      }
    }
    if (e > 0.0 && light.v4.z > 0.5) {
      let ies_idx = u32(round(light.v4.z)) - 1u;
      e *= sample_ies_table(ies_idx, acos(clamp(dot(-l_dir, light.v2.xyz), -1.0, 1.0)));
    }
    if (e <= 0.0) { continue; }
    if (occluded_scene(origin, l_dir, max(dist - EPSILON, 0.0))) { continue; }
    out += eval_bsdf_gi(mat, n, v, l_dir, min_r) * (e * col);
  }
  return out;
}

fn eval_direct_irradiance_diffuse(hit_pt: vec3<f32>, origin: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
  var lux = vec3<f32>(0.0);
  let n_lights = gi.counts.z;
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
      e = select(0.0, intensity / sa, sa > 0.0) * cone * nl / (dist * dist) * range_window(dist, range);
    } else if (kind == 3u) {
      let w = max(light.v2.w, 1e-3);
      let h = max(light.v3.w, 1e-3);
      e = ltc_rect_irradiance(hit_pt, n, light.v0.xyz, light.v2.xyz * (w * 0.5), light.v3.xyz * (h * 0.5), intensity / (PI * w * h)) * range_window(dist, range);
    } else if (kind == 4u) {
      if (dot(light.v0.xyz - hit_pt, n) > -light.v2.w) {
        e = sphere_light_irradiance(hit_pt, n, light.v0.xyz, light.v2.w, intensity, range);
      }
    } else if (kind == 6u) {
      if (projector_in_frustum(light, hit_pt)) {
        e = intensity * nl / (dist * dist) * range_window(dist, range);
      }
    }
    if (e > 0.0 && light.v4.z > 0.5) {
      let ies_idx = u32(round(light.v4.z)) - 1u;
      e *= sample_ies_table(ies_idx, acos(clamp(dot(-l_dir, light.v2.xyz), -1.0, 1.0)));
    }
    if (e <= 0.0) { continue; }
    if (occluded_scene(origin, l_dir, max(dist - EPSILON, 0.0))) { continue; }
    lux += col * e;
  }
  let n_area = gi.counts.w;
  for (var ai = 0u; ai < n_area; ai += 1u) {
    let al = area_lights[ai];
    let to_c = al.v0.xyz - origin;
    let d2 = dot(to_c, to_c);
    let r = al.v0.w;
    if (d2 <= r * r) { continue; }
    let dist = sqrt(d2);
    let l_dir = to_c / dist;
    let nl = dot(n, l_dir);
    if (nl <= 0.0) { continue; }
    if (occluded_scene(origin, l_dir, max(dist - r - EPSILON, 0.0))) { continue; }
    let sin2 = (r * r) / d2;
    let omega = TWO_PI * (sin2 / (1.0 + sqrt(max(0.0, 1.0 - sin2))));
    var rad = al.v1.xyz;
    if (al.v2.w > 0.5) { rad *= spot_cone(dot(-l_dir, al.v2.xyz), al.v3.x, al.v3.y); }
    lux += rad * (omega * nl * range_window(dist, al.v1.w));
  }
  return lux;
}

fn intersect_sphere_light(al: AreaLight, ro: vec3<f32>, rd: vec3<f32>) -> f32 {
  let f = ro - al.v0.xyz;
  let b = dot(-f, rd);
  let r = al.v0.w;
  let closest = f + b * rd;
  let disc = r * r - dot(closest, closest);
  if (disc < 0.0) { return -1.0; }
  let s = sqrt(disc);
  if (b - s > EPSILON) { return b - s; }
  if (b + s > EPSILON) { return b + s; }
  return -1.0;
}

fn balance_heuristic(pdf_a: f32, pdf_b: f32) -> f32 {
  let s = pdf_a + pdf_b;
  return select(0.0, pdf_a / s, s > 1e-12);
}

struct AreaHit {
  hit: bool,
  t: f32,
  rad: vec3<f32>,
  pdf_light: f32,
};

fn intersect_any_area_light(ro: vec3<f32>, rd: vec3<f32>, max_t: f32) -> AreaHit {
  var out: AreaHit;
  out.hit = false;
  out.t = max_t;
  out.rad = vec3<f32>(0.0);
  out.pdf_light = 0.0;
  let n_area = gi.counts.w;
  for (var ai = 0u; ai < n_area; ai += 1u) {
    let al = area_lights[ai];
    let t = intersect_sphere_light(al, ro, rd);
    if (t > EPSILON && t < out.t) {
      out.t = t;
      var rad = al.v1.xyz;
      if (al.v2.w > 0.5) { rad *= spot_cone(dot(-rd, al.v2.xyz), al.v3.x, al.v3.y); }
      out.rad = rad * range_window(t, al.v1.w);
      let to_c = al.v0.xyz - ro;
      let d2 = dot(to_c, to_c);
      let r2 = al.v0.w * al.v0.w;
      let sin2 = select(1.0, r2 / d2, d2 > r2);
      let omega = TWO_PI * (sin2 / (1.0 + sqrt(max(0.0, 1.0 - sin2))));
      out.pdf_light = select(0.0, 1.0 / (f32(n_area) * omega), omega > 1e-12);
      out.hit = true;
    }
  }
  return out;
}

fn eval_direct_area_one(mat: Material, origin: vec3<f32>, n: vec3<f32>, v: vec3<f32>, min_r: f32, use_mis: bool, rng: ptr<function, u32>) -> vec3<f32> {
  let n_area = gi.counts.w;
  if (n_area == 0u) { return vec3<f32>(0.0); }
  let li = rng_next_u32(rng) % n_area;
  let al = area_lights[li];
  let to_c = al.v0.xyz - origin;
  let d2 = dot(to_c, to_c);
  let r2 = al.v0.w * al.v0.w;
  if (d2 <= r2) { return vec3<f32>(0.0); }
  let d = sqrt(d2);
  let w = to_c / d;
  let sin2_max = r2 / d2;
  let cos_max = sqrt(max(0.0, 1.0 - sin2_max));
  let omc = sin2_max / (1.0 + cos_max);
  let omega = TWO_PI * omc;
  if (omega <= 0.0) { return vec3<f32>(0.0); }
  let u1 = rng_f32(rng);
  let u2 = rng_f32(rng);
  let dc = u1 * omc;
  let ct = 1.0 - dc;
  let st = sqrt(max(0.0, dc * (2.0 - dc)));
  let phi = TWO_PI * u2;
  let bas = build_basis(w);
  let l_dir = safe_normalize(bas.t * (st * cos(phi)) + bas.b * (st * sin(phi)) + w * ct, w);
  let dist = intersect_sphere_light(al, origin, l_dir);
  if (dist <= 0.0) { return vec3<f32>(0.0); }
  let nl = dot(n, l_dir);
  if (nl <= 0.0 || occluded_scene(origin, l_dir, max(dist - EPSILON, 0.0))) { return vec3<f32>(0.0); }
  var rad = al.v1.xyz;
  if (al.v2.w > 0.5) { rad *= spot_cone(dot(-l_dir, al.v2.xyz), al.v3.x, al.v3.y); }
  let f = eval_bsdf_gi(mat, n, v, l_dir, min_r);
  let p_light = 1.0 / (f32(n_area) * omega);
  let mis = select(1.0, balance_heuristic(p_light, nl * INV_PI), use_mis);
  return rad * (mis * f32(n_area) * omega * nl * range_window(dist, al.v1.w)) * f;
}

// --- GPU Probe Atlas Lookup (matches pbr.wgsl / probes.rs) ---

fn probe_covers(x: vec3<f32>) -> bool {
  if (gi.probe_counts.w < 0.5 || (gi.dims.w & 2u) == 0u) { return false; }
  let lo = gi.probe_origin.xyz - 0.5 * gi.probe_spacing.xyz;
  let hi = gi.probe_origin.xyz + (gi.probe_counts.xyz - 0.5) * gi.probe_spacing.xyz;
  return all(x >= lo - vec3<f32>(1e-4)) && all(x <= hi + vec3<f32>(1e-4));
}

fn probe_texel_sample(i: f32, d: vec3<f32>, part: f32) -> vec4<f32> {
  let size = vec2<f32>(textureDimensions(t_probes));
  let cols = max(gi.probe_spacing.w, 1.0);
  var tile = vec2<f32>(i - cols * floor(i / cols), floor(i / cols)) * f32(PROBE_TILE);
  tile.y += part * size.y * 0.5;
  let px = tile + 1.0 + (oct_encode(d) * 0.5 + 0.5) * f32(PROBE_INNER);
  return textureSampleLevel(t_probes, s_linear, px / size, 0.0);
}

fn probe_irradiance_gpu(x: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
  let biased = x + n * gi.probe_origin.w;
  let counts = gi.probe_counts.xyz;
  let c = clamp((biased - gi.probe_origin.xyz) / max(gi.probe_spacing.xyz, vec3<f32>(1e-4)), vec3<f32>(0.0), counts - 1.0);
  let base = clamp(floor(c), vec3<f32>(0.0), max(counts - 2.0, vec3<f32>(0.0)));
  let alpha = clamp(c - base, vec3<f32>(0.0), vec3<f32>(1.0));
  var sum = vec3<f32>(0.0);
  var total = 0.0;
  for (var k: i32 = 0; k < 8; k += 1) {
    let off = vec3<f32>(f32(k & 1), f32((k >> 1) & 1), f32((k >> 2) & 1));
    let g = min(base + off, counts - 1.0);
    let idx = g.x + counts.x * (g.y + counts.y * g.z);
    let probe = gi.probe_origin.xyz + g * gi.probe_spacing.xyz;
    let tri = mix(1.0 - alpha, alpha, off);
    let to_p = probe - x;
    let lt = length(to_p);
    let dir_to = select(n, to_p / lt, lt > 1e-9);
    let facing = max(dot(dir_to, n), 0.0);
    var w = facing * facing + 1e-4;
    let from_p = biased - probe;
    let d = length(from_p);
    if (d > 1e-9) {
      let m = probe_texel_sample(idx, from_p / d, 1.0).rg;
      if (d > m.x && m.x > 0.0) {
        let variance = abs(m.y - m.x * m.x);
        let gap = d - m.x;
        let cheb = variance / max(variance + gap * gap, 1e-12);
        w *= max(cheb * cheb * cheb, 0.005);
      }
    }
    if (w < 0.2) { w = w * w * w / 0.04; }
    w = max(w * tri.x * tri.y * tri.z, 0.0);
    sum += w * probe_texel_sample(idx, n, 0.0).rgb;
    total += w;
  }
  return select(vec3<f32>(0.0), sum / total, total > 1e-12);
}

// ============================================================================
// ENTRY POINT 1: GPU Triangle-Traced Irradiance Probe Update (Item 4)
// Traces 64 rays/probe against real BVH triangles (no box proxies), updates
// irradiance + Chebyshev depth octahedral atlas in-place.
// ============================================================================

var<workgroup> wg_ray_rad: array<vec4<f32>, 64>;
var<workgroup> wg_ray_dir: array<vec4<f32>, 64>;

@compute @workgroup_size(64, 1, 1)
fn probe_trace(
  @builtin(workgroup_id) wid: vec3<u32>,
  @builtin(local_invocation_index) lid: u32,
) {
  let counts = vec3<u32>(
    max(u32(round(gi.probe_counts.x)), 1u),
    max(u32(round(gi.probe_counts.y)), 1u),
    max(u32(round(gi.probe_counts.z)), 1u),
  );
  let total_probes = counts.x * counts.y * counts.z;
  let probe_idx = wid.x;
  if (probe_idx >= total_probes || gi.probe_counts.w < 0.5) { return; }

  let px_i = probe_idx % counts.x;
  let py_i = (probe_idx / counts.x) % counts.y;
  let pz_i = probe_idx / (counts.x * counts.y);
  let probe_pos = gi.probe_origin.xyz + vec3<f32>(f32(px_i), f32(py_i), f32(pz_i)) * gi.probe_spacing.xyz;

  let probe_frame = u32(round(gi.probe_cfg.w));
  let max_dist = max(gi.probe_cfg.y, 1.0);
  let base_dir = fibonacci_direction(lid, 64u);
  let ray_dir = rotate_dir_seeded(base_dir, probe_frame, probe_idx);

  let hit = intersect_scene_opaque(probe_pos, ray_dir, EPSILON, max_dist);
  var rad = gi.sky_cap.rgb;
  var dist = max_dist;
  if (hit.hit) {
    dist = hit.t;
    if (!hit.front_face) {
      // Ray struck a back face (probe inside wall/furniture) -> zero radiance, zero distance.
      rad = vec3<f32>(0.0);
      dist = 0.0;
    } else {
      let mat = materials[hit.mat_idx];
      let origin = hit.point + hit.geo_normal * EPSILON;
      let direct_lux = eval_direct_irradiance_diffuse(hit.point, origin, hit.normal);
      var bounce_lux = vec3<f32>(0.0);
      if (probe_covers(hit.point)) {
        bounce_lux = probe_irradiance_gpu(hit.point, hit.normal);
      }
      let alb = mat_diffuse_albedo(mat);
      let emit = select(vec3<f32>(0.0), mat.v2.xyz, gi.counts.z == 0u || mat.v6.w > 0.5);
      rad = emit + alb * INV_PI * (direct_lux + bounce_lux);
      rad = min(max(rad, vec3<f32>(0.0)), vec3<f32>(gi.sky_cap.w));
    }
  }
  wg_ray_rad[lid] = vec4<f32>(rad, dist);
  wg_ray_dir[lid] = vec4<f32>(ray_dir, 0.0);
  workgroupBarrier();

  // 64 threads cover the 8x8 tile directly (one thread per tile pixel).
  let tx = lid % PROBE_TILE;
  let ty = lid / PROBE_TILE;
  // Map border texels via octahedral reflection into inner [0..5].
  var ix = i32(tx) - 1;
  var iy = i32(ty) - 1;
  let inner_i = i32(PROBE_INNER);
  if (ix < 0 && iy < 0) { ix = inner_i - 1; iy = inner_i - 1; }
  else if (ix >= inner_i && iy < 0) { ix = 0; iy = inner_i - 1; }
  else if (ix < 0 && iy >= inner_i) { ix = inner_i - 1; iy = 0; }
  else if (ix >= inner_i && iy >= inner_i) { ix = 0; iy = 0; }
  else if (ix < 0) { ix = 0; iy = inner_i - 1 - iy; }
  else if (ix >= inner_i) { ix = inner_i - 1; iy = inner_i - 1 - iy; }
  else if (iy < 0) { iy = 0; ix = inner_i - 1 - ix; }
  else if (iy >= inner_i) { iy = inner_i - 1; ix = inner_i - 1 - ix; }

  let oct_uv = ((vec2<f32>(f32(ix), f32(iy)) + 0.5) / f32(PROBE_INNER)) * 2.0 - 1.0;
  let tex_dir = oct_decode(oct_uv);

  var irr_sum = vec3<f32>(0.0);
  var irr_w = 0.0;
  var d_sum = 0.0;
  var d2_sum = 0.0;
  var d_w = 0.0;
  for (var k = 0u; k < 64u; k += 1u) {
    let rd = wg_ray_dir[k].xyz;
    let c = max(dot(tex_dir, rd), 0.0);
    if (c > 0.0) {
      irr_sum += wg_ray_rad[k].rgb * c;
      irr_w += c;
      let dw = pow(c, DEPTH_SHARPNESS);
      let d = wg_ray_rad[k].w;
      d_sum += d * dw;
      d2_sum += (d * d) * dw;
      d_w += dw;
    }
  }
  let new_irr = select(vec3<f32>(0.0), irr_sum * (PI / irr_w), irr_w > 1e-6);
  let new_d = select(max_dist, d_sum / d_w, d_w > 1e-6);
  let new_d2 = select(max_dist * max_dist, d2_sum / d_w, d_w > 1e-6);

  let cols = max(u32(round(gi.probe_spacing.w)), 1u);
  let tile_x = (probe_idx % cols) * PROBE_TILE;
  let tile_y = (probe_idx / cols) * PROBE_TILE;
  let out_dim = textureDimensions(out_probes);
  let half_h = out_dim.y / 2u;
  let p_irr = vec2<u32>(tile_x + tx, tile_y + ty);
  let p_dist = vec2<u32>(tile_x + tx, tile_y + ty + half_h);

  let lights_changed = (gi.dims.w & 4u) != 0u;
  var hyst = clamp(gi.probe_cfg.x, 0.0, 0.90);
  if (probe_frame == 0u) {
    hyst = 0.0;
  } else if (lights_changed) {
    hyst = 0.20;
  } else if (probe_frame < 6u) {
    hyst = 0.25;
  }
  let prev_irr = textureLoad(t_probes, vec2<i32>(p_irr), 0).rgb;
  let prev_dist = textureLoad(t_probes, vec2<i32>(p_dist), 0).rg;

  let blended_irr = mix(new_irr, prev_irr, hyst);
  let blended_d = mix(new_d, prev_dist.x, select(hyst, 0.0, probe_frame == 0u));
  let blended_d2 = mix(new_d2, prev_dist.y, select(hyst, 0.0, probe_frame == 0u));

  if (p_irr.x < out_dim.x && p_irr.y < half_h) {
    textureStore(out_probes, vec2<i32>(p_irr), vec4<f32>(blended_irr, 1.0));
  }
  if (p_dist.x < out_dim.x && p_dist.y < out_dim.y) {
    textureStore(out_probes, vec2<i32>(p_dist), vec4<f32>(blended_d, blended_d2, 0.0, 1.0));
  }
}

// ============================================================================
// Multi-Bounce Outgoing Radiance Evaluation at Secondary Hit x_s
// Evaluates direct light + emission + multi-bounce continuation, closing
// deep bounces with GPU triangle-traced irradiance probes when covered.
// ============================================================================

fn evaluate_secondary_radiance(
  first_hit: Hit,
  incoming_dir: vec3<f32>,
  full_quality: bool,
  prev_specular: bool,
  rng: ptr<function, u32>,
) -> vec3<f32> {
  let cap = gi.sky_cap.w;
  var cur_hit = first_hit;
  var cur_v = -incoming_dir;
  var total = vec3<f32>(0.0);
  var throughput = vec3<f32>(1.0);
  var min_r = 0.25;
  var was_spec = prev_specular;
  let max_bounces: u32 = select(2u, 5u, full_quality);
  let probe_close_b: u32 = select(0u, 3u, full_quality);
  let max_metal_b: u32 = select(1u, 2u, full_quality);
  let rr_start_b: u32 = select(1u, 2u, full_quality);

  for (var b = 0u; b < max_bounces; b += 1u) {
    let mat = materials[cur_hit.mat_idx];
    if (was_spec || gi.counts.z == 0u || mat.v6.w > 0.5) {
      total += throughput * mat.v2.xyz;
    }

    let origin = cur_hit.point + cur_hit.geo_normal * EPSILON;
    let covered = probe_covers(cur_hit.point);
    let will_bounce = (b + 1u) < max_bounces && !(covered && b >= probe_close_b);
    let direct = eval_direct_analytic(mat, cur_hit.point, origin, cur_hit.normal, cur_v, min_r)
               + eval_direct_area_one(mat, origin, cur_hit.normal, cur_v, min_r, will_bounce, rng);
    total += min(throughput * direct, vec3<f32>(cap));

    // Diffuse (or metallic specular) throughput for next bounce.
    let alb = mat_diffuse_albedo(mat);
    let metallic = clamp(mat.v0.z, 0.0, 1.0);
    let is_metal_bounce = metallic > 0.5 && b < max_metal_b;
    let bounce_alb = select(alb, mat.v1.xyz, is_metal_bounce);
    let max_c = max(bounce_alb.x, max(bounce_alb.y, bounce_alb.z));
    if (max_c < 1e-4) { break; }

    // Close multi-bounce tail using GPU triangle-traced probes once we reach
    // the bounce budget (1 bounce while walking, full 4-bounce unbiased depth
    // when settled still; up to 5 explicit bounces outside probe coverage).
    if (!will_bounce) {
      if (covered && !is_metal_bounce) {
        let p_irr = probe_irradiance_gpu(cur_hit.point, cur_hit.normal);
        total += min(throughput * alb * (p_irr * INV_PI), vec3<f32>(cap));
      }
      break;
    }

    let p_rr = clamp(max_c, 0.20, 0.95);
    if (b >= rr_start_b && rng_f32(rng) > p_rr) { break; }
    let rr_scale = select(1.0, 1.0 / p_rr, b >= rr_start_b);
    throughput *= bounce_alb * rr_scale;

    let next_dir = select(
      cosine_hemisphere(cur_hit.normal, rng_f32(rng), rng_f32(rng)),
      safe_normalize(reflect(-cur_v, cur_hit.normal), cur_hit.normal),
      is_metal_bounce,
    );
    if (dot(cur_hit.normal, next_dir) <= 1e-4) { break; }
    let next_h = intersect_scene_opaque(origin, next_dir, EPSILON, MAX_DISTANCE);
    let al_h = intersect_any_area_light(origin, next_dir, select(MAX_DISTANCE, next_h.t, next_h.hit));
    if (al_h.hit) {
      let p_bsdf = max(dot(cur_hit.normal, next_dir), 0.0) * INV_PI;
      let mis = balance_heuristic(p_bsdf, al_h.pdf_light);
      total += min(throughput * al_h.rad * mis, vec3<f32>(cap));
      break;
    }
    if (!next_h.hit) {
      total += throughput * gi.sky_cap.rgb;
      break;
    }
    cur_hit = next_h;
    cur_v = -next_dir;
    was_spec = is_metal_bounce;
    min_r = max(min_r, 0.45);
  }
  return min(max(total, vec3<f32>(0.0)), vec3<f32>(cap));
}

fn clamp_firefly_radiance(rad: vec3<f32>, running_mean: f32, mult: f32, floor_bound: f32, cap: f32) -> vec3<f32> {
  let clean = max(rad, vec3<f32>(0.0));
  let bound = min(max(running_mean * mult, floor_bound), cap);
  let y = luma(clean);
  if (y > bound && y > 1e-9) {
    return clean * (bound / y);
  }
  return min(clean, vec3<f32>(cap));
}

// ============================================================================
// ENTRY POINT 2: ReSTIR GI Initial Candidate Sampling + Ray-Traced Reflections
// ============================================================================

@compute @workgroup_size(8, 8, 1)
fn restir_initial(@builtin(global_invocation_id) gid: vec3<u32>) {
  let gi_w = gi.dims.x;
  let gi_h = gi.dims.y;
  let amort_mode = (gi.dims.w >> 7u) & 3u;
  let amort_phase = (gi.dims.w >> 9u) & 3u;
  let pix = amortise_pixel_coord(gid.x, gid.y, amort_mode, amort_phase);
  if (pix.x >= gi_w || pix.y >= gi_h) { return; }
  let idx = pix.y * gi_w + pix.x;
  let uv = (vec2<f32>(f32(pix.x), f32(pix.y)) + 0.5) / vec2<f32>(f32(gi_w), f32(gi_h));

  let standalone = (gi.dims.w & 8u) != 0u;
  let d_dim = textureDimensions(t_depth);
  let d_coord = clamp(vec2<i32>(floor(uv * vec2<f32>(d_dim))), vec2<i32>(0), vec2<i32>(d_dim) - vec2<i32>(1));
  let raster_depth = select(textureLoad(t_depth, d_coord, 0).r, 0.5, standalone);

  var empty_r: GiReservoir;
  empty_r.sample_pos_m = vec4<f32>(0.0);
  empty_r.sample_n_w = vec4<f32>(0.0);
  empty_r.sample_rad_p = vec4<f32>(0.0);
  empty_r.vis_pos_n = vec4<f32>(0.0);

  if (!standalone && raster_depth >= 0.99999) {
    res_out[idx] = empty_r;
    textureStore(out_gbuf, vec2<i32>(pix), vec4<f32>(0.0, 0.0, 0.0, 1e4));
    textureStore(out_raw_spec, vec2<i32>(pix), vec4<f32>(0.0));
    return;
  }

  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  let near_w = gi.inv_vp * vec4<f32>(ndc, -1.0, 1.0);
  let far_w = gi.inv_vp * vec4<f32>(ndc, 1.0, 1.0);
  let eye = gi.eye_exp.xyz;
  let ray_dir = safe_normalize(far_w.xyz / far_w.w - near_w.xyz / near_w.w, vec3<f32>(0.0, 0.0, -1.0));

  let walking_mode = (gi.dims.w & (64u | 2048u)) != 0u;

  var x_v: vec3<f32>;
  var n_v: vec3<f32>;
  var geo_n: vec3<f32>;
  var lin_z: f32;
  var prim_mat_idx: u32 = 0u;
  var has_prim_mat = false;
  if (!standalone) {
    let rw = gi.inv_vp * vec4<f32>(ndc, raster_depth * 2.0 - 1.0, 1.0);
    let p_raster = rw.xyz / rw.w;
    let dist_raster = length(p_raster - eye);
    // On stationary frames, trace the primary BVH ray for exact smooth vertex normals
    // and material ids; while walking/moving, reconstruct position and normal directly
    // from the raster depth buffer (zero primary BVH traversal cost).
    var used_bvh = false;
    if (!walking_mode) {
      let prim_max_t = dist_raster * 1.15 + 0.12;
      let prim = intersect_scene_opaque(eye, ray_dir, EPSILON, prim_max_t);
      if (prim.hit && abs(prim.t - dist_raster) <= max(0.25 * dist_raster, 0.25)) {
        x_v = prim.point;
        n_v = prim.normal;
        geo_n = prim.geo_normal;
        lin_z = prim.t;
        prim_mat_idx = prim.mat_idx;
        has_prim_mat = true;
        used_bvh = true;
      }
    }
    if (!used_bvh) {
      // Depth-buffer surface reconstruction using the smaller depth jump on each axis.
      x_v = p_raster;
      lin_z = dist_raster;
      let dc_r = min(d_coord + vec2<i32>(1, 0), vec2<i32>(d_dim) - vec2<i32>(1));
      let dc_l = max(d_coord - vec2<i32>(1, 0), vec2<i32>(0));
      let dc_d = min(d_coord + vec2<i32>(0, 1), vec2<i32>(d_dim) - vec2<i32>(1));
      let dc_u = max(d_coord - vec2<i32>(0, 1), vec2<i32>(0));
      let dr_z = textureLoad(t_depth, dc_r, 0).r;
      let dl_z = textureLoad(t_depth, dc_l, 0).r;
      let dd_z = textureLoad(t_depth, dc_d, 0).r;
      let du_z = textureLoad(t_depth, dc_u, 0).r;
      let use_l = abs(dl_z - raster_depth) < abs(dr_z - raster_depth);
      let use_u = abs(du_z - raster_depth) < abs(dd_z - raster_depth);
      let cx = select(dc_r, dc_l, use_l);
      let cy = select(dc_d, dc_u, use_u);
      let zx = select(dr_z, dl_z, use_l);
      let zy = select(dd_z, du_z, use_u);
      let uv_x = (vec2<f32>(cx) + 0.5) / vec2<f32>(d_dim);
      let uv_y = (vec2<f32>(cy) + 0.5) / vec2<f32>(d_dim);
      let px_w = gi.inv_vp * vec4<f32>(uv_x.x * 2.0 - 1.0, 1.0 - uv_x.y * 2.0, zx * 2.0 - 1.0, 1.0);
      let py_w = gi.inv_vp * vec4<f32>(uv_y.x * 2.0 - 1.0, 1.0 - uv_y.y * 2.0, zy * 2.0 - 1.0, 1.0);
      let dx_v = select(px_w.xyz / px_w.w - p_raster, p_raster - px_w.xyz / px_w.w, use_l);
      let dy_v = select(p_raster - py_w.xyz / py_w.w, py_w.xyz / py_w.w - p_raster, use_u);
      var gn = safe_normalize(cross(dx_v, dy_v), -ray_dir);
      if (dot(gn, -ray_dir) < 0.0) { gn = -gn; }
      n_v = gn;
      geo_n = gn;
    }
  } else {
    let prim = intersect_scene_opaque(eye, ray_dir, EPSILON, MAX_DISTANCE);
    if (!prim.hit) {
      res_out[idx] = empty_r;
      textureStore(out_gbuf, vec2<i32>(pix), vec4<f32>(0.0, 0.0, 0.0, 1e4));
      textureStore(out_raw_spec, vec2<i32>(pix), vec4<f32>(0.0));
      return;
    }
    x_v = prim.point;
    n_v = prim.normal;
    geo_n = prim.geo_normal;
    lin_z = prim.t;
    prim_mat_idx = prim.mat_idx;
    has_prim_mat = true;
  }

  let v = -ray_dir;

  textureStore(out_gbuf, vec2<i32>(pix), vec4<f32>(n_v, lin_z));

  let sample_seq = u32(max(round(gi.depth_proj.x), 0.0));
  let seed = gi.lut_offsets.w;
  var rng = rng_init(pix.x, pix.y, sample_seq, seed + 31u);

  // True Cranley-Patterson shifted Halton QMC: shift is constant per pixel across frames
  // so 64 still frames visit a low-discrepancy stratified hemisphere with minimal variance.
  var cp_rng = rng_init(pix.x, pix.y, 0u, seed + 131u);
  let cp_u1 = rng_f32(&cp_rng);
  let cp_u2 = rng_f32(&cp_rng);
  let cp_su1 = rng_f32(&cp_rng);
  let cp_su2 = rng_f32(&cp_rng);
  let h_idx = (sample_seq % 256u) + 1u;
  let u1 = fract(radical_inverse(h_idx, 2u) + cp_u1);
  let u2 = fract(radical_inverse(h_idx, 3u) + cp_u2);
  let w_diff = cosine_hemisphere(n_v, u1, u2);
  let ray_origin = x_v + geo_n * EPSILON;

  // First bounce omits promoted area_lights because pbr.wgsl already shades direct lamps.
  let b_hit = intersect_scene_opaque(ray_origin, w_diff, EPSILON, MAX_DISTANCE);

  let full_quality_bounce = !walking_mode;

  var s_pos = w_diff;
  var s_n = vec3<f32>(0.0); // zero normal marks sky/distant direction
  var s_rad = gi.sky_cap.rgb;
  if (b_hit.hit) {
    s_pos = b_hit.point;
    s_n = b_hit.normal;
    s_rad = evaluate_secondary_radiance(b_hit, w_diff, full_quality_bounce, false, &rng);
  }

  let cos_v = max(dot(n_v, w_diff), 0.0);
  let p_hat = luma(s_rad) * (cos_v * INV_PI);
  // While walking, floor cos_v at 0.05 so grazing samples cannot spike when reused;
  // on settled still frames keep exact unbiased cosine weighting down to 1e-4.
  let cos_floor = select(0.05, 1e-4, full_quality_bounce);
  let cos_min = select(0.02, 1e-4, full_quality_bounce);
  let w_contrib = select(0.0, PI / max(cos_v, cos_floor), p_hat > 1e-9 && cos_v > cos_min);

  var r_init: GiReservoir;
  r_init.sample_pos_m = vec4<f32>(s_pos, 1.0);
  r_init.sample_n_w = vec4<f32>(s_n, w_contrib);
  r_init.sample_rad_p = vec4<f32>(s_rad, p_hat);
  r_init.vis_pos_n = vec4<f32>(x_v, pack_oct_normal(n_v));
  res_out[idx] = r_init;

  // --- Ray-Traced Glossy Reflection Sample (GGX VNDF against real triangles) ---
  let s_dim = textureDimensions(t_surface);
  let s_coord = clamp(vec2<i32>(floor(uv * vec2<f32>(s_dim))), vec2<i32>(0), vec2<i32>(s_dim) - vec2<i32>(1));
  let surf = select(textureLoad(t_surface, s_coord, 0), vec4<f32>(0.04, 0.04, 0.04, materials[prim_mat_idx].v0.y), standalone);
  let spec_strength = max(surf.r, max(surf.g, surf.b));
  var spec_rad = vec3<f32>(0.0);
  var spec_dist = 0.0;

  if (spec_strength > 1e-4) {
    let sss_mode = (gi.dims.w & 16u) != 0u;
    let raw_r = select(surf.a, surf.a / 0.45, sss_mode && !standalone);
    let rough = clamp(raw_r, MIN_ROUGHNESS, 1.0);
    let reuse_diffuse_rough = select(0.65, 0.25, !full_quality_bounce);
    let reuse_spec_cap = select(0.08, 0.25, !full_quality_bounce);
    if (rough > reuse_diffuse_rough && spec_strength < reuse_spec_cap) {
      // Matte / rough dielectric surfaces: reuse the unbiased diffuse bounce radiance.
      spec_rad = min(max(s_rad, vec3<f32>(0.0)), vec3<f32>(gi.sky_cap.w));
    } else {
      let a = rough * rough;
      let su1 = fract(radical_inverse(h_idx, 5u) + cp_su1);
      let su2 = fract(radical_inverse(h_idx, 7u) + cp_su2);
      let half_v = select(sample_ggx_vndf(n_v, v, a, su1, su2), n_v, rough <= 0.055);
      let l_spec = reflect(-v, half_v);
      let nl = dot(n_v, l_spec);
      if (nl > 1e-4) {
        let sh = intersect_scene_opaque(ray_origin, l_spec, EPSILON, MAX_DISTANCE);
        var l_in = gi.sky_cap.rgb;
        if (sh.hit) {
          spec_dist = sh.t;
          l_in = evaluate_secondary_radiance(sh, l_spec, full_quality_bounce, true, &rng);
          // Secondary glossy bounce on stationary frames for crisp mirrors/brass.
          if (full_quality_bounce) {
            let smat = materials[sh.mat_idx];
            if (smat.v0.y < 0.25 && smat.v0.z > 0.5) {
              let s_orig = sh.point + sh.geo_normal * EPSILON;
              let r2 = reflect(l_spec, sh.normal);
              if (dot(sh.normal, r2) > 0.0) {
                let sh2 = intersect_scene_opaque(s_orig, r2, EPSILON, MAX_DISTANCE);
                if (sh2.hit) {
                  l_in += smat.v1.xyz * evaluate_secondary_radiance(sh2, r2, true, true, &rng);
                } else {
                  l_in += smat.v1.xyz * gi.sky_cap.rgb;
                }
              }
            }
          }
        }
        let nv = max(dot(n_v, v), 1e-4);
        let lam_v = smith_lambda(nv, a);
        let lam_l = smith_lambda(nl, a);
        let g2_g1 = (1.0 + lam_v) / max(1.0 + lam_v + lam_l, 1e-4);
        var w_spec = vec3<f32>(1.0);
        if (rough > 0.055) {
          let ess = sample_ess_lut(nv, rough);
          w_spec = vec3<f32>(clamp(g2_g1 / max(ess, 0.08), 0.0, 4.0));
          if (has_prim_mat) {
            let pmat = materials[prim_mat_idx];
            if (pmat.v1.w <= 0.0) {
              let p_met = clamp(pmat.v0.z, 0.0, 1.0);
              let p_f0 = mix(vec3<f32>(dielectric_f0(pmat.v0.w)), pmat.v1.xyz, p_met);
              let vh = clamp(dot(v, half_v), 0.0, 1.0);
              var f_vh = schlick_f(p_f0, vh);
              if (pmat.v7.x >= 0.0) { f_vh = sample_fresnel_lut(u32(round(pmat.v7.x)), vh); }
              let env_f = env_brdf(p_f0, rough, nv);
              w_spec = clamp((f_vh * g2_g1) / max(env_f, vec3<f32>(1e-4)), vec3<f32>(0.0), vec3<f32>(4.0));
            }
          }
        }
        spec_rad = min(max(l_in * w_spec, vec3<f32>(0.0)), vec3<f32>(gi.sky_cap.w));
      }
    }
  }
  textureStore(out_raw_spec, vec2<i32>(pix), vec4<f32>(spec_rad, spec_dist));
}

// ============================================================================
// Pairwise MIS & Jacobian Helpers for Unbiased ReSTIR GI Reuse
// ============================================================================

fn target_pdf_at(x_v: vec3<f32>, n_v: vec3<f32>, r: GiReservoir) -> f32 {
  if (r.sample_pos_m.w <= 0.0 || r.sample_rad_p.w <= 0.0) { return 0.0; }
  let is_sky = dot(r.sample_n_w.xyz, r.sample_n_w.xyz) < 0.25;
  let dir = select(
    safe_normalize(r.sample_pos_m.xyz - x_v, n_v),
    safe_normalize(r.sample_pos_m.xyz, n_v),
    is_sky,
  );
  let cos_v = dot(n_v, dir);
  if (cos_v <= 1e-3) { return 0.0; }
  if (!is_sky && dot(r.sample_n_w.xyz, -dir) <= 1e-3) { return 0.0; }
  return luma(r.sample_rad_p.rgb) * (cos_v * INV_PI);
}

// Solid-angle Jacobian |J_{src -> dst}| = (cos(phi_dst) / cos(phi_src)) * (d_src^2 / d_dst^2).
fn compute_jacobian(src_xv: vec3<f32>, dst_xv: vec3<f32>, r: GiReservoir) -> f32 {
  if (dot(r.sample_n_w.xyz, r.sample_n_w.xyz) < 0.25) { return 1.0; }
  let to_src = src_xv - r.sample_pos_m.xyz;
  let to_dst = dst_xv - r.sample_pos_m.xyz;
  let d2_src = dot(to_src, to_src);
  let d2_dst = dot(to_dst, to_dst);
  if (d2_src <= 1e-8 || d2_dst <= 1e-8) { return 0.0; }
  let cos_src = dot(r.sample_n_w.xyz, to_src / sqrt(d2_src));
  let cos_dst = dot(r.sample_n_w.xyz, to_dst / sqrt(d2_dst));
  if (cos_src <= 1e-4 || cos_dst <= 1e-4) { return 0.0; }
  return (cos_dst * d2_src) / (cos_src * d2_dst);
}

// ============================================================================
// ENTRY POINT 3: ReSTIR GI Temporal Reuse (Velocity + Pairwise MIS)
// ============================================================================

@compute @workgroup_size(8, 8, 1)
fn restir_temporal(@builtin(global_invocation_id) gid: vec3<u32>) {
  let gi_w = gi.dims.x;
  let gi_h = gi.dims.y;
  let amort_mode = (gi.dims.w >> 7u) & 3u;
  let amort_phase = (gi.dims.w >> 9u) & 3u;
  let pix = amortise_pixel_coord(gid.x, gid.y, amort_mode, amort_phase);
  if (pix.x >= gi_w || pix.y >= gi_h) { return; }
  let idx = pix.y * gi_w + pix.x;
  let cur = res_in_a[idx];
  let gbuf = textureLoad(t_gbuf, vec2<i32>(pix), 0);
  if (cur.sample_pos_m.w <= 0.0 || gbuf.w >= 9e3) {
    res_out[idx] = cur;
    return;
  }

  let frame_idx = gi.dims.z;
  let lights_changed = (gi.dims.w & 4u) != 0u;
  // Once camera and lights have stayed stationary for 8+ frames, denoise_temporal
  // already accumulates each frame's QMC + spatially reused sample; skipping
  // reservoir carry-over eliminates Markov autocorrelation across 64 still frames.
  let still_settled = (gi.dims.w & 32u) != 0u;
  if (frame_idx == 0u || lights_changed || still_settled) {
    res_out[idx] = cur;
    return;
  }

  let x_v = cur.vis_pos_n.xyz;
  let n_v = unpack_oct_normal(cur.vis_pos_n.w);
  let uv = (vec2<f32>(f32(pix.x), f32(pix.y)) + 0.5) / vec2<f32>(f32(gi_w), f32(gi_h));

  // Reproject using exact world position + TAA moving-node velocity buffer when present.
  let prev_clip = gi.prev_vp * vec4<f32>(x_v, 1.0);
  var prev_uv = vec2<f32>(-1.0);
  if (prev_clip.w > 1e-5) {
    let p_ndc = prev_clip.xy / prev_clip.w;
    prev_uv = vec2<f32>(p_ndc.x * 0.5 + 0.5, 0.5 - p_ndc.y * 0.5);
  }
  if ((gi.dims.w & 1u) != 0u) {
    let v_dim = textureDimensions(t_velocity);
    let vc = clamp(vec2<i32>(floor(uv * vec2<f32>(v_dim))), vec2<i32>(0), vec2<i32>(v_dim) - vec2<i32>(1));
    let vel = textureLoad(t_velocity, vc, 0).rg;
    let cam_vel = uv - prev_uv;
    let dv = vel - cam_vel;
    if (dot(dv, dv) > 1e-7) {
      prev_uv = uv - vel;
    }
  }

  if (prev_uv.x < 0.0 || prev_uv.y < 0.0 || prev_uv.x >= 1.0 || prev_uv.y >= 1.0) {
    res_out[idx] = cur;
    return;
  }

  let prev_packed = bitcast<u32>(gi.depth_proj.y);
  let prev_gi_w = select(gi_w, prev_packed & 0xFFFFu, (prev_packed & 0xFFFFu) > 0u);
  let prev_gi_h = select(gi_h, prev_packed >> 16u, (prev_packed >> 16u) > 0u);
  let p_coord = clamp(
    vec2<i32>(floor(prev_uv * vec2<f32>(f32(prev_gi_w), f32(prev_gi_h)))),
    vec2<i32>(0),
    vec2<i32>(i32(prev_gi_w) - 1, i32(prev_gi_h) - 1),
  );
  let p_idx = u32(p_coord.y) * prev_gi_w + u32(p_coord.x);
  let prev = res_in_b[p_idx];
  let prev_gb = textureLoad(t_prev_gbuf, p_coord, 0);

  if (prev.sample_pos_m.w <= 0.0 || prev_gb.w >= 9e3) {
    res_out[idx] = cur;
    return;
  }

  let prev_x = prev.vis_pos_n.xyz;
  let prev_n = unpack_oct_normal(prev.vis_pos_n.w);
  let dist_thresh = max(0.08 * gbuf.w, 0.05);
  if (dot(n_v, prev_n) < 0.90 || distance(x_v, prev_x) > dist_thresh) {
    res_out[idx] = cur;
    return;
  }

  // Pairwise MIS temporal combination (1 neighbor: prev).
  // Taper temporal reservoir cap on settled still frames so denoise_temporal
  // averages more independent QMC samples instead of correlated repeats.
  let eff_m_cap = select(MAX_RESERVOIR_M, 2.0, frame_idx >= 12u);
  let c_c = cur.sample_pos_m.w;
  let c_p = min(prev.sample_pos_m.w, eff_m_cap);

  let j_p_to_c = compute_jacobian(prev_x, x_v, prev);
  let p_at_c_of_prev = select(0.0, target_pdf_at(x_v, n_v, prev), j_p_to_c >= 0.25 && j_p_to_c <= 4.0);

  let j_c_to_p = compute_jacobian(x_v, prev_x, cur);
  let p_at_p_of_cur = select(0.0, target_pdf_at(prev_x, prev_n, cur), j_c_to_p >= 0.25 && j_c_to_p <= 4.0);

  // MIS weight for previous sample y_p.
  var w_prev = 0.0;
  if (p_at_c_of_prev > 0.0 && prev.sample_n_w.w > 0.0) {
    let num_p = c_p * prev.sample_rad_p.w;
    let den_p = num_p + c_c * (p_at_c_of_prev * j_p_to_c);
    let m_p = select(0.0, num_p / den_p, den_p > 1e-12);
    w_prev = m_p * p_at_c_of_prev * prev.sample_n_w.w * j_p_to_c;
  }

  // MIS weight for current canonical sample y_c.
  var w_cur = 0.0;
  if (cur.sample_rad_p.w > 0.0 && cur.sample_n_w.w > 0.0) {
    let num_c = c_c * cur.sample_rad_p.w;
    let den_c = num_c + c_p * (p_at_p_of_cur * j_c_to_p);
    let m_c = select(1.0, num_c / den_c, den_c > 1e-12);
    w_cur = m_c * cur.sample_rad_p.w * cur.sample_n_w.w;
  }

  let w_sum = w_cur + w_prev;
  var rng = rng_init(pix.x, pix.y, frame_idx, gi.lut_offsets.w + 97u);
  var out_r = cur;
  if (w_sum > 1e-12 && rng_f32(&rng) * w_sum < w_prev) {
    out_r.sample_pos_m = vec4<f32>(prev.sample_pos_m.xyz, min(c_c + c_p, MAX_RESERVOIR_M));
    out_r.sample_n_w = vec4<f32>(prev.sample_n_w.xyz, w_sum / max(p_at_c_of_prev, 1e-9));
    out_r.sample_rad_p = vec4<f32>(prev.sample_rad_p.rgb, p_at_c_of_prev);
  } else {
    out_r.sample_pos_m.w = min(c_c + c_p, MAX_RESERVOIR_M);
    out_r.sample_n_w.w = select(0.0, w_sum / max(cur.sample_rad_p.w, 1e-9), cur.sample_rad_p.w > 1e-9);
  }
  res_out[idx] = out_r;
}

// ============================================================================
// ENTRY POINT 4: ReSTIR GI Spatial Reuse (Pairwise MIS + Firefly Clamp)
// ============================================================================

@compute @workgroup_size(8, 8, 1)
fn restir_spatial(@builtin(global_invocation_id) gid: vec3<u32>) {
  let gi_w = gi.dims.x;
  let gi_h = gi.dims.y;
  let amort_mode = (gi.dims.w >> 7u) & 3u;
  let amort_phase = (gi.dims.w >> 9u) & 3u;
  let pix = amortise_pixel_coord(gid.x, gid.y, amort_mode, amort_phase);
  if (pix.x >= gi_w || pix.y >= gi_h) { return; }
  let idx = pix.y * gi_w + pix.x;
  let cur = res_in_a[idx];
  let gbuf = textureLoad(t_gbuf, vec2<i32>(pix), 0);

  if (cur.sample_pos_m.w <= 0.0 || gbuf.w >= 9e3) {
    textureStore(out_raw_diff, vec2<i32>(pix), vec4<f32>(0.0));
    return;
  }

  let x_v = cur.vis_pos_n.xyz;
  let n_v = unpack_oct_normal(cur.vis_pos_n.w);
  let frame_idx = gi.dims.z;
  let walking_mode = (gi.dims.w & (64u | 2048u)) != 0u;
  let cap = gi.sky_cap.w;
  let floor_bound = max(0.35 / max(gi.eye_exp.w, 1e-6), 1e-3);
  var rng = rng_init(pix.x, pix.y, frame_idx, gi.lut_offsets.w + 211u);
  let radius = min(max(gi.depth_proj.z, 4.0), max(f32(min(gi_w, gi_h)) * 0.12, 4.0));

  // Use 3 spatial neighbors with 1-vis-ray RIS while walking (fast, firefly-clamped)
  // and 5 spatial neighbors with unbiased Rao-Blackwellized pairwise MIS when still.
  let k_neighbors: u32 = select(5u, 3u, walking_mode);
  let inv_k = 1.0 / f32(k_neighbors);
  let c_c = cur.sample_pos_m.w;

  // Running reservoir mean luminance: read temporal histMoments.x (binding 12) and
  // guard against fresh/disoccluded pixels with a trimmed local reservoir mean.
  let hm = textureLoad(t_prev_gbuf, vec2<i32>(pix), 0);
  let has_hist_mean = frame_idx > 0u && hm.z >= 2.0 && hm.x > 0.0;
  var local_l_sum = 0.0;
  var local_l_max = 0.0;
  var local_l_cnt = 0.0;

  let cur_l = luma(cur.sample_rad_p.rgb);
  if (cur.sample_rad_p.w > 1e-9) {
    local_l_sum += cur_l;
    local_l_max = max(local_l_max, cur_l);
    local_l_cnt += 1.0;
  }

  var nb_idxs: array<u32, 5>;
  var nb_valid: array<bool, 5>;
  let base_ang = rng_f32(&rng) * TWO_PI;
  for (var k = 0u; k < k_neighbors; k += 1u) {
    nb_idxs[k] = idx;
    nb_valid[k] = false;
    let ang = base_ang + (f32(k) + rng_f32(&rng)) * (TWO_PI * inv_k);
    let rad = sqrt(max(rng_f32(&rng), 0.08)) * radius;
    let nx_i = clamp(i32(pix.x) + i32(round(cos(ang) * rad)), 0, i32(gi_w) - 1);
    let ny_i = clamp(i32(pix.y) + i32(round(sin(ang) * rad)), 0, i32(gi_h) - 1);
    if (nx_i == i32(pix.x) && ny_i == i32(pix.y)) { continue; }
    let n_idx = u32(ny_i) * gi_w + u32(nx_i);
    let nb = res_in_a[n_idx];
    let nb_gb = textureLoad(t_gbuf, vec2<i32>(nx_i, ny_i), 0);
    if (nb.sample_pos_m.w <= 0.0 || nb_gb.w >= 9e3) { continue; }
    let nb_n = unpack_oct_normal(nb.vis_pos_n.w);
    if (dot(n_v, nb_n) < 0.90 || abs(gbuf.w - nb_gb.w) > max(0.08 * gbuf.w, 0.05)) { continue; }
    nb_idxs[k] = n_idx;
    nb_valid[k] = true;
    let nl = luma(nb.sample_rad_p.rgb);
    if (nb.sample_rad_p.w > 1e-9) {
      local_l_sum += nl;
      local_l_max = max(local_l_max, nl);
      local_l_cnt += 1.0;
    }
  }

  let trimmed_mean = select(
    select(0.0, local_l_sum / max(local_l_cnt, 1.0), local_l_cnt > 0.0),
    (local_l_sum - local_l_max) / max(local_l_cnt - 1.0, 1.0),
    local_l_cnt >= 3.0,
  );
  let running_mean = select(trimmed_mean, max(hm.x, trimmed_mean * 0.5), has_hist_mean);

  // Walking / moving frames use 1-visibility-ray RIS across K=3 neighbors (cutting
  // spatial BVH rays from 10/px down to 1/px), while stationary frames evaluate
  // Rao-Blackwellized pairwise MIS across K=3 neighbors (3/px vs 10/px).
  var diff_rad = vec3<f32>(0.0);

  if (walking_mode) {
    var w_sum = 0.0;
    var chosen_is_cur = true;
    var chosen_nb_idx = idx;
    var chosen_p = cur.sample_rad_p.w;
    var chosen_j = 1.0;
    var m_c_acc = 0.0;

    for (var k = 0u; k < k_neighbors; k += 1u) {
      if (!nb_valid[k]) {
        m_c_acc += inv_k;
        continue;
      }
      let nb = res_in_a[nb_idxs[k]];
      let nb_x = nb.vis_pos_n.xyz;
      let nb_n = unpack_oct_normal(nb.vis_pos_n.w);
      let c_q = min(nb.sample_pos_m.w, MAX_RESERVOIR_M);

      let j_c_to_q = compute_jacobian(x_v, nb_x, cur);
      let p_q_of_c = select(0.0, target_pdf_at(nb_x, nb_n, cur), j_c_to_q >= 0.25 && j_c_to_q <= 4.0);
      let num_c = (c_c * inv_k) * cur.sample_rad_p.w;
      let den_c = num_c + c_q * (p_q_of_c * j_c_to_q);
      m_c_acc += inv_k * select(1.0, num_c / den_c, den_c > 1e-12);

      let j_q_to_c = compute_jacobian(nb_x, x_v, nb);
      if (j_q_to_c < 0.25 || j_q_to_c > 4.0 || nb.sample_n_w.w <= 0.0) { continue; }
      let p_c_of_q = target_pdf_at(x_v, n_v, nb);
      if (p_c_of_q <= 1e-9) { continue; }
      let num_q = c_q * nb.sample_rad_p.w;
      let den_q = num_q + (c_c * inv_k) * (p_c_of_q * j_q_to_c);
      let m_q = inv_k * select(0.0, num_q / den_q, den_q > 1e-12);
      let w_q = m_q * p_c_of_q * nb.sample_n_w.w * j_q_to_c;
      w_sum += w_q;
      if (w_q > 0.0 && rng_f32(&rng) * w_sum < w_q) {
        chosen_is_cur = false;
        chosen_nb_idx = nb_idxs[k];
        chosen_p = p_c_of_q;
        chosen_j = j_q_to_c;
      }
    }

    let w_c = select(0.0, m_c_acc * cur.sample_rad_p.w * cur.sample_n_w.w, cur.sample_rad_p.w > 1e-9 && cur.sample_n_w.w > 0.0);
    w_sum += w_c;
    if (w_c > 0.0 && rng_f32(&rng) * w_sum < w_c) {
      chosen_is_cur = true;
      chosen_p = cur.sample_rad_p.w;
      chosen_j = 1.0;
    }

    var use_cur_fallback = chosen_is_cur;
    if (!chosen_is_cur && w_sum > 1e-12 && chosen_p > 1e-9) {
      let nb = res_in_a[chosen_nb_idx];
      let is_sky_q = dot(nb.sample_n_w.xyz, nb.sample_n_w.xyz) < 0.25;
      var dir_q: vec3<f32>;
      var vis_ok = true;
      if (is_sky_q) {
        dir_q = safe_normalize(nb.sample_pos_m.xyz, n_v);
      } else {
        let to_s = nb.sample_pos_m.xyz - x_v;
        let dist = length(to_s);
        if (dist <= 2.0 * EPSILON) {
          vis_ok = false;
        } else {
          dir_q = to_s / dist;
          if (occluded_scene(x_v + n_v * EPSILON, dir_q, dist - 2.0 * EPSILON)) {
            vis_ok = false;
          }
        }
      }
      if (vis_ok) {
        let cos_vq = max(dot(n_v, dir_q), 0.0);
        let contrib = nb.sample_rad_p.rgb * (cos_vq * INV_PI * (w_sum / chosen_p));
        diff_rad = clamp_firefly_radiance(contrib, running_mean, FIREFLY_CLAMP_MULT, floor_bound, cap);
      } else {
        use_cur_fallback = true;
      }
    }
    if (use_cur_fallback && cur.sample_rad_p.w > 1e-9 && cur.sample_n_w.w > 0.0) {
      let is_sky_c = dot(cur.sample_n_w.xyz, cur.sample_n_w.xyz) < 0.25;
      let dir_c = select(
        safe_normalize(cur.sample_pos_m.xyz - x_v, n_v),
        safe_normalize(cur.sample_pos_m.xyz, n_v),
        is_sky_c,
      );
      let cos_vc = max(dot(n_v, dir_c), 0.0);
      let w_final = select(cur.sample_n_w.w, w_sum / cur.sample_rad_p.w, chosen_is_cur && w_sum > 1e-12);
      let contrib = cur.sample_rad_p.rgb * (cos_vc * INV_PI * w_final);
      diff_rad = clamp_firefly_radiance(contrib, running_mean, FIREFLY_CLAMP_MULT, floor_bound, cap);
    }
  } else {
    var m_c_acc = 0.0;
    for (var k = 0u; k < k_neighbors; k += 1u) {
      if (!nb_valid[k]) {
        m_c_acc += inv_k;
        continue;
      }
      let nb = res_in_a[nb_idxs[k]];
      let nb_x = nb.vis_pos_n.xyz;
      let nb_n = unpack_oct_normal(nb.vis_pos_n.w);
      let c_q = min(nb.sample_pos_m.w, MAX_RESERVOIR_M);

      // Pairwise MIS contribution to canonical sample y_c against neighbor q (with exact visibility).
      let j_c_to_q = compute_jacobian(x_v, nb_x, cur);
      var p_q_of_c = select(0.0, target_pdf_at(nb_x, nb_n, cur), j_c_to_q >= 0.25 && j_c_to_q <= 4.0);
      if (p_q_of_c > 1e-9 && dot(cur.sample_n_w.xyz, cur.sample_n_w.xyz) >= 0.25) {
        let to_cs = cur.sample_pos_m.xyz - nb_x;
        let c_dist = length(to_cs);
        if (c_dist <= 2.0 * EPSILON || occluded_scene(nb_x + nb_n * EPSILON, to_cs / c_dist, c_dist - 2.0 * EPSILON)) {
          p_q_of_c = 0.0;
        }
      }
      let num_c = (c_c * inv_k) * cur.sample_rad_p.w;
      let den_c = num_c + c_q * (p_q_of_c * j_c_to_q);
      m_c_acc += inv_k * select(1.0, num_c / den_c, den_c > 1e-12);

      let j_q_to_c = compute_jacobian(nb_x, x_v, nb);
      if (j_q_to_c < 0.25 || j_q_to_c > 4.0 || nb.sample_n_w.w <= 0.0) { continue; }
      let p_c_of_q = target_pdf_at(x_v, n_v, nb);
      if (p_c_of_q <= 1e-9) { continue; }

      let is_sky_q = dot(nb.sample_n_w.xyz, nb.sample_n_w.xyz) < 0.25;
      var dir_q: vec3<f32>;
      if (is_sky_q) {
        dir_q = safe_normalize(nb.sample_pos_m.xyz, n_v);
      } else {
        let to_s = nb.sample_pos_m.xyz - x_v;
        let dist = length(to_s);
        if (dist <= 2.0 * EPSILON) { continue; }
        dir_q = to_s / dist;
        if (occluded_scene(x_v + n_v * EPSILON, dir_q, dist - 2.0 * EPSILON)) {
          continue;
        }
      }

      let num_q = c_q * nb.sample_rad_p.w;
      let den_q = num_q + (c_c * inv_k) * (p_c_of_q * j_q_to_c);
      let m_q = inv_k * select(0.0, num_q / den_q, den_q > 1e-12);
      let cos_vq = max(dot(n_v, dir_q), 0.0);
      diff_rad += nb.sample_rad_p.rgb * (cos_vq * INV_PI * m_q * nb.sample_n_w.w * j_q_to_c);
    }

    if (cur.sample_rad_p.w > 1e-9 && cur.sample_n_w.w > 0.0) {
      let is_sky_c = dot(cur.sample_n_w.xyz, cur.sample_n_w.xyz) < 0.25;
      let dir_c = select(
        safe_normalize(cur.sample_pos_m.xyz - x_v, n_v),
        safe_normalize(cur.sample_pos_m.xyz, n_v),
        is_sky_c,
      );
      let cos_vc = max(dot(n_v, dir_c), 0.0);
      diff_rad += cur.sample_rad_p.rgb * (cos_vc * INV_PI * m_c_acc * cur.sample_n_w.w);
    }
  }

  if (walking_mode) {
    diff_rad = clamp_firefly_radiance(diff_rad, running_mean, FIREFLY_CLAMP_MULT, floor_bound, cap);
  } else {
    diff_rad = min(max(diff_rad, vec3<f32>(0.0)), vec3<f32>(cap));
  }
  textureStore(out_raw_diff, vec2<i32>(pix), vec4<f32>(diff_rad, 1.0));
}
