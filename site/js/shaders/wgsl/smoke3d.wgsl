// smoke3d.wgsl — 3D incompressible Boussinesq smoke compute kernels
// mirroring `crates/simbiguity-fluids/src/{stable,advect,multigrid,poisson}.rs`.
//
// Determinism rule: every entry point is a pure gather (each thread writes
// only its own cell or face; zero atomics; fixed V-cycle count and Chebyshev
// damped-Jacobi weights; fixed-shape tree reduction for readouts).

struct SimParams {
  dims_cell: vec4<f32>,      // nx, ny, nz, cell_size (h)
  phys0: vec4<f32>,          // dt, gravity, thermal_expansion (beta), ambient_temp
  phys1: vec4<f32>,          // smoke_weight, cooling_rate, smoke_decay, vorticity
  bc_xy: vec4<f32>,          // bc_x_lo, bc_x_hi, bc_y_lo, bc_y_hi (0=Wall,1=Open,2=Inflow)
  bc_z_in: vec4<f32>,        // bc_z_lo, bc_z_hi, inflow_x_lo, inflow_x_hi
  emit_pos_r: vec4<f32>,     // centre.x, centre.y, centre.z, radius
  emit_props: vec4<f32>,     // smoke_rate, temperature, jitter, active
  emit_vel_seed: vec4<f32>,  // vx, vy, vz, seed
  solid_lo_cnt: vec4<f32>,   // lo.x, lo.y, lo.z, solid_count
  solid_hi_vs: vec4<f32>,    // hi.x, hi.y, hi.z, volume_scale
  mg_cfg: vec4<f32>,         // v_cycles, omega0, omega1, coarse_omega
  light_ext: vec4<f32>,      // light.x, light.y, light.z, extinction
};

struct StepParams {
  // wobble_x, wobble_y, wobble_z, emitter_override (<0 uses sim.emit_props.w)
  wobble_active: vec4<f32>,
};

struct MgParams {
  // level dims (nx, ny, nz), flags: bit0=is_level0, bit1=from_zero, bit2=is_residual
  dims_flags: vec4<u32>,
  // partner dims (fine dims for restrict/prolong), extra (count for reduce_stats_pass)
  partner_dims: vec4<u32>,
  // omega, restrict_scale, unused, unused
  scalars: vec4<f32>,
  // physical-domain stencil axis weights (wx, wy, wz, 0) = (n_l / n_0)^2 * 4^l
  axis_w: vec4<f32>,
  // physical-domain Open-boundary weights = axis_w * 2 / (1 + n_l / n_0)
  open_w: vec4<f32>,
};

@group(0) @binding(0) var<uniform> sim: SimParams;
@group(0) @binding(1) var<uniform> step_u: StepParams;

// Physics / advection / vorticity / stats storage buffers (unique binding per role/type)
@group(1) @binding(0) var<storage, read> buf_r0: array<f32>;
@group(1) @binding(1) var<storage, read> buf_r1: array<f32>;
@group(1) @binding(2) var<storage, read> buf_r2: array<f32>;
@group(1) @binding(3) var<storage, read> buf_r3: array<f32>;
@group(1) @binding(4) var<storage, read> buf_r4: array<f32>;

@group(1) @binding(5) var<storage, read_write> buf_w0: array<f32>;
@group(1) @binding(6) var<storage, read_write> buf_w1: array<f32>;
@group(1) @binding(7) var<storage, read_write> buf_w2: array<f32>;
@group(1) @binding(8) var<storage, read_write> buf_w3: array<f32>;
@group(1) @binding(9) var<storage, read_write> buf_w4: array<f32>;

// Multigrid bindings
@group(1) @binding(10) var<uniform> mg: MgParams;
@group(1) @binding(11) var<storage, read> mg_in0: array<f32>;
@group(1) @binding(12) var<storage, read> mg_in1: array<f32>;
@group(1) @binding(13) var<storage, read> mg_kinds: array<u32>;
@group(1) @binding(14) var<storage, read_write> mg_out: array<f32>;

// 3D rgba16float storage volume for zero-readback rendering
@group(1) @binding(15) var vol_out: texture_storage_3d<rgba16float, write>;

// Tree-reduction stats buffers
@group(1) @binding(16) var<storage, read_write> stats_out: array<vec4<f32>>;
@group(1) @binding(17) var<storage, read> stats_in: array<vec4<f32>>;

fn grid_dims() -> vec3<u32> {
  return vec3<u32>(
    u32(sim.dims_cell.x + 0.5),
    u32(sim.dims_cell.y + 0.5),
    u32(sim.dims_cell.z + 0.5),
  );
}

fn cidx(i: u32, j: u32, k: u32, n: vec3<u32>) -> u32 {
  return i + n.x * (j + n.y * k);
}

fn f0idx(i: u32, j: u32, k: u32, n: vec3<u32>) -> u32 {
  return i + (n.x + 1u) * (j + n.y * k);
}

fn f1idx(i: u32, j: u32, k: u32, n: vec3<u32>) -> u32 {
  return i + n.x * (j + (n.y + 1u) * k);
}

fn f2idx(i: u32, j: u32, k: u32, n: vec3<u32>) -> u32 {
  return i + n.x * (j + n.y * k);
}

fn is_solid_cell(i: u32, j: u32, k: u32) -> bool {
  if (sim.solid_lo_cnt.w < 0.5) { return false; }
  let h = sim.dims_cell.w;
  let p = (vec3<f32>(f32(i), f32(j), f32(k)) + 0.5) * h;
  return all(p >= sim.solid_lo_cnt.xyz) && all(p <= sim.solid_hi_vs.xyz);
}

fn emitter_is_on() -> bool {
  let is_on = select(sim.emit_props.w, step_u.wobble_active.w, step_u.wobble_active.w >= 0.0);
  return is_on > 0.5;
}

fn is_emitter_cell(i: u32, j: u32, k: u32) -> bool {
  if (!emitter_is_on()) { return false; }
  if (is_solid_cell(i, j, k)) { return false; }
  let h = sim.dims_cell.w;
  let p = (vec3<f32>(f32(i), f32(j), f32(k)) + 0.5) * h;
  let d = p - sim.emit_pos_r.xyz;
  let r = sim.emit_pos_r.w;
  return dot(d, d) <= r * r;
}

