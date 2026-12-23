#version 300 es
// Geometry clipmap terrain vertex shader (Program::Terrain, paired with pbr.frag).
// Port of crates/simbiguity-render/src/clipmap.rs `Clipmap::morphed_height`.
//
// Each vertex carries integer grid coordinates (ix, iz) in a_position.xz.
// Heights are fetched from the toroidal 16-bit RGBA8 atlas (u_terrainHeightMap)
// via texelFetch; odd border vertices morph smoothly toward the exact coarse
// edge interpolation so adjacent rings meet with zero cracks.
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;

uniform mat4 u_viewProj;
uniform vec4 u_terrainRing;    // xy = camera-relative ring origin xz, z = spacing, w = half_n
uniform vec4 u_terrainAtlas;   // xy = origin_gx/gz mod tile_size, z = tile_size, w = level
uniform vec4 u_terrainHeight;  // x = min_height, y = height_scale, z = levels, w = debug_rings
uniform vec4 u_surfaceDetail;  // w bit 3 (8) = layered 8-material terrain splat mode
uniform sampler2D u_terrainHeightMap;

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_tangent;
out vec4 v_tint;
out vec2 v_uv2;
out vec4 v_wear;

int mod_pos(int a, int m) {
  int r = a % m;
  return r < 0 ? r + m : r;
}

float fetch_height(int gx_off, int gz_off, int base_x, int base_z, int tile, int level) {
  int tx = mod_pos(base_x + gx_off, tile);
  int tz = mod_pos(base_z + gz_off, tile);
  vec4 tex = texelFetch(u_terrainHeightMap, ivec2(level * tile + tx, tz), 0);
  float hi = floor(tex.r * 255.0 + 0.5);
  float lo = floor(tex.g * 255.0 + 0.5);
  float q = (hi * 256.0 + lo) / 65535.0;
  return u_terrainHeight.x + q * u_terrainHeight.y;
}

vec2 fetch_surface(int gx_off, int gz_off, int base_x, int base_z, int tile, int level) {
  int tx = mod_pos(base_x + gx_off, tile);
  int tz = mod_pos(base_z + gz_off, tile);
  vec4 tex = texelFetch(u_terrainHeightMap, ivec2(level * tile + tx, tz), 0);
  return vec2(floor(tex.b * 255.0 + 0.5), floor(tex.a * 255.0 + 0.5));
}

vec3 ring_debug_color(int level) {
  if (level == 0) return vec3(0.88, 0.24, 0.20);
  if (level == 1) return vec3(0.92, 0.58, 0.14);
  if (level == 2) return vec3(0.45, 0.78, 0.20);
  if (level == 3) return vec3(0.14, 0.72, 0.68);
  if (level == 4) return vec3(0.18, 0.48, 0.88);
  if (level == 5) return vec3(0.54, 0.28, 0.86);
  return vec3(0.82, 0.24, 0.62);
}

// Natural slope-and-elevation material albedo (linear RGB) so valleys read as
// lush meadow, mid-hills as dry upland grass/soil, steep faces as exposed
// granite rock, and high alpine ridges as weathered stone / snow.
vec3 terrain_albedo(float h, vec3 n) {
  float slope = 1.0 - clamp(n.y, 0.0, 1.0);
  vec3 meadow = vec3(0.075, 0.145, 0.045);
  vec3 upland = vec3(0.135, 0.165, 0.068);
  vec3 rock = vec3(0.20, 0.19, 0.175);
  vec3 scree = vec3(0.27, 0.255, 0.24);
  vec3 snow = vec3(0.72, 0.76, 0.82);

  float h_up = smoothstep(45.0, 155.0, h);
  vec3 col = mix(meadow, upland, h_up);

  float h_alpine = smoothstep(160.0, 235.0, h);
  col = mix(col, scree, h_alpine * 0.72);

  float steep = smoothstep(0.05, 0.24, slope);
  col = mix(col, rock, steep);

  float snow_mask = smoothstep(235.0, 295.0, h) * (1.0 - smoothstep(0.14, 0.34, slope));
  col = mix(col, snow, snow_mask * 0.85);
  return col;
}

