// Geometry clipmap terrain vertex shader (WGSL port of terrain.vert).
@group(1) @binding(9) var t_terrainHeightMap: texture_2d<f32>;

struct VsIn {
  @location(0) a_position: vec3<f32>,
  @location(1) a_normal: vec3<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(3) v_tangent: vec4<f32>,
  @location(4) v_tint: vec4<f32>,
  @location(5) v_uv2: vec2<f32>,
  @location(6) v_wear: vec4<f32>,
};

fn mod_pos(a: i32, m: i32) -> i32 {
  let r = a % m;
  return select(r, r + m, r < 0);
}

fn fetch_height(gx_off: i32, gz_off: i32, base_x: i32, base_z: i32, tile: i32, level: i32) -> f32 {
  let tx = mod_pos(base_x + gx_off, tile);
  let tz = mod_pos(base_z + gz_off, tile);
  let tex = textureLoad(t_terrainHeightMap, vec2<i32>(level * tile + tx, tz), 0);
  let hi = floor(tex.r * 255.0 + 0.5);
  let lo = floor(tex.g * 255.0 + 0.5);
  let q = (hi * 256.0 + lo) / 65535.0;
  return u.u_terrainHeight.x + q * u.u_terrainHeight.y;
}

fn fetch_surface(gx_off: i32, gz_off: i32, base_x: i32, base_z: i32, tile: i32, level: i32) -> vec2<f32> {
  let tx = mod_pos(base_x + gx_off, tile);
  let tz = mod_pos(base_z + gz_off, tile);
  let tex = textureLoad(t_terrainHeightMap, vec2<i32>(level * tile + tx, tz), 0);
  return vec2<f32>(floor(tex.b * 255.0 + 0.5), floor(tex.a * 255.0 + 0.5));
}

fn ring_debug_color(level: i32) -> vec3<f32> {
  if (level == 0) { return vec3<f32>(0.88, 0.24, 0.20); }
  if (level == 1) { return vec3<f32>(0.92, 0.58, 0.14); }
  if (level == 2) { return vec3<f32>(0.45, 0.78, 0.20); }
  if (level == 3) { return vec3<f32>(0.14, 0.72, 0.68); }
  if (level == 4) { return vec3<f32>(0.18, 0.48, 0.88); }
  if (level == 5) { return vec3<f32>(0.54, 0.28, 0.86); }
  return vec3<f32>(0.82, 0.24, 0.62);
}

fn terrain_albedo(h: f32, n: vec3<f32>) -> vec3<f32> {
  let slope = 1.0 - clamp(n.y, 0.0, 1.0);
  let meadow = vec3<f32>(0.075, 0.145, 0.045);
  let upland = vec3<f32>(0.135, 0.165, 0.068);
  let rock = vec3<f32>(0.20, 0.19, 0.175);
  let scree = vec3<f32>(0.27, 0.255, 0.24);
  let snow = vec3<f32>(0.72, 0.76, 0.82);

  let h_up = smoothstep(45.0, 155.0, h);
  var col = mix(meadow, upland, h_up);
  let h_alpine = smoothstep(160.0, 235.0, h);
  col = mix(col, scree, h_alpine * 0.72);
  let steep = smoothstep(0.05, 0.24, slope);
  col = mix(col, rock, steep);
  let snow_mask = smoothstep(235.0, 295.0, h) * (1.0 - smoothstep(0.14, 0.34, slope));
  col = mix(col, snow, snow_mask * 0.85);
  return col;
}