// Returns vec2(is_fixed, fixed_value) matching `Grid::classify`.
fn face_bc(axis: u32, i: u32, j: u32, k: u32, n: vec3<u32>) -> vec2<f32> {
  if (axis == 0u) {
    let left_solid = (i > 0u) && is_solid_cell(i - 1u, j, k);
    let right_solid = (i < n.x) && is_solid_cell(i, j, k);
    if (left_solid || right_solid) { return vec2<f32>(1.0, 0.0); }
    if (i == 0u) {
      let bc = u32(sim.bc_xy.x + 0.5);
      if (bc == 1u) { return vec2<f32>(0.0, 0.0); }
      if (bc == 2u) { return vec2<f32>(1.0, sim.bc_z_in.z); }
      return vec2<f32>(1.0, 0.0);
    }
    if (i == n.x) {
      let bc = u32(sim.bc_xy.y + 0.5);
      if (bc == 1u) { return vec2<f32>(0.0, 0.0); }
      if (bc == 2u) { return vec2<f32>(1.0, -sim.bc_z_in.w); }
      return vec2<f32>(1.0, 0.0);
    }
    return vec2<f32>(0.0, 0.0);
  }
  if (axis == 1u) {
    let lo_solid = (j > 0u) && is_solid_cell(i, j - 1u, k);
    let hi_solid = (j < n.y) && is_solid_cell(i, j, k);
    if (lo_solid || hi_solid) { return vec2<f32>(1.0, 0.0); }
    if (j == 0u) {
      let bc = u32(sim.bc_xy.z + 0.5);
      if (bc == 1u) { return vec2<f32>(0.0, 0.0); }
      return vec2<f32>(1.0, 0.0);
    }
    if (j == n.y) {
      let bc = u32(sim.bc_xy.w + 0.5);
      if (bc == 1u) { return vec2<f32>(0.0, 0.0); }
      return vec2<f32>(1.0, 0.0);
    }
    return vec2<f32>(0.0, 0.0);
  }
  let lo_solid = (k > 0u) && is_solid_cell(i, j, k - 1u);
  let hi_solid = (k < n.z) && is_solid_cell(i, j, k);
  if (lo_solid || hi_solid) { return vec2<f32>(1.0, 0.0); }
  if (k == 0u) {
    let bc = u32(sim.bc_z_in.x + 0.5);
    if (bc == 1u) { return vec2<f32>(0.0, 0.0); }
    return vec2<f32>(1.0, 0.0);
  }
  if (k == n.z) {
    let bc = u32(sim.bc_z_in.y + 0.5);
    if (bc == 1u) { return vec2<f32>(0.0, 0.0); }
    return vec2<f32>(1.0, 0.0);
  }
  return vec2<f32>(0.0, 0.0);
}

fn trilerp_f0(p: vec3<f32>, n: vec3<u32>, h: f32) -> f32 {
  let lx = n.x + 1u;
  let ly = n.y;
  let lz = n.z;
  let gx = clamp(p.x / h, 0.0, f32(lx - 1u));
  let gy = clamp(p.y / h - 0.5, 0.0, f32(ly - 1u));
  let gz = clamp(p.z / h - 0.5, 0.0, f32(lz - 1u));
  let x0 = min(u32(gx), lx - 2u);
  let y0 = min(u32(gy), ly - 2u);
  let z0 = min(u32(gz), lz - 2u);
  let x1 = min(x0 + 1u, lx - 1u);
  let y1 = min(y0 + 1u, ly - 1u);
  let z1 = min(z0 + 1u, lz - 1u);
  let tx = gx - f32(x0);
  let ty = gy - f32(y0);
  let tz = gz - f32(z0);
  let c000 = buf_r0[f0idx(x0, y0, z0, n)];
  let c100 = buf_r0[f0idx(x1, y0, z0, n)];
  let c010 = buf_r0[f0idx(x0, y1, z0, n)];
  let c110 = buf_r0[f0idx(x1, y1, z0, n)];
  let c001 = buf_r0[f0idx(x0, y0, z1, n)];
  let c101 = buf_r0[f0idx(x1, y0, z1, n)];
  let c011 = buf_r0[f0idx(x0, y1, z1, n)];
  let c111 = buf_r0[f0idx(x1, y1, z1, n)];
  let c00 = mix(c000, c100, tx);
  let c10 = mix(c010, c110, tx);
  let c01 = mix(c001, c101, tx);
  let c11 = mix(c011, c111, tx);
  return mix(mix(c00, c10, ty), mix(c01, c11, ty), tz);
}

fn trilerp_f1(p: vec3<f32>, n: vec3<u32>, h: f32) -> f32 {
  let lx = n.x;
  let ly = n.y + 1u;
  let lz = n.z;
  let gx = clamp(p.x / h - 0.5, 0.0, f32(lx - 1u));
  let gy = clamp(p.y / h, 0.0, f32(ly - 1u));
  let gz = clamp(p.z / h - 0.5, 0.0, f32(lz - 1u));
  let x0 = min(u32(gx), lx - 2u);
  let y0 = min(u32(gy), ly - 2u);
  let z0 = min(u32(gz), lz - 2u);
  let x1 = min(x0 + 1u, lx - 1u);
  let y1 = min(y0 + 1u, ly - 1u);
  let z1 = min(z0 + 1u, lz - 1u);
  let tx = gx - f32(x0);
  let ty = gy - f32(y0);
  let tz = gz - f32(z0);
  let c000 = buf_r1[f1idx(x0, y0, z0, n)];
  let c100 = buf_r1[f1idx(x1, y0, z0, n)];
  let c010 = buf_r1[f1idx(x0, y1, z0, n)];
  let c110 = buf_r1[f1idx(x1, y1, z0, n)];
  let c001 = buf_r1[f1idx(x0, y0, z1, n)];
  let c101 = buf_r1[f1idx(x1, y0, z1, n)];
  let c011 = buf_r1[f1idx(x0, y1, z1, n)];
  let c111 = buf_r1[f1idx(x1, y1, z1, n)];
  let c00 = mix(c000, c100, tx);
  let c10 = mix(c010, c110, tx);
  let c01 = mix(c001, c101, tx);
  let c11 = mix(c011, c111, tx);
  return mix(mix(c00, c10, ty), mix(c01, c11, ty), tz);
}

fn trilerp_f2(p: vec3<f32>, n: vec3<u32>, h: f32) -> f32 {
  let lx = n.x;
  let ly = n.y;
  let lz = n.z + 1u;
  let gx = clamp(p.x / h - 0.5, 0.0, f32(lx - 1u));
  let gy = clamp(p.y / h - 0.5, 0.0, f32(ly - 1u));
  let gz = clamp(p.z / h, 0.0, f32(lz - 1u));
  let x0 = min(u32(gx), lx - 2u);
  let y0 = min(u32(gy), ly - 2u);
  let z0 = min(u32(gz), lz - 2u);
  let x1 = min(x0 + 1u, lx - 1u);
  let y1 = min(y0 + 1u, ly - 1u);
  let z1 = min(z0 + 1u, lz - 1u);
  let tx = gx - f32(x0);
  let ty = gy - f32(y0);
  let tz = gz - f32(z0);
  let c000 = buf_r2[f2idx(x0, y0, z0, n)];
  let c100 = buf_r2[f2idx(x1, y0, z0, n)];
  let c010 = buf_r2[f2idx(x0, y1, z0, n)];
  let c110 = buf_r2[f2idx(x1, y1, z0, n)];
  let c001 = buf_r2[f2idx(x0, y0, z1, n)];
  let c101 = buf_r2[f2idx(x1, y0, z1, n)];
  let c011 = buf_r2[f2idx(x0, y1, z1, n)];
  let c111 = buf_r2[f2idx(x1, y1, z1, n)];
  let c00 = mix(c000, c100, tx);
  let c10 = mix(c010, c110, tx);
  let c01 = mix(c001, c101, tx);
  let c11 = mix(c011, c111, tx);
  return mix(mix(c00, c10, ty), mix(c01, c11, ty), tz);
}

