#version 300 es
// Three- or four-cascade FFT ocean vertex shader (Program::Ocean, paired with water.frag).
//
// Displaces concentric clipmap ring meshes (from simbiguity-render/src/clipmap.rs)
// by sampling spectral cascades packed into u_heightMap (unit 11):
//   • Half-float RGBA16F mode (u_weatherAnim.w bit 0 = 1, 4N × 2N):
//       top half    (y ∈ [0, N))  : (Dx, h, Dz, persistent_foam) in metres
//       bottom half (y ∈ [N, 2N)) : (slope_x, slope_z, sx²+sz², inst_foam)
//   • Legacy RGBA8 mode (u_weatherAnim.w bit 0 = 0, 3N × 2N):
//       top half    (y ∈ [0, N))  : normalised (Dx, h, Dz, foam)
//       bottom half (y ∈ [N, 2N)) : normalised (nx, ny, nz, crest)
//
// Odd ring-border vertices morph smoothly onto the linear average of their
// even coarse neighbours so adjacent clipmap rings meet with zero cracks.
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;

uniform mat4 u_viewProj;
uniform vec4 u_terrainRing;    // xy = camera-relative ring origin xz, z = spacing, w = half_n
uniform vec4 u_terrainAtlas;   // xy = floating origin xz (m), z = levels, w = level
uniform vec4 u_oceanCascade;   // xyz = 1/patch_size[0..3], w = 1/patch_size[3] (<1) or legacy atlas N
uniform vec4 u_oceanScale;     // x = max_disp_xz (m), y = max_height (m), z = choppiness, w = foam_strength
uniform vec4 u_oceanWater;     // rgb = Beer-Lambert water body colour, a = depth (m)
uniform vec4 u_weatherSnow;    // x = shore_slope, y = shore_z, w = crest_sss
uniform vec4 u_weatherAnim;    // x = wind_speed, y = sim_time, z = wind_dir, w = flags (bit0=floatAtlas)
uniform sampler2D u_heightMap;

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_tangent;
out vec4 v_tint;
out vec2 v_uv2;

int mod_pos(int a, int m) {
  int r = a % m;
  return r < 0 ? r + m : r;
}

float shore_curve(float x) {
  return 3.2 * sin(x * 0.042) + 1.4 * cos(x * 0.095);
}

void sample_cascade_f16(
  vec2 world_xz,
  int cascade,
  float inv_size,
  float n_f,
  int n_i,
  out vec3 disp,
  out vec2 slope,
  out float slope_var,
  out float foam
) {
  vec2 uv = fract(world_xz * inv_size);
  vec2 f = uv * n_f;
  int x0 = mod_pos(int(floor(f.x)), n_i);
  int z0 = mod_pos(int(floor(f.y)), n_i);
  int x1 = (x0 + 1) % n_i;
  int z1 = (z0 + 1) % n_i;
  float tx = fract(f.x);
  float tz = fract(f.y);
  int x_off = cascade * n_i;

  vec4 d00 = texelFetch(u_heightMap, ivec2(x_off + x0, z0), 0);
  vec4 d10 = texelFetch(u_heightMap, ivec2(x_off + x1, z0), 0);
  vec4 d01 = texelFetch(u_heightMap, ivec2(x_off + x0, z1), 0);
  vec4 d11 = texelFetch(u_heightMap, ivec2(x_off + x1, z1), 0);
  vec4 df = mix(mix(d00, d10, tx), mix(d01, d11, tx), tz);

  vec4 s00 = texelFetch(u_heightMap, ivec2(x_off + x0, n_i + z0), 0);
  vec4 s10 = texelFetch(u_heightMap, ivec2(x_off + x1, n_i + z0), 0);
  vec4 s01 = texelFetch(u_heightMap, ivec2(x_off + x0, n_i + z1), 0);
  vec4 s11 = texelFetch(u_heightMap, ivec2(x_off + x1, n_i + z1), 0);
  vec4 sf = mix(mix(s00, s10, tx), mix(s01, s11, tx), tz);

  disp = df.xyz;
  slope = sf.xy;
  slope_var = max(sf.z - dot(sf.xy, sf.xy), 0.0);
  foam = max(df.a, sf.a);
}