fn eroded_albedo(h: f32, n: vec3<f32>, water_code: f32, layer_code: f32) -> vec3<f32> {
  let slope = 1.0 - clamp(n.y, 0.0, 1.0);
  let strata = 0.90 + 0.10 * sin(h * 0.42);
  var col: vec3<f32>;
  if (layer_code < 0.5) {
    col = vec3<f32>(0.36, 0.35, 0.34) * (0.94 + 0.06 * sin(h * 0.25));
  } else if (layer_code < 1.5) {
    col = vec3<f32>(0.13, 0.15, 0.18) * strata;
  } else if (layer_code < 2.5) {
    col = vec3<f32>(0.48, 0.31, 0.18) * strata;
  } else if (layer_code < 3.5) {
    col = vec3<f32>(0.54, 0.50, 0.42) * strata;
  } else if (layer_code < 4.5) {
    let flat_soil = vec3<f32>(0.12, 0.19, 0.07);
    let bare_earth = vec3<f32>(0.28, 0.20, 0.13);
    col = mix(flat_soil, bare_earth, smoothstep(0.06, 0.28, slope));
  } else {
    col = vec3<f32>(0.44, 0.36, 0.24);
  }
  col = mix(col, col * vec3<f32>(0.76, 0.78, 0.82), smoothstep(0.22, 0.55, slope) * 0.45);
  if (water_code >= 127.5) {
    let depth_t = clamp((water_code - 128.0) / 127.0, 0.0, 1.0);
    col = mix(vec3<f32>(0.05, 0.30, 0.40), vec3<f32>(0.015, 0.11, 0.25), depth_t);
  } else if (water_code > 0.5) {
    let river_t = clamp(water_code / 127.0, 0.0, 1.0);
    let stream_col = mix(vec3<f32>(0.06, 0.24, 0.36), vec3<f32>(0.12, 0.38, 0.52), river_t);
    col = mix(col, stream_col, smoothstep(0.04, 0.65, river_t) * 0.88);
  }
  return col;
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
  let ix = i32(round(in.a_position.x));
  let iz = i32(round(in.a_position.z));
  let base_x = i32(round(u.u_terrainAtlas.x));
  let base_z = i32(round(u.u_terrainAtlas.y));
  let tile = max(i32(round(u.u_terrainAtlas.z)), 1);
  let level = i32(round(u.u_terrainAtlas.w));
  let levels = max(i32(round(u.u_terrainHeight.z)), 1);
  let spacing = u.u_terrainRing.z;
  let half_n = u.u_terrainRing.w;

  let h_fine = fetch_height(ix, iz, base_x, base_z, tile, level);
  let d = f32(max(abs(ix), abs(iz)));
  let start = half_n * 0.75;
  let alpha = select(0.0, clamp((d - start) / max(half_n - start, 1.0), 0.0, 1.0), level + 1 < levels);

  let odd_x = abs(ix) & 1;
  let odd_z = abs(iz) & 1;
  let h_a = fetch_height(ix - odd_x, iz - odd_z, base_x, base_z, tile, level);
  let h_b = fetch_height(ix + odd_x, iz + odd_z, base_x, base_z, tile, level);
  let h = mix(h_fine, 0.5 * (h_a + h_b), alpha);

  let h_xm = fetch_height(ix - 1, iz, base_x, base_z, tile, level);
  let h_xp = fetch_height(ix + 1, iz, base_x, base_z, tile, level);
  let h_zm = fetch_height(ix, iz - 1, base_x, base_z, tile, level);
  let h_zp = fetch_height(ix, iz + 1, base_x, base_z, tile, level);
  let hx = (h_xp - h_xm) / (2.0 * spacing);
  let hz = (h_zp - h_zm) / (2.0 * spacing);
  var n = normalize(vec3<f32>(-hx, 1.0, -hz));

  let world = vec3<f32>(
    u.u_terrainRing.x + f32(ix) * spacing,
    h,
    u.u_terrainRing.y + f32(iz) * spacing,
  );

  let surf = fetch_surface(ix, iz, base_x, base_z, tile, level);
  if (surf.x >= 127.5 && surf.y < 250.0) {
    n = normalize(mix(n, vec3<f32>(0.0, 1.0, 0.0), 0.85));
  }

  let layered = (i32(ud.u_surfaceDetail.w + 0.5) & 8) != 0;
  var out: VsOut;
  out.v_world = world;
  out.v_normal = n;
  out.v_tangent = vec4<f32>(normalize(vec3<f32>(1.0, hx, 0.0)), 1.0);
  if (layered) {
    var col = vec3<f32>(1.0);
    if (u.u_terrainHeight.w > 0.5) {
      let dbg = ring_debug_color(level);
      let border = smoothstep(0.92, 1.0, d / max(half_n, 1.0));
      col = dbg * (1.0 - 0.35 * border);
    }
    out.v_uv = world.xz;
    out.v_tint = vec4<f32>(col, 1.0);
    out.v_uv2 = vec2<f32>(f32(ix), f32(iz));
  } else {
    var col = select(eroded_albedo(h, n, surf.x, surf.y), terrain_albedo(h, n), surf.y >= 250.0);
    if (u.u_terrainHeight.w > 0.5) {
      let dbg = ring_debug_color(level);
      let border = smoothstep(0.92, 1.0, d / max(half_n, 1.0));
      col = mix(col, dbg, 0.82) * (1.0 - 0.35 * border);
    }
    out.v_uv = world.xz * 0.06;
    out.v_tint = vec4<f32>(col, 1.0);
    out.v_uv2 = vec2<f32>(-1.0);
  }
  out.v_wear = vec4<f32>(0.0);
  out.pos = gl_clip_to_wgpu(u.u_viewProj * vec4<f32>(world, 1.0));
  return out;
}