fn velocity_at(p: vec3<f32>, n: vec3<u32>, h: f32) -> vec3<f32> {
  return vec3<f32>(trilerp_f0(p, n, h), trilerp_f1(p, n, h), trilerp_f2(p, n, h));
}

fn backtrace(p: vec3<f32>, n: vec3<u32>, h: f32, dt: f32) -> vec3<f32> {
  let v0 = velocity_at(p, n, h);
  if (all(v0 == vec3<f32>(0.0))) { return p; }
  let mid = p - 0.5 * dt * v0;
  let v1 = velocity_at(mid, n, h);
  return p - dt * v1;
}

fn sample_cell_r3(p: vec3<f32>, n: vec3<u32>, h: f32) -> f32 {
  let gx = clamp(p.x / h - 0.5, 0.0, f32(n.x - 1u));
  let gy = clamp(p.y / h - 0.5, 0.0, f32(n.y - 1u));
  let gz = clamp(p.z / h - 0.5, 0.0, f32(n.z - 1u));
  let x0 = min(u32(gx), n.x - 2u);
  let y0 = min(u32(gy), n.y - 2u);
  let z0 = min(u32(gz), n.z - 2u);
  let x1 = min(x0 + 1u, n.x - 1u);
  let y1 = min(y0 + 1u, n.y - 1u);
  let z1 = min(z0 + 1u, n.z - 1u);
  let tx = gx - f32(x0);
  let ty = gy - f32(y0);
  let tz = gz - f32(z0);
  let c000 = buf_r3[cidx(x0, y0, z0, n)];
  let c100 = buf_r3[cidx(x1, y0, z0, n)];
  let c010 = buf_r3[cidx(x0, y1, z0, n)];
  let c110 = buf_r3[cidx(x1, y1, z0, n)];
  let c001 = buf_r3[cidx(x0, y0, z1, n)];
  let c101 = buf_r3[cidx(x1, y0, z1, n)];
  let c011 = buf_r3[cidx(x0, y1, z1, n)];
  let c111 = buf_r3[cidx(x1, y1, z1, n)];
  let c00 = mix(c000, c100, tx);
  let c10 = mix(c010, c110, tx);
  let c01 = mix(c001, c101, tx);
  let c11 = mix(c011, c111, tx);
  return mix(mix(c00, c10, ty), mix(c01, c11, ty), tz);
}

fn sample_cell_pair_r3_r4(p: vec3<f32>, n: vec3<u32>, h: f32) -> vec2<f32> {
  let gx = clamp(p.x / h - 0.5, 0.0, f32(n.x - 1u));
  let gy = clamp(p.y / h - 0.5, 0.0, f32(n.y - 1u));
  let gz = clamp(p.z / h - 0.5, 0.0, f32(n.z - 1u));
  let x0 = min(u32(gx), n.x - 2u);
  let y0 = min(u32(gy), n.y - 2u);
  let z0 = min(u32(gz), n.z - 2u);
  let x1 = min(x0 + 1u, n.x - 1u);
  let y1 = min(y0 + 1u, n.y - 1u);
  let z1 = min(z0 + 1u, n.z - 1u);
  let tx = gx - f32(x0);
  let ty = gy - f32(y0);
  let tz = gz - f32(z0);

  let i000 = cidx(x0, y0, z0, n);
  let i100 = cidx(x1, y0, z0, n);
  let i010 = cidx(x0, y1, z0, n);
  let i110 = cidx(x1, y1, z0, n);
  let i001 = cidx(x0, y0, z1, n);
  let i101 = cidx(x1, y0, z1, n);
  let i011 = cidx(x0, y1, z1, n);
  let i111 = cidx(x1, y1, z1, n);

  let s00 = mix(buf_r3[i000], buf_r3[i100], tx);
  let s10 = mix(buf_r3[i010], buf_r3[i110], tx);
  let s01 = mix(buf_r3[i001], buf_r3[i101], tx);
  let s11 = mix(buf_r3[i011], buf_r3[i111], tx);
  let s = mix(mix(s00, s10, ty), mix(s01, s11, ty), tz);

  let t00 = mix(buf_r4[i000], buf_r4[i100], tx);
  let t10 = mix(buf_r4[i010], buf_r4[i110], tx);
  let t01 = mix(buf_r4[i001], buf_r4[i101], tx);
  let t11 = mix(buf_r4[i011], buf_r4[i111], tx);
  let t = mix(mix(t00, t10, ty), mix(t01, t11, ty), tz);
  return vec2<f32>(s, t);
}

// ── Stage 1: Semi-Lagrangian Advection ───────────────────────────────────

@compute @workgroup_size(4, 4, 4)
fn advect_scalars(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  if (gid.x >= n.x || gid.y >= n.y || gid.z >= n.z) { return; }
  let c = cidx(gid.x, gid.y, gid.z, n);
  if (is_solid_cell(gid.x, gid.y, gid.z)) {
    buf_w0[c] = buf_r3[c];
    buf_w1[c] = buf_r4[c];
    return;
  }
  let h = sim.dims_cell.w;
  let dt = sim.phys0.x;
  let p = (vec3<f32>(gid) + 0.5) * h;
  let src_p = backtrace(p, n, h, dt);
  let st = sample_cell_pair_r3_r4(src_p, n, h);
  buf_w0[c] = st.x;
  buf_w1[c] = st.y;
}

@compute @workgroup_size(4, 4, 4)
fn advect_faces(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  let h = sim.dims_cell.w;
  let dt = sim.phys0.x;

  if (gid.x <= n.x && gid.y < n.y && gid.z < n.z) {
    let f = f0idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(0u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w2[f] = bc.y;
    } else {
      let p = vec3<f32>(f32(gid.x), f32(gid.y) + 0.5, f32(gid.z) + 0.5) * h;
      let src_p = backtrace(p, n, h, dt);
      buf_w2[f] = trilerp_f0(src_p, n, h);
    }
  }
  if (gid.x < n.x && gid.y <= n.y && gid.z < n.z) {
    let f = f1idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(1u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w3[f] = bc.y;
    } else {
      let p = vec3<f32>(f32(gid.x) + 0.5, f32(gid.y), f32(gid.z) + 0.5) * h;
      let src_p = backtrace(p, n, h, dt);
      buf_w3[f] = trilerp_f1(src_p, n, h);
    }
  }
  if (gid.x < n.x && gid.y < n.y && gid.z <= n.z) {
    let f = f2idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(2u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w4[f] = bc.y;
    } else {
      let p = vec3<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5, f32(gid.z)) * h;
      let src_p = backtrace(p, n, h, dt);
      buf_w4[f] = trilerp_f2(src_p, n, h);
    }
  }
}

// ── Stage 2: Emitters, Boussinesq Buoyancy, and Vorticity Confinement ────