void eval_ocean_f16(
  vec2 world_xz,
  float dist,
  float n_f,
  int n_i,
  int num_c,
  out vec3 total_disp,
  out vec3 total_norm,
  out float total_foam,
  out float total_var
) {
  float w0 = smoothstep(3800.0, 700.0, dist);
  float w1 = smoothstep(950.0, 180.0, dist);
  float w2 = smoothstep(280.0, 55.0, dist);
  float w3 = (num_c >= 4 && u_oceanCascade.w > 0.0 && u_oceanCascade.w < 1.0)
    ? smoothstep(85.0, 16.0, dist)
    : 0.0;

  total_disp = vec3(0.0);
  vec2 slope = vec2(0.0);
  float foam_sum = 0.0;
  float var_sum = 0.0;

  if (w0 > 0.001) {
    vec3 d0; vec2 s0; float v0, f0;
    sample_cascade_f16(world_xz, 0, u_oceanCascade.x, n_f, n_i, d0, s0, v0, f0);
    total_disp += d0 * w0;
    slope += s0 * w0;
    var_sum += v0 * w0;
    foam_sum += f0 * w0;
  }
  if (w1 > 0.001 && num_c >= 2) {
    vec3 d1; vec2 s1; float v1, f1;
    sample_cascade_f16(world_xz, 1, u_oceanCascade.y, n_f, n_i, d1, s1, v1, f1);
    total_disp += d1 * w1;
    slope += s1 * w1;
    var_sum += v1 * w1;
    foam_sum += f1 * w1;
  }
  if (w2 > 0.001 && num_c >= 3) {
    vec3 d2; vec2 s2; float v2, f2;
    sample_cascade_f16(world_xz, 2, u_oceanCascade.z, n_f, n_i, d2, s2, v2, f2);
    total_disp += d2 * w2;
    slope += s2 * w2;
    var_sum += v2 * w2;
    foam_sum += f2 * w2;
  }
  if (w3 > 0.001) {
    vec3 d3; vec2 s3; float v3, f3;
    sample_cascade_f16(world_xz, 3, u_oceanCascade.w, n_f, n_i, d3, s3, v3, f3);
    total_disp += d3 * w3;
    slope += s3 * w3;
    var_sum += v3 * w3;
    foam_sum += f3 * w3;
  }

  // Smoothly dampen wave amplitude as water shoals onto a coastal beach.
  if (u_weatherSnow.x > 0.0) {
    float local_d = (world_xz.y - u_weatherSnow.y + shore_curve(world_xz.x)) * u_weatherSnow.x;
    float damp = smoothstep(-0.15, 2.2, local_d);
    total_disp.xz *= damp;
    total_disp.y *= mix(0.06, 1.0, damp);
    slope *= mix(0.25, 1.0, damp);
  }

  total_norm = normalize(vec3(slope.x, 1.0, slope.y));
  total_foam = clamp(foam_sum * u_oceanScale.w, 0.0, 1.0);
  total_var = clamp(var_sum, 0.0, 1.0);
}