// Geological rock-layer and river/lake shading driven by simbiguity-terrain's
// per-cell layer index (A) and river/lake water mask (B).
vec3 eroded_albedo(float h, vec3 n, float water_code, float layer_code) {
  float slope = 1.0 - clamp(n.y, 0.0, 1.0);
  float strata = 0.90 + 0.10 * sin(h * 0.42);
  vec3 col;
  if (layer_code < 0.5) {
    // 0: Granite caprock — pale crystalline grey
    col = vec3(0.36, 0.35, 0.34) * (0.94 + 0.06 * sin(h * 0.25));
  } else if (layer_code < 1.5) {
    // 1: Slate — dark blue-grey foliated bedrock
    col = vec3(0.13, 0.15, 0.18) * strata;
  } else if (layer_code < 2.5) {
    // 2: Sandstone — warm ochre / canyon terracotta strata
    col = vec3(0.48, 0.31, 0.18) * strata;
  } else if (layer_code < 3.5) {
    // 3: Limestone — pale cream-buff carbonate rock
    col = vec3(0.54, 0.50, 0.42) * strata;
  } else if (layer_code < 4.5) {
    // 4: Soil / regolith — olive meadow on flats, warm earth on slopes
    vec3 flat_soil = vec3(0.12, 0.19, 0.07);
    vec3 bare_earth = vec3(0.28, 0.20, 0.13);
    col = mix(flat_soil, bare_earth, smoothstep(0.06, 0.28, slope));
  } else {
    // 5: Deposited sediment / alluvial fan
    col = vec3(0.44, 0.36, 0.24);
  }

  // Emphasise steep cliff scarps slightly darker/cooler for readable relief.
  col = mix(col, col * vec3(0.76, 0.78, 0.82), smoothstep(0.22, 0.55, slope) * 0.45);

  if (water_code >= 127.5) {
    // Standing lake water (128..255): turquoise shallows to deep alpine blue.
    float depth_t = clamp((water_code - 128.0) / 127.0, 0.0, 1.0);
    vec3 shallow_lake = vec3(0.05, 0.30, 0.40);
    vec3 deep_lake = vec3(0.015, 0.11, 0.25);
    col = mix(shallow_lake, deep_lake, depth_t);
  } else if (water_code > 0.5) {
    // Flowing river / storm gully channel (1..127).
    float river_t = clamp(water_code / 127.0, 0.0, 1.0);
    vec3 stream_col = mix(vec3(0.06, 0.24, 0.36), vec3(0.12, 0.38, 0.52), river_t);
    col = mix(col, stream_col, smoothstep(0.04, 0.65, river_t) * 0.88);
  }
  return col;
}

void main() {
  int ix = int(round(a_position.x));
  int iz = int(round(a_position.z));
  int base_x = int(round(u_terrainAtlas.x));
  int base_z = int(round(u_terrainAtlas.y));
  int tile = max(int(round(u_terrainAtlas.z)), 1);
  int level = int(round(u_terrainAtlas.w));
  int levels = max(int(round(u_terrainHeight.z)), 1);
  float spacing = u_terrainRing.z;
  float half_n = u_terrainRing.w;

  float h_fine = fetch_height(ix, iz, base_x, base_z, tile, level);
  float d = float(max(abs(ix), abs(iz)));
  float start = half_n * 0.75;
  float alpha = (level + 1 < levels) ? clamp((d - start) / max(half_n - start, 1.0), 0.0, 1.0) : 0.0;

  int odd_x = abs(ix) & 1;
  int odd_z = abs(iz) & 1;
  float h_a = fetch_height(ix - odd_x, iz - odd_z, base_x, base_z, tile, level);
  float h_b = fetch_height(ix + odd_x, iz + odd_z, base_x, base_z, tile, level);
  float h = mix(h_fine, 0.5 * (h_a + h_b), alpha);

  // Central-difference normal from neighbouring toroidal texels.
  float h_xm = fetch_height(ix - 1, iz, base_x, base_z, tile, level);
  float h_xp = fetch_height(ix + 1, iz, base_x, base_z, tile, level);
  float h_zm = fetch_height(ix, iz - 1, base_x, base_z, tile, level);
  float h_zp = fetch_height(ix, iz + 1, base_x, base_z, tile, level);
  float hx = (h_xp - h_xm) / (2.0 * spacing);
  float hz = (h_zp - h_zm) / (2.0 * spacing);
  vec3 n = normalize(vec3(-hx, 1.0, -hz));

  vec3 world = vec3(
    u_terrainRing.x + float(ix) * spacing,
    h,
    u_terrainRing.y + float(iz) * spacing
  );

  vec2 surf = fetch_surface(ix, iz, base_x, base_z, tile, level);
  // Smooth lake normals toward vertical so filled basins catch sky light evenly.
  if (surf.x >= 127.5 && surf.y < 250.0) {
    n = normalize(mix(n, vec3(0.0, 1.0, 0.0), 0.85));
  }

  v_world = world;
  v_normal = n;
  v_tangent = vec4(normalize(vec3(1.0, hx, 0.0)), 1.0);

  bool layered = (int(u_surfaceDetail.w + 0.5) & 8) != 0;
  if (layered) {
    v_uv = world.xz;
    v_uv2 = vec2(float(ix), float(iz));
    vec3 col = vec3(1.0);
    if (u_terrainHeight.w > 0.5) {
      vec3 dbg = ring_debug_color(level);
      float border = smoothstep(0.92, 1.0, d / max(half_n, 1.0));
      col = dbg * (1.0 - 0.35 * border);
    }
    v_tint = vec4(col, 1.0);
  } else {
    v_uv = world.xz * 0.06;
    vec3 col = (surf.y >= 250.0)
      ? terrain_albedo(h, n)
      : eroded_albedo(h, n, surf.x, surf.y);
    if (u_terrainHeight.w > 0.5) {
      vec3 dbg = ring_debug_color(level);
      // Darken the exact outer border line slightly so ring boundaries read clearly.
      float border = smoothstep(0.92, 1.0, d / max(half_n, 1.0));
      col = mix(col, dbg, 0.82) * (1.0 - 0.35 * border);
    }
    v_tint = vec4(col, 1.0);
    v_uv2 = vec2(-1.0);
  }

  v_wear = vec4(0.0);
  gl_Position = u_viewProj * vec4(world, 1.0);
}