@compute @workgroup_size(4, 4, 4)
fn apply_emitter_cells(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  if (gid.x >= n.x || gid.y >= n.y || gid.z >= n.z) { return; }
  if (!is_emitter_cell(gid.x, gid.y, gid.z)) { return; }
  let c = cidx(gid.x, gid.y, gid.z, n);
  let dt = sim.phys0.x;
  buf_w0[c] += sim.emit_props.x * dt;
  buf_w1[c] = sim.emit_props.y;
}

@compute @workgroup_size(4, 4, 4)
fn apply_forces(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  let dt = sim.phys0.x;
  let g = sim.phys0.y;
  let beta = sim.phys0.z;
  let t0 = sim.phys0.w;
  let smoke_w = sim.phys1.x;
  let impose_now = sim.phys1.w <= 0.0;
  let ev = sim.emit_vel_seed.xyz + step_u.wobble_active.xyz;

  // x-faces
  if (gid.x <= n.x && gid.y < n.y && gid.z < n.z) {
    let f = f0idx(gid.x, gid.y, gid.z, n);
    let lo_em = (gid.x > 0u) && is_emitter_cell(gid.x - 1u, gid.y, gid.z);
    let hi_em = (gid.x < n.x) && is_emitter_cell(gid.x, gid.y, gid.z);
    if (lo_em || hi_em) {
      buf_w2[f] = ev.x;
    }
    if (impose_now) {
      let bc = face_bc(0u, gid.x, gid.y, gid.z, n);
      if (bc.x > 0.5) { buf_w2[f] = bc.y; }
    }
  }

  // y-faces: emitter blow + Boussinesq buoyancy
  if (gid.x < n.x && gid.y <= n.y && gid.z < n.z) {
    let f = f1idx(gid.x, gid.y, gid.z, n);
    var vy = buf_w3[f];
    let lo_em = (gid.y > 0u) && is_emitter_cell(gid.x, gid.y - 1u, gid.z);
    let hi_em = (gid.y < n.y) && is_emitter_cell(gid.x, gid.y, gid.z);
    if (lo_em || hi_em) {
      vy = ev.y;
    }
    if (gid.y >= 1u && gid.y < n.y) {
      let c_lo = cidx(gid.x, gid.y - 1u, gid.z, n);
      let c_hi = cidx(gid.x, gid.y, gid.z, n);
      let s = 0.5 * (buf_r3[c_lo] + buf_r3[c_hi]);
      let t = 0.5 * (buf_r4[c_lo] + buf_r4[c_hi]);
      let accel = g * (beta * (t - t0) - smoke_w * s);
      vy += accel * dt;
    }
    if (impose_now) {
      let bc = face_bc(1u, gid.x, gid.y, gid.z, n);
      if (bc.x > 0.5) { vy = bc.y; }
    }
    buf_w3[f] = vy;
  }

  // z-faces
  if (gid.x < n.x && gid.y < n.y && gid.z <= n.z) {
    let f = f2idx(gid.x, gid.y, gid.z, n);
    let lo_em = (gid.z > 0u) && is_emitter_cell(gid.x, gid.y, gid.z - 1u);
    let hi_em = (gid.z < n.z) && is_emitter_cell(gid.x, gid.y, gid.z);
    if (lo_em || hi_em) {
      buf_w4[f] = ev.z;
    }
    if (impose_now) {
      let bc = face_bc(2u, gid.x, gid.y, gid.z, n);
      if (bc.x > 0.5) { buf_w4[f] = bc.y; }
    }
  }
}

fn cell_vel(i: u32, j: u32, k: u32, n: vec3<u32>) -> vec3<f32> {
  let vx = 0.5 * (buf_r0[f0idx(i, j, k, n)] + buf_r0[f0idx(i + 1u, j, k, n)]);
  let vy = 0.5 * (buf_r1[f1idx(i, j, k, n)] + buf_r1[f1idx(i, j + 1u, k, n)]);
  let vz = 0.5 * (buf_r2[f2idx(i, j, k, n)] + buf_r2[f2idx(i, j, k + 1u, n)]);
  return vec3<f32>(vx, vy, vz);
}

@compute @workgroup_size(4, 4, 4)
fn vorticity_curl(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  if (gid.x >= n.x || gid.y >= n.y || gid.z >= n.z) { return; }
  let h = sim.dims_cell.w;
  let im = select(0u, gid.x - 1u, gid.x > 0u);
  let ip = min(gid.x + 1u, n.x - 1u);
  let jm = select(0u, gid.y - 1u, gid.y > 0u);
  let jp = min(gid.y + 1u, n.y - 1u);
  let km = select(0u, gid.z - 1u, gid.z > 0u);
  let kp = min(gid.z + 1u, n.z - 1u);

  let sx = f32(ip - im) * h;
  let sy = f32(jp - jm) * h;
  let sz = f32(kp - km) * h;

  let u_xm = cell_vel(im, gid.y, gid.z, n);
  let u_xp = cell_vel(ip, gid.y, gid.z, n);
  let u_ym = cell_vel(gid.x, jm, gid.z, n);
  let u_yp = cell_vel(gid.x, jp, gid.z, n);
  let u_zm = cell_vel(gid.x, gid.y, km, n);
  let u_zp = cell_vel(gid.x, gid.y, kp, n);

  let wx = (u_yp.z - u_ym.z) / sy - (u_zp.y - u_zm.y) / sz;
  let wy = (u_zp.x - u_zm.x) / sz - (u_xp.z - u_xm.z) / sx;
  let wz = (u_xp.y - u_xm.y) / sx - (u_yp.x - u_ym.x) / sy;

  let c = cidx(gid.x, gid.y, gid.z, n);
  buf_w2[c] = wx;
  buf_w3[c] = wy;
  buf_w4[c] = wz;
  buf_w0[c] = sqrt(wx * wx + wy * wy + wz * wz);
}

fn cell_confinement_force(i: u32, j: u32, k: u32, n: vec3<u32>, h: f32, eps: f32) -> vec3<f32> {
  if (is_solid_cell(i, j, k)) { return vec3<f32>(0.0); }
  let im = select(0u, i - 1u, i > 0u);
  let ip = min(i + 1u, n.x - 1u);
  let jm = select(0u, j - 1u, j > 0u);
  let jp = min(j + 1u, n.y - 1u);
  let km = select(0u, k - 1u, k > 0u);
  let kp = min(k + 1u, n.z - 1u);

  let gx = (buf_r3[cidx(ip, j, k, n)] - buf_r3[cidx(im, j, k, n)]) / (f32(ip - im) * h);
  let gy = (buf_r3[cidx(i, jp, k, n)] - buf_r3[cidx(i, jm, k, n)]) / (f32(jp - jm) * h);
  let gz = (buf_r3[cidx(i, j, kp, n)] - buf_r3[cidx(i, j, km, n)]) / (f32(kp - km) * h);
  let gl = sqrt(gx * gx + gy * gy + gz * gz);
  if (gl < 1e-12) { return vec3<f32>(0.0); }
  let nv = vec3<f32>(gx, gy, gz) / gl;
  let c = cidx(i, j, k, n);
  let w = vec3<f32>(buf_r0[c], buf_r1[c], buf_r2[c]);
  return eps * h * cross(nv, w);
}