void sample_cascade(
  vec2 world_xz,
  int cascade,
  float inv_size,
  float n_f,
  int n_i,
  out vec3 disp,
  out vec3 norm,
  out float foam
) {
  vec2 uv = fract(world_xz * inv_size);
  vec2 f = uv * n_f;
  int x0 = mod_pos(int(floor(f.x)), n_i);
  int z0 = mod_pos(int(floor(f.y)), n_i);
  int x1 = (x0 + 1) % n_i;
  int z1 = (z0 + 1) % n_i;
  float tx = fract(f.x);
  float tz = fract(f.y);
  int x_off = cascade * n_i;

  vec4 d00 = texelFetch(u_heightMap, ivec2(x_off + x0, z0), 0);
  vec4 d10 = texelFetch(u_heightMap, ivec2(x_off + x1, z0), 0);
  vec4 d01 = texelFetch(u_heightMap, ivec2(x_off + x0, z1), 0);
  vec4 d11 = texelFetch(u_heightMap, ivec2(x_off + x1, z1), 0);
  vec4 df = mix(mix(d00, d10, tx), mix(d01, d11, tx), tz);

  vec4 n00 = texelFetch(u_heightMap, ivec2(x_off + x0, n_i + z0), 0);
  vec4 n10 = texelFetch(u_heightMap, ivec2(x_off + x1, n_i + z0), 0);
  vec4 n01 = texelFetch(u_heightMap, ivec2(x_off + x0, n_i + z1), 0);
  vec4 n11 = texelFetch(u_heightMap, ivec2(x_off + x1, n_i + z1), 0);
  vec4 nf = mix(mix(n00, n10, tx), mix(n01, n11, tx), tz);

  disp = vec3(
    (df.r * 2.0 - 1.0) * u_oceanScale.x,
    (df.g * 2.0 - 1.0) * u_oceanScale.y,
    (df.b * 2.0 - 1.0) * u_oceanScale.x
  );
  norm = normalize(vec3(nf.r * 2.0 - 1.0, max(nf.g, 0.08), nf.b * 2.0 - 1.0));
  foam = df.a;
}

void eval_ocean(
  vec2 world_xz,
  float dist,
  float n_f,
  int n_i,
  out vec3 total_disp,
  out vec3 total_norm,
  out float total_foam
) {
  float w0 = smoothstep(3200.0, 800.0, dist);
  float w1 = smoothstep(750.0, 140.0, dist);
  float w2 = smoothstep(180.0, 35.0, dist);

  total_disp = vec3(0.0);
  vec2 slope = vec2(0.0);
  float foam_sum = 0.0;

  if (w0 > 0.001) {
    vec3 d0, n0; float f0;
    sample_cascade(world_xz, 0, u_oceanCascade.x, n_f, n_i, d0, n0, f0);
    total_disp += d0 * w0;
    slope += (n0.xz / max(n0.y, 0.12)) * w0;
    foam_sum += f0 * w0;
  }
  if (w1 > 0.001) {
    vec3 d1, n1; float f1;
    sample_cascade(world_xz, 1, u_oceanCascade.y, n_f, n_i, d1, n1, f1);
    total_disp += d1 * w1;
    slope += (n1.xz / max(n1.y, 0.12)) * w1;
    foam_sum += f1 * w1;
  }
  if (w2 > 0.001) {
    vec3 d2, n2; float f2;
    sample_cascade(world_xz, 2, u_oceanCascade.z, n_f, n_i, d2, n2, f2);
    total_disp += d2 * w2;
    slope += (n2.xz / max(n2.y, 0.12)) * w2;
    foam_sum += f2 * w2;
  }

  total_norm = normalize(vec3(slope.x, 1.0, slope.y));
  total_foam = clamp(foam_sum * u_oceanScale.w, 0.0, 1.0);
}

