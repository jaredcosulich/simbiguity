// wildfire.wgsl — Parallel Minimum-Travel-Time (MTT) anisotropic wildfire
// spread compute shader matching `crates/simbiguity-wildfire/src/{mtt,ellipse,step}.rs`.
//
// Relaxes cell arrival times over the exact 48-neighbor coprime stencil
// (`STENCIL_48`) using Anderson's (1983) Huygens focal ellipse directional rate
// `R(theta) = R_head * (1 - e) / (1 - e * cos(theta))` and 3D terrain slope
// distance `sqrt((dx*cell)^2 + (dz*cell)^2 + (h_dst - h_src)^2)`.
//
// Double-buffered `rgba32float` state texture:
//   r = arrival_s (1e20 if unreached)
//   g = burn_state (0 = unburned, 1 = burning, 2 = burned)
//   b = burnout_s  (arrival_s + burnout_dur)
//   a = heat_kw_m2 (active reaction intensity)
//
// Environment texture 0 (`spread_env`, `rgba32float`):
//   r = head_rate_m_s, g = eccentricity, b = head_dir_x, a = head_dir_z
// Environment texture 1 (`terrain_env`, `rgba32float`):
//   r = elevation_m, g = burnout_dur_s, b = intensity_kw_m, a = fuel_code (0 = non-burnable)

const INF_TIME: f32 = 1.0e20;

struct WildfireUniforms {
  // u0: (width, height, stencil_count (48), pad)
  u0: vec4<u32>,
  // f0: (cell_size_m, elapsed_s, min_elev_m, max_elev_m)
  f0: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: WildfireUniforms;
@group(0) @binding(1) var state_in: texture_2d<f32>;
@group(0) @binding(2) var state_out: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var spread_env: texture_2d<f32>;
@group(0) @binding(4) var terrain_env: texture_2d<f32>;
// Zero-readback output textures shared with WebGPUExecutor (terrain albedo + emissive glow).
@group(0) @binding(5) var terrain_albedo_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(6) var glow_out: texture_storage_2d<rgba8unorm, write>;

// Exact 48-neighbor coprime stencil within Chebyshev radius 4 (`crates/simbiguity-wildfire/src/mtt.rs`).
const STENCIL_48: array<vec2<i32>, 48> = array<vec2<i32>, 48>(
  vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1),
  vec2<i32>(1, 1), vec2<i32>(1, -1), vec2<i32>(-1, 1), vec2<i32>(-1, -1),
  vec2<i32>(2, 1), vec2<i32>(2, -1), vec2<i32>(-2, 1), vec2<i32>(-2, -1),
  vec2<i32>(1, 2), vec2<i32>(1, -2), vec2<i32>(-1, 2), vec2<i32>(-1, -2),
  vec2<i32>(3, 1), vec2<i32>(3, -1), vec2<i32>(-3, 1), vec2<i32>(-3, -1),
  vec2<i32>(1, 3), vec2<i32>(1, -3), vec2<i32>(-1, 3), vec2<i32>(-1, -3),
  vec2<i32>(3, 2), vec2<i32>(3, -2), vec2<i32>(-3, 2), vec2<i32>(-3, -2),
  vec2<i32>(2, 3), vec2<i32>(2, -3), vec2<i32>(-2, 3), vec2<i32>(-2, -3),
  vec2<i32>(4, 1), vec2<i32>(4, -1), vec2<i32>(-4, 1), vec2<i32>(-4, -1),
  vec2<i32>(1, 4), vec2<i32>(1, -4), vec2<i32>(-1, 4), vec2<i32>(-1, -4),
  vec2<i32>(4, 3), vec2<i32>(4, -3), vec2<i32>(-4, 3), vec2<i32>(-4, -3),
  vec2<i32>(3, 4), vec2<i32>(3, -4), vec2<i32>(-3, 4), vec2<i32>(-3, -4),
);

fn ellipse_rate_for_cos(head_rate: f32, ecc: f32, cos_theta: f32) -> f32 {
  if (head_rate <= 0.0) {
    return 0.0;
  }
  let c = clamp(cos_theta, -1.0, 1.0);
  let denom = max(1.0 - ecc * c, 1e-6);
  return head_rate * (1.0 - ecc) / denom;
}