@compute @workgroup_size(4, 4, 4)
fn vorticity_apply(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  let h = sim.dims_cell.w;
  let dt = sim.phys0.x;
  let eps = sim.phys1.w;

  if (gid.x <= n.x && gid.y < n.y && gid.z < n.z) {
    let f = f0idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(0u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w2[f] = bc.y;
    } else {
      var df = 0.0;
      if (gid.x > 0u) { df += cell_confinement_force(gid.x - 1u, gid.y, gid.z, n, h, eps).x; }
      if (gid.x < n.x) { df += cell_confinement_force(gid.x, gid.y, gid.z, n, h, eps).x; }
      buf_w2[f] += 0.5 * dt * df;
    }
  }
  if (gid.x < n.x && gid.y <= n.y && gid.z < n.z) {
    let f = f1idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(1u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w3[f] = bc.y;
    } else {
      var df = 0.0;
      if (gid.y > 0u) { df += cell_confinement_force(gid.x, gid.y - 1u, gid.z, n, h, eps).y; }
      if (gid.y < n.y) { df += cell_confinement_force(gid.x, gid.y, gid.z, n, h, eps).y; }
      buf_w3[f] += 0.5 * dt * df;
    }
  }
  if (gid.x < n.x && gid.y < n.y && gid.z <= n.z) {
    let f = f2idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(2u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w4[f] = bc.y;
    } else {
      var df = 0.0;
      if (gid.z > 0u) { df += cell_confinement_force(gid.x, gid.y, gid.z - 1u, n, h, eps).z; }
      if (gid.z < n.z) { df += cell_confinement_force(gid.x, gid.y, gid.z, n, h, eps).z; }
      buf_w4[f] += 0.5 * dt * df;
    }
  }
}

// ── Stage 4: Divergence, Multigrid V-Cycle, and Gradient Subtraction ─────

@compute @workgroup_size(4, 4, 4)
fn divergence(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  if (gid.x >= n.x || gid.y >= n.y || gid.z >= n.z) { return; }
  let c = cidx(gid.x, gid.y, gid.z, n);
  if (is_solid_cell(gid.x, gid.y, gid.z)) {
    buf_w0[c] = 0.0;
    buf_w1[c] = 0.0;
    return;
  }
  let h = sim.dims_cell.w;
  let du = buf_r0[f0idx(gid.x + 1u, gid.y, gid.z, n)] - buf_r0[f0idx(gid.x, gid.y, gid.z, n)];
  let dv = buf_r1[f1idx(gid.x, gid.y + 1u, gid.z, n)] - buf_r1[f1idx(gid.x, gid.y, gid.z, n)];
  let dw = buf_r2[f2idx(gid.x, gid.y, gid.z + 1u, n)] - buf_r2[f2idx(gid.x, gid.y, gid.z, n)];
  buf_w0[c] = -h * (du + dv + dw);
}

// Cell kind: 0 = Neumann (solid), 1 = Interior (fluid), 2 = Dirichlet.
fn mg_cell_kind(i: u32, j: u32, k: u32, n: vec3<u32>, is_l0: bool) -> u32 {
  if (is_l0) {
    return select(1u, 0u, is_solid_cell(i, j, k));
  }
  return mg_kinds[cidx(i, j, k, n)];
}

// Evaluates (diag, A*x) for an Interior cell (i, j, k) on level `n`.
fn mg_eval_ax(i: u32, j: u32, k: u32, n: vec3<u32>, is_l0: bool) -> vec2<f32> {
  let wx = mg.axis_w.x;
  let wy = mg.axis_w.y;
  let wz = mg.axis_w.z;
  let ox = mg.open_w.x;
  let oy = mg.open_w.y;
  let oz = mg.open_w.z;
  var diag = 0.0;
  var nb_sum = 0.0;

  // -x
  if (i == 0u) {
    if (u32(sim.bc_xy.x + 0.5) == 1u) { diag += ox; }
  } else {
    let mk = mg_cell_kind(i - 1u, j, k, n, is_l0);
    if (mk == 1u) { diag += wx; nb_sum += wx * mg_in0[cidx(i - 1u, j, k, n)]; }
    else if (mk == 2u) { diag += wx; }
  }
  // +x
  if (i + 1u == n.x) {
    if (u32(sim.bc_xy.y + 0.5) == 1u) { diag += ox; }
  } else {
    let mk = mg_cell_kind(i + 1u, j, k, n, is_l0);
    if (mk == 1u) { diag += wx; nb_sum += wx * mg_in0[cidx(i + 1u, j, k, n)]; }
    else if (mk == 2u) { diag += wx; }
  }
  // -y
  if (j == 0u) {
    if (u32(sim.bc_xy.z + 0.5) == 1u) { diag += oy; }
  } else {
    let mk = mg_cell_kind(i, j - 1u, k, n, is_l0);
    if (mk == 1u) { diag += wy; nb_sum += wy * mg_in0[cidx(i, j - 1u, k, n)]; }
    else if (mk == 2u) { diag += wy; }
  }
  // +y
  if (j + 1u == n.y) {
    if (u32(sim.bc_xy.w + 0.5) == 1u) { diag += oy; }
  } else {
    let mk = mg_cell_kind(i, j + 1u, k, n, is_l0);
    if (mk == 1u) { diag += wy; nb_sum += wy * mg_in0[cidx(i, j + 1u, k, n)]; }
    else if (mk == 2u) { diag += wy; }
  }
  // -z
  if (k == 0u) {
    if (u32(sim.bc_z_in.x + 0.5) == 1u) { diag += oz; }
  } else {
    let mk = mg_cell_kind(i, j, k - 1u, n, is_l0);
    if (mk == 1u) { diag += wz; nb_sum += wz * mg_in0[cidx(i, j, k - 1u, n)]; }
    else if (mk == 2u) { diag += wz; }
  }
  // +z
  if (k + 1u == n.z) {
    if (u32(sim.bc_z_in.y + 0.5) == 1u) { diag += oz; }
  } else {
    let mk = mg_cell_kind(i, j, k + 1u, n, is_l0);
    if (mk == 1u) { diag += wz; nb_sum += wz * mg_in0[cidx(i, j, k + 1u, n)]; }
    else if (mk == 2u) { diag += wz; }
  }

  let xc = mg_in0[cidx(i, j, k, n)];
  return vec2<f32>(diag, diag * xc - nb_sum);
}