void main() {
  int ix = int(round(a_position.x));
  int iz = int(round(a_position.z));
  float spacing = u_terrainRing.z;
  float half_n = u_terrainRing.w;
  int levels = max(int(round(u_terrainAtlas.z)), 1);
  int level = int(round(u_terrainAtlas.w));

  vec2 rel_xz = u_terrainRing.xy + vec2(float(ix), float(iz)) * spacing;
  vec2 world_xz = rel_xz + u_terrainAtlas.xy;
  float dist = length(rel_xz);

  // Zero-crack ring-border morphing for odd vertices approaching the coarser ring.
  float d = float(max(abs(ix), abs(iz)));
  float start = half_n * 0.75;
  float alpha = (level + 1 < levels) ? clamp((d - start) / max(half_n - start, 1.0), 0.0, 1.0) : 0.0;
  int odd_x = abs(ix) & 1;
  int odd_z = abs(iz) & 1;

  int flags = int(u_weatherAnim.w + 0.5);
  bool is_float = (flags & 1) != 0;

  vec3 disp;
  vec3 n;
  float foam;
  float vert_var = 0.0;

  if (is_float) {
    ivec2 dims = textureSize(u_heightMap, 0);
    int n_i = max(dims.y / 2, 4);
    int num_c = clamp(dims.x / n_i, 1, 4);
    float n_f = float(n_i);
    vec3 d_fine, n_fine;
    float f_fine, v_fine;
    eval_ocean_f16(world_xz, dist, n_f, n_i, num_c, d_fine, n_fine, f_fine, v_fine);
    disp = d_fine;
    n = n_fine;
    foam = f_fine;
    vert_var = v_fine;
    if (alpha > 0.0 && (odd_x != 0 || odd_z != 0)) {
      vec2 step_off = vec2(float(odd_x), float(odd_z)) * spacing;
      vec3 da, db, na, nb;
      float fa, fb, va, vb;
      eval_ocean_f16(world_xz - step_off, length(rel_xz - step_off), n_f, n_i, num_c, da, na, fa, va);
      eval_ocean_f16(world_xz + step_off, length(rel_xz + step_off), n_f, n_i, num_c, db, nb, fb, vb);
      disp = mix(d_fine, 0.5 * (da + db), alpha);
      n = normalize(mix(n_fine, normalize(na + nb), alpha));
      foam = mix(f_fine, 0.5 * (fa + fb), alpha);
      vert_var = mix(v_fine, 0.5 * (va + vb), alpha);
    }
    vec3 pos = vec3(rel_xz.x + disp.x, disp.y, rel_xz.y + disp.z);
    v_world = pos;
    v_normal = n;
    v_uv = world_xz * (u_oceanCascade.w > 0.0 && u_oceanCascade.w < 1.0 ? u_oceanCascade.w : u_oceanCascade.z);
    v_tangent = vec4(disp.y, foam, dist, vert_var);
    v_tint = vec4(u_oceanWater.rgb, 1.0);
    v_uv2 = world_xz;
    gl_Position = u_viewProj * vec4(pos, 1.0);
    return;
  }

  int n_i = max(int(round(u_oceanCascade.w)), 4);
  float n_f = float(n_i);
  vec3 disp_fine, norm_fine;
  float foam_fine;
  eval_ocean(world_xz, dist, n_f, n_i, disp_fine, norm_fine, foam_fine);
  disp = disp_fine;
  n = norm_fine;
  foam = foam_fine;
  if (alpha > 0.0 && (odd_x != 0 || odd_z != 0)) {
    vec2 step_off = vec2(float(odd_x), float(odd_z)) * spacing;
    vec3 da, db, na, nb;
    float fa, fb;
    eval_ocean(world_xz - step_off, length(rel_xz - step_off), n_f, n_i, da, na, fa);
    eval_ocean(world_xz + step_off, length(rel_xz + step_off), n_f, n_i, db, nb, fb);
    disp = mix(disp_fine, 0.5 * (da + db), alpha);
    n = normalize(mix(norm_fine, normalize(na + nb), alpha));
    foam = mix(foam_fine, 0.5 * (fa + fb), alpha);
  }

  vec3 pos = vec3(rel_xz.x + disp.x, disp.y, rel_xz.y + disp.z);
  float crest = smoothstep(0.05, 0.65, disp.y / max(u_oceanScale.y * 0.35, 0.08))
              * clamp(1.0 - n.y * 0.85, 0.0, 1.0);
  vec3 scatter_tint = mix(vec3(0.03, 0.22, 0.24), vec3(0.08, 0.36, 0.34), clamp(1.0 - u_oceanWater.a / 12.0, 0.0, 1.0));
  vec3 water_col = u_oceanWater.rgb + scatter_tint * crest * 0.55;
  vec3 foam_col = vec3(0.94, 0.96, 0.99);
  float foam_mask = smoothstep(0.08, 0.58, foam);
  vec3 col = mix(water_col, foam_col, foam_mask);

  v_world = pos;
  v_normal = n;
  v_uv = world_xz * u_oceanCascade.z;
  v_tangent = vec4(disp.y, foam, dist, 0.0);
  v_tint = vec4(col, 1.0);
  v_uv2 = world_xz;
  gl_Position = u_viewProj * vec4(pos, 1.0);
}