// Pass 1: Bellman-Ford / Fast Iterative Method relaxation of arrival times over STENCIL_48.
@compute @workgroup_size(16, 16, 1)
fn relax_arrival(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = i32(params.u0.x);
  let h = i32(params.u0.y);
  let x = i32(gid.x);
  let y = i32(gid.y);
  if (x >= w || y >= h) {
    return;
  }

  let cur = textureLoad(state_in, vec2<i32>(x, y), 0);
  let dst_terr = textureLoad(terrain_env, vec2<i32>(x, y), 0);
  let dst_fuel = dst_terr.w;
  if (dst_fuel <= 0.5) {
    // Non-burnable cell (firebreak / rock / water).
    textureStore(state_out, vec2<i32>(x, y), vec4<f32>(INF_TIME, 0.0, INF_TIME, 0.0));
    return;
  }

  let dst_elev = dst_terr.x;
  let dst_burnout_dur = max(dst_terr.y, 12.0);
  let dst_intensity = dst_terr.z;
  let cell_m = params.f0.x;
  let elapsed_s = params.f0.y;

  var best_arrival = cur.x;

  // Pull relaxation: check every source neighbor in STENCIL_48 spreading toward (x, y).
  for (var k = 0u; k < 48u; k = k + 1u) {
    let off = STENCIL_48[k];
    let sx = x - off.x;
    let sy = y - off.y;
    if (sx < 0 || sy < 0 || sx >= w || sy >= h) {
      continue;
    }
    let src_state = textureLoad(state_in, vec2<i32>(sx, sy), 0);
    let t_src = src_state.x;
    if (t_src >= best_arrival || t_src >= INF_TIME * 0.5) {
      continue;
    }
    let src_env = textureLoad(spread_env, vec2<i32>(sx, sy), 0);
    let head_rate = src_env.x;
    if (head_rate <= 1e-6) {
      continue;
    }
    let src_terr = textureLoad(terrain_env, vec2<i32>(sx, sy), 0);
    if (src_terr.w <= 0.5) {
      continue;
    }

    let dx_m = f32(off.x) * cell_m;
    let dz_m = f32(off.y) * cell_m;
    let horiz = sqrt(dx_m * dx_m + dz_m * dz_m);
    let ux = dx_m / horiz;
    let uz = dz_m / horiz;

    let cos_theta = ux * src_env.z + uz * src_env.w;
    let rate = ellipse_rate_for_cos(head_rate, src_env.y, cos_theta);
    if (rate <= 1e-6) {
      continue;
    }

    let dh = dst_elev - src_terr.x;
    let dist_3d = sqrt(dx_m * dx_m + dz_m * dz_m + dh * dh);
    let cand = t_src + dist_3d / rate;
    if (cand < best_arrival) {
      best_arrival = cand;
    }
  }

  let burnout_s = select(INF_TIME, best_arrival + dst_burnout_dur, best_arrival < INF_TIME * 0.5);
  var burn_state = 0.0;
  var heat = 0.0;
  if (best_arrival <= elapsed_s) {
    if (elapsed_s < burnout_s) {
      burn_state = 1.0;
      heat = dst_intensity;
    } else {
      burn_state = 2.0;
      heat = 0.0;
    }
  }
  textureStore(state_out, vec2<i32>(x, y), vec4<f32>(best_arrival, burn_state, burnout_s, heat));
}

// Pass 2: render terrain albedo + charred scar & emissive fireline glow textures on GPU.
@compute @workgroup_size(16, 16, 1)
fn render_wildfire_textures(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = i32(params.u0.x);
  let h = i32(params.u0.y);
  let x = i32(gid.x);
  let y = i32(gid.y);
  if (x >= w || y >= h) {
    return;
  }

  let st = textureLoad(state_in, vec2<i32>(x, y), 0);
  let terr = textureLoad(terrain_env, vec2<i32>(x, y), 0);
  let fuel = i32(round(terr.w));
  let elev_span = max(params.f0.w - params.f0.z, 1.0);
  let elev_t = clamp((terr.x - params.f0.z) / elev_span, 0.0, 1.0);

  // Base fuel biome albedo matching site/demos/wildfire/index.html legend.
  var base_col = vec3<f32>(0.77, 0.73, 0.65); // firebreak mineral soil
  if (fuel == 1 || fuel == 3 || fuel == 102) {
    base_col = vec3<f32>(0.73, 0.70, 0.42); // dry grass
  } else if (fuel == 4 || fuel == 145) {
    base_col = vec3<f32>(0.44, 0.49, 0.27); // chaparral shrub
  } else if (fuel == 10) {
    base_col = vec3<f32>(0.22, 0.34, 0.23); // timber understory
  }
  base_col = base_col * (0.86 + 0.26 * elev_t);

  let burn_state = st.y;
  var albedo = base_col;
  var glow = vec3<f32>(0.0);

  if (burn_state > 1.5) {
    // Burned ash/char scar.
    albedo = vec3<f32>(0.13, 0.12, 0.11);
  } else if (burn_state > 0.5) {
    // Active flaming front: glowing blackbody orange-white core.
    let dur = max(st.z - st.x, 1.0);
    let age = clamp((params.f0.y - st.x) / dur, 0.0, 1.0);
    let hot = 1.0 - age;
    albedo = mix(vec3<f32>(0.20, 0.14, 0.10), vec3<f32>(1.0, 0.52, 0.12), hot);
    glow = mix(vec3<f32>(0.95, 0.28, 0.04), vec3<f32>(1.0, 0.92, 0.65), hot * hot);
  }

  textureStore(terrain_albedo_out, vec2<i32>(x, y), vec4<f32>(albedo, 1.0));
  textureStore(glow_out, vec2<i32>(x, y), vec4<f32>(glow, 1.0));
}