@compute @workgroup_size(4, 4, 4)
fn mg_smooth(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = mg.dims_flags.xyz;
  if (gid.x >= n.x || gid.y >= n.y || gid.z >= n.z) { return; }
  let c = cidx(gid.x, gid.y, gid.z, n);
  let is_l0 = (mg.dims_flags.w & 1u) != 0u;
  let from_zero = (mg.dims_flags.w & 2u) != 0u;
  let is_residual = (mg.dims_flags.w & 4u) != 0u;

  if (mg_cell_kind(gid.x, gid.y, gid.z, n, is_l0) != 1u) {
    mg_out[c] = 0.0;
    return;
  }

  let ax = mg_eval_ax(gid.x, gid.y, gid.z, n, is_l0);
  if (ax.x <= 0.0) {
    mg_out[c] = 0.0;
    return;
  }
  if (is_residual) {
    mg_out[c] = mg_in1[c] - ax.y;
    return;
  }
  let omega = mg.scalars.x;
  let inv_d = 1.0 / ax.x;
  if (from_zero) {
    mg_out[c] = omega * inv_d * mg_in1[c];
  } else {
    mg_out[c] = mg_in0[c] + omega * inv_d * (mg_in1[c] - ax.y);
  }
}

struct AxisInterp {
  c0: u32,
  c1: u32,
  w0: f32,
  w1: f32,
};

fn axis_interp(fi: u32, nf: u32, nc: u32, bc_lo: u32, bc_hi: u32) -> AxisInterp {
  if (nf <= 1u || nc <= 1u) {
    return AxisInterp(0u, 0u, 1.0, 0.0);
  }
  let s = (f32(fi) + 0.5) * (f32(nc) / f32(nf)) - 0.5;
  if (s <= 0.0) {
    let w0 = select(1.0, 1.0 + s, bc_lo == 1u);
    return AxisInterp(0u, 0u, w0, 0.0);
  }
  let max_c = f32(nc - 1u);
  if (s >= max_c) {
    let w0 = select(1.0, 1.0 - (s - max_c), bc_hi == 1u);
    return AxisInterp(nc - 1u, nc - 1u, w0, 0.0);
  }
  let c0 = u32(floor(s));
  let t = s - f32(c0);
  return AxisInterp(c0, c0 + 1u, 1.0 - t, t);
}

fn axis_restrict_weight(fi: u32, ci: u32, nf: u32, nc: u32, bc_lo: u32, bc_hi: u32) -> f32 {
  let ai = axis_interp(fi, nf, nc, bc_lo, bc_hi);
  var w = 0.0;
  if (ai.c0 == ci) { w += ai.w0; }
  if (ai.w1 != 0.0 && ai.c1 == ci) { w += ai.w1; }
  return w;
}

@compute @workgroup_size(4, 4, 4)
fn mg_restrict(@builtin(global_invocation_id) gid: vec3<u32>) {
  let nc = mg.dims_flags.xyz;
  let nf = mg.partner_dims.xyz;
  if (gid.x >= nc.x || gid.y >= nc.y || gid.z >= nc.z) { return; }
  let c = cidx(gid.x, gid.y, gid.z, nc);
  if (mg_kinds[c] != 1u) {
    mg_out[c] = 0.0;
    return;
  }

  let bx_lo = u32(sim.bc_xy.x + 0.5);
  let bx_hi = u32(sim.bc_xy.y + 0.5);
  let by_lo = u32(sim.bc_xy.z + 0.5);
  let by_hi = u32(sim.bc_xy.w + 0.5);
  let bz_lo = u32(sim.bc_z_in.x + 0.5);
  let bz_hi = u32(sim.bc_z_in.y + 0.5);

  let rx = f32(nf.x) / f32(nc.x);
  let ry = f32(nf.y) / f32(nc.y);
  let rz = f32(nf.z) / f32(nc.z);
  let i_lo = select(0u, u32(max(0.0, floor((f32(gid.x) - 0.5) * rx - 0.5) + 1.0)), gid.x > 0u);
  let i_hi = select(nf.x - 1u, min(nf.x - 1u, u32(max(0.0, ceil((f32(gid.x) + 1.5) * rx - 0.5) - 1.0))), gid.x + 1u < nc.x);
  let j_lo = select(0u, u32(max(0.0, floor((f32(gid.y) - 0.5) * ry - 0.5) + 1.0)), gid.y > 0u);
  let j_hi = select(nf.y - 1u, min(nf.y - 1u, u32(max(0.0, ceil((f32(gid.y) + 1.5) * ry - 0.5) - 1.0))), gid.y + 1u < nc.y);
  let k_lo = select(0u, u32(max(0.0, floor((f32(gid.z) - 0.5) * rz - 0.5) + 1.0)), gid.z > 0u);
  let k_hi = select(nf.z - 1u, min(nf.z - 1u, u32(max(0.0, ceil((f32(gid.z) + 1.5) * rz - 0.5) - 1.0))), gid.z + 1u < nc.z);

  var wx_arr: array<f32, 6>;
  let i_cnt = min(i_hi - i_lo + 1u, 6u);
  for (var ii = 0u; ii < i_cnt; ii++) {
    wx_arr[ii] = axis_restrict_weight(i_lo + ii, gid.x, nf.x, nc.x, bx_lo, bx_hi);
  }

  var acc = 0.0;
  for (var fk = k_lo; fk <= k_hi; fk++) {
    let wz = axis_restrict_weight(fk, gid.z, nf.z, nc.z, bz_lo, bz_hi);
    if (wz == 0.0) { continue; }
    for (var fj = j_lo; fj <= j_hi; fj++) {
      let wy = axis_restrict_weight(fj, gid.y, nf.y, nc.y, by_lo, by_hi);
      if (wy == 0.0) { continue; }
      let wyz = wy * wz;
      let row = nf.x * (fj + nf.y * fk);
      for (var ii = 0u; ii < i_cnt; ii++) {
        let wx = wx_arr[ii];
        if (wx == 0.0) { continue; }
        acc += wx * wyz * mg_in0[row + i_lo + ii];
      }
    }
  }
  mg_out[c] = mg.scalars.y * acc;
}

@compute @workgroup_size(4, 4, 4)
fn mg_prolong(@builtin(global_invocation_id) gid: vec3<u32>) {
  let nf = mg.dims_flags.xyz;
  let nc = mg.partner_dims.xyz;
  if (gid.x >= nf.x || gid.y >= nf.y || gid.z >= nf.z) { return; }
  let is_l0 = (mg.dims_flags.w & 1u) != 0u;
  if (mg_cell_kind(gid.x, gid.y, gid.z, nf, is_l0) != 1u) { return; }

  let ax = axis_interp(gid.x, nf.x, nc.x, u32(sim.bc_xy.x + 0.5), u32(sim.bc_xy.y + 0.5));
  let ay = axis_interp(gid.y, nf.y, nc.y, u32(sim.bc_xy.z + 0.5), u32(sim.bc_xy.w + 0.5));
  let az = axis_interp(gid.z, nf.z, nc.z, u32(sim.bc_z_in.x + 0.5), u32(sim.bc_z_in.y + 0.5));

  var sum = 0.0;
  sum += ax.w0 * ay.w0 * az.w0 * mg_in0[cidx(ax.c0, ay.c0, az.c0, nc)];
  if (ax.w1 != 0.0) { sum += ax.w1 * ay.w0 * az.w0 * mg_in0[cidx(ax.c1, ay.c0, az.c0, nc)]; }
  if (ay.w1 != 0.0) {
    sum += ax.w0 * ay.w1 * az.w0 * mg_in0[cidx(ax.c0, ay.c1, az.c0, nc)];
    if (ax.w1 != 0.0) { sum += ax.w1 * ay.w1 * az.w0 * mg_in0[cidx(ax.c1, ay.c1, az.c0, nc)]; }
  }
  if (az.w1 != 0.0) {
    sum += ax.w0 * ay.w0 * az.w1 * mg_in0[cidx(ax.c0, ay.c0, az.c1, nc)];
    if (ax.w1 != 0.0) { sum += ax.w1 * ay.w0 * az.w1 * mg_in0[cidx(ax.c1, ay.c0, az.c1, nc)]; }
    if (ay.w1 != 0.0) {
      sum += ax.w0 * ay.w1 * az.w1 * mg_in0[cidx(ax.c0, ay.c1, az.c1, nc)];
      if (ax.w1 != 0.0) { sum += ax.w1 * ay.w1 * az.w1 * mg_in0[cidx(ax.c1, ay.c1, az.c1, nc)]; }
    }
  }
  mg_out[cidx(gid.x, gid.y, gid.z, nf)] += sum;
}

var<workgroup> coarse_x0: array<f32, 64>;
var<workgroup> coarse_x1: array<f32, 64>;
var<workgroup> coarse_k: array<u32, 64>;

@compute @workgroup_size(4, 4, 4)
fn mg_coarse(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(local_invocation_index) lidx: u32) {
  let n = mg.dims_flags.xyz;
  let total = n.x * n.y * n.z;
  let in_bounds = lidx < total;
  var i = 0u;
  var j = 0u;
  var k = 0u;
  var rhs = 0.0;
  if (in_bounds) {
    i = lidx % n.x;
    j = (lidx / n.x) % n.y;
    k = lidx / (n.x * n.y);
    rhs = mg_in0[lidx];
    coarse_k[lidx] = mg_kinds[lidx];
  } else {
    coarse_k[lidx] = 0u;
  }
  coarse_x0[lidx] = 0.0;
  coarse_x1[lidx] = 0.0;
  workgroupBarrier();

  let omega = mg.scalars.x;
  let wx = mg.axis_w.x;
  let wy = mg.axis_w.y;
  let wz = mg.axis_w.z;
  let ox = mg.open_w.x;
  let oy = mg.open_w.y;
  let oz = mg.open_w.z;
  let is_int = in_bounds && (coarse_k[lidx] == 1u);

  for (var iter = 0u; iter < 24u; iter++) {
    let even = (iter & 1u) == 0u;
    var next_v = 0.0;
    if (is_int) {
      var diag = 0.0;
      var nb = 0.0;
      // -x
      if (i == 0u) {
        if (u32(sim.bc_xy.x + 0.5) == 1u) { diag += ox; }
      } else {
        let m = cidx(i - 1u, j, k, n);
        let mk = coarse_k[m];
        if (mk == 1u) { diag += wx; nb += wx * select(coarse_x1[m], coarse_x0[m], even); }
        else if (mk == 2u) { diag += wx; }
      }
      // +x
      if (i + 1u == n.x) {
        if (u32(sim.bc_xy.y + 0.5) == 1u) { diag += ox; }
      } else {
        let m = cidx(i + 1u, j, k, n);
        let mk = coarse_k[m];
        if (mk == 1u) { diag += wx; nb += wx * select(coarse_x1[m], coarse_x0[m], even); }
        else if (mk == 2u) { diag += wx; }
      }
      // -y
      if (j == 0u) {
        if (u32(sim.bc_xy.z + 0.5) == 1u) { diag += oy; }
      } else {
        let m = cidx(i, j - 1u, k, n);
        let mk = coarse_k[m];
        if (mk == 1u) { diag += wy; nb += wy * select(coarse_x1[m], coarse_x0[m], even); }
        else if (mk == 2u) { diag += wy; }
      }
      // +y
      if (j + 1u == n.y) {
        if (u32(sim.bc_xy.w + 0.5) == 1u) { diag += oy; }
      } else {
        let m = cidx(i, j + 1u, k, n);
        let mk = coarse_k[m];
        if (mk == 1u) { diag += wy; nb += wy * select(coarse_x1[m], coarse_x0[m], even); }
        else if (mk == 2u) { diag += wy; }
      }
      // -z
      if (k == 0u) {
        if (u32(sim.bc_z_in.x + 0.5) == 1u) { diag += oz; }
      } else {
        let m = cidx(i, j, k - 1u, n);
        let mk = coarse_k[m];
        if (mk == 1u) { diag += wz; nb += wz * select(coarse_x1[m], coarse_x0[m], even); }
        else if (mk == 2u) { diag += wz; }
      }
      // +z
      if (k + 1u == n.z) {
        if (u32(sim.bc_z_in.y + 0.5) == 1u) { diag += oz; }
      } else {
        let m = cidx(i, j, k + 1u, n);
        let mk = coarse_k[m];
        if (mk == 1u) { diag += wz; nb += wz * select(coarse_x1[m], coarse_x0[m], even); }
        else if (mk == 2u) { diag += wz; }
      }
      if (diag > 0.0) {
        let xc = select(coarse_x1[lidx], coarse_x0[lidx], even);
        next_v = xc + (omega / diag) * (rhs - (diag * xc - nb));
      }
    }
    if (even) { coarse_x1[lidx] = next_v; } else { coarse_x0[lidx] = next_v; }
    workgroupBarrier();
  }

  if (in_bounds) {
    mg_out[lidx] = coarse_x0[lidx];
  }
}

@compute @workgroup_size(4, 4, 4)
fn subtract_gradient(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  let inv_h = 1.0 / sim.dims_cell.w;

  if (gid.x <= n.x && gid.y < n.y && gid.z < n.z) {
    let f = f0idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(0u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w2[f] = bc.y;
    } else {
      var plo = 0.0;
      if (gid.x > 0u) { plo = buf_r0[cidx(gid.x - 1u, gid.y, gid.z, n)]; }
      var phi = 0.0;
      if (gid.x < n.x) { phi = buf_r0[cidx(gid.x, gid.y, gid.z, n)]; }
      buf_w2[f] -= (phi - plo) * inv_h;
    }
  }
  if (gid.x < n.x && gid.y <= n.y && gid.z < n.z) {
    let f = f1idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(1u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w3[f] = bc.y;
    } else {
      var plo = 0.0;
      if (gid.y > 0u) { plo = buf_r0[cidx(gid.x, gid.y - 1u, gid.z, n)]; }
      var phi = 0.0;
      if (gid.y < n.y) { phi = buf_r0[cidx(gid.x, gid.y, gid.z, n)]; }
      buf_w3[f] -= (phi - plo) * inv_h;
    }
  }
  if (gid.x < n.x && gid.y < n.y && gid.z <= n.z) {
    let f = f2idx(gid.x, gid.y, gid.z, n);
    let bc = face_bc(2u, gid.x, gid.y, gid.z, n);
    if (bc.x > 0.5) {
      buf_w4[f] = bc.y;
    } else {
      var plo = 0.0;
      if (gid.z > 0u) { plo = buf_r0[cidx(gid.x, gid.y, gid.z - 1u, n)]; }
      var phi = 0.0;
      if (gid.z < n.z) { phi = buf_r0[cidx(gid.x, gid.y, gid.z, n)]; }
      buf_w4[f] -= (phi - plo) * inv_h;
    }
  }
}

// ── Stage 5: Cooling and Smoke Decay ─────────────────────────────────────

@compute @workgroup_size(4, 4, 4)
fn cool(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  if (gid.x >= n.x || gid.y >= n.y || gid.z >= n.z) { return; }
  let c = cidx(gid.x, gid.y, gid.z, n);
  let ambient = sim.phys0.w;
  if (is_solid_cell(gid.x, gid.y, gid.z)) {
    buf_w0[c] = 0.0;
    buf_w1[c] = ambient;
    return;
  }
  let dt = sim.phys0.x;
  let keep_heat = exp(-sim.phys1.y * dt);
  let keep_smoke = exp(-sim.phys1.z * dt);
  buf_w0[c] *= keep_smoke;
  buf_w1[c] = ambient + (buf_w1[c] - ambient) * keep_heat;
}

// ── Self-Shadowing Light Transmittance and Volume Pack ───────────────────

@compute @workgroup_size(4, 4, 4)
fn light_transmittance(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  if (gid.x >= n.x || gid.y >= n.y || gid.z >= n.z) { return; }
  let c = cidx(gid.x, gid.y, gid.z, n);
  let s0 = buf_r3[c];
  if (s0 <= 1e-5) {
    buf_w0[c] = 1.0;
    return;
  }

  let h = sim.dims_cell.w;
  let box_size = vec3<f32>(n) * h;
  let p0 = (vec3<f32>(gid) + 0.5) * h;
  let to_light = sim.light_ext.xyz - p0;
  let dist_light = length(to_light);
  if (dist_light <= 1e-6) {
    buf_w0[c] = 1.0;
    return;
  }
  let dir = to_light / dist_light;
  let safe = select(dir, vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
  let inv_d = 1.0 / safe;
  let t_lo = (vec3<f32>(0.0) - p0) * inv_d;
  let t_hi = (box_size - p0) * inv_d;
  let t_max_v = max(t_lo, t_hi);
  let t_exit = min(min(min(t_max_v.x, t_max_v.y), t_max_v.z), dist_light);
  if (t_exit <= 1e-6) {
    buf_w0[c] = 1.0;
    return;
  }

  let steps = 24u;
  let ds = t_exit / f32(steps);
  let vscale = sim.solid_hi_vs.w;
  let ext = sim.light_ext.w;
  var tau = 0.0;
  for (var st = 0u; st < steps; st++) {
    let p = p0 + dir * ((f32(st) + 0.5) * ds);
    let dens = clamp(sample_cell_r3(p, n, h) * vscale, 0.0, 1.0);
    tau += dens * ext * ds;
  }
  buf_w0[c] = max(exp(-tau), 0.004);
}

@compute @workgroup_size(4, 4, 4)
fn pack_volume(@builtin(global_invocation_id) gid: vec3<u32>) {
  let n = grid_dims();
  if (gid.x >= n.x || gid.y >= n.y || gid.z >= n.z) { return; }
  let c = cidx(gid.x, gid.y, gid.z, n);
  let dens = clamp(buf_r3[c] * sim.solid_hi_vs.w, 0.0, 1.0);
  let temp_norm = clamp((buf_r4[c] - sim.phys0.w) / 200.0, 0.0, 1.0);
  let trans = max(buf_r0[c], 0.004);
  textureStore(vol_out, vec3<i32>(gid), vec4<f32>(dens, temp_norm, trans, 0.0));
}

// ── Fixed-Shape Tree Reduction for Readouts ──────────────────────────────

var<workgroup> red_shared: array<vec4<f32>, 64>;

@compute @workgroup_size(64, 1, 1)
fn reduce_stats(
  @builtin(global_invocation_id) gid: vec3<u32>,
  @builtin(local_invocation_id) lid: vec3<u32>,
  @builtin(workgroup_id) wgid: vec3<u32>,
) {
  let n = grid_dims();
  let total = n.x * n.y * n.z;
  let idx = gid.x;
  var val = vec4<f32>(0.0);
  if (idx < total) {
    let i = idx % n.x;
    let j = (idx / n.x) % n.y;
    let k = idx / (n.x * n.y);
    let h = sim.dims_cell.w;
    let s = buf_r3[idx];
    let u_lo = buf_r0[f0idx(i, j, k, n)];
    let u_hi = buf_r0[f0idx(i + 1u, j, k, n)];
    let v_lo = buf_r1[f1idx(i, j, k, n)];
    let v_hi = buf_r1[f1idx(i, j + 1u, k, n)];
    let w_lo = buf_r2[f2idx(i, j, k, n)];
    let w_hi = buf_r2[f2idx(i, j, k + 1u, n)];
    let max_u = max(
      max(abs(u_lo), abs(u_hi)),
      max(max(abs(v_lo), abs(v_hi)), max(abs(w_lo), abs(w_hi))),
    );
    var abs_div = 0.0;
    if (!is_solid_cell(i, j, k)) {
      abs_div = abs(((u_hi - u_lo) + (v_hi - v_lo) + (w_hi - w_lo)) / h);
    }
    let y_m = (f32(j) + 0.5) * h;
    val = vec4<f32>(s, max_u, abs_div, s * y_m);
  }
  red_shared[lid.x] = val;
  workgroupBarrier();

  for (var stride = 32u; stride > 0u; stride >>= 1u) {
    if (lid.x < stride) {
      let a = red_shared[lid.x];
      let b = red_shared[lid.x + stride];
      red_shared[lid.x] = vec4<f32>(a.x + b.x, max(a.y, b.y), max(a.z, b.z), a.w + b.w);
    }
    workgroupBarrier();
  }
  if (lid.x == 0u) {
    stats_out[wgid.x] = red_shared[0];
  }
}

@compute @workgroup_size(64, 1, 1)
fn reduce_stats_pass(
  @builtin(global_invocation_id) gid: vec3<u32>,
  @builtin(local_invocation_id) lid: vec3<u32>,
  @builtin(workgroup_id) wgid: vec3<u32>,
) {
  let count = mg.partner_dims.w;
  var val = vec4<f32>(0.0);
  if (gid.x < count) {
    val = stats_in[gid.x];
  }
  red_shared[lid.x] = val;
  workgroupBarrier();

  for (var stride = 32u; stride > 0u; stride >>= 1u) {
    if (lid.x < stride) {
      let a = red_shared[lid.x];
      let b = red_shared[lid.x + stride];
      red_shared[lid.x] = vec4<f32>(a.x + b.x, max(a.y, b.y), max(a.z, b.z), a.w + b.w);
    }
    workgroupBarrier();
  }
  if (lid.x == 0u) {
    stats_out[wgid.x] = red_shared[0];
  }
}
