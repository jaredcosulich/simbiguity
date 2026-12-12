#version 300 es
// Three-cascade FFT ocean vertex shader (Program::Ocean, paired with pbr.frag).
//
// Displaces concentric clipmap ring meshes (from simbiguity-render/src/clipmap.rs)
// by sampling three tiling spectral cascades packed into a single 3N × 2N RGBA8
// atlas on u_heightMap (unit 11, bound via Command::BindHeightMap):
//   • top half    (y ∈ [0, N))  : (Dx, h, Dz, foam)
//   • bottom half (y ∈ [N, 2N)) : (nx, ny, nz, crest)
//
// Odd ring-border vertices morph smoothly onto the linear average of their
// even coarse neighbours so adjacent clipmap rings meet with zero cracks.
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;

uniform mat4 u_viewProj;
uniform vec4 u_terrainRing;    // xy = camera-relative ring origin xz, z = spacing, w = half_n
uniform vec4 u_terrainAtlas;   // xy = floating origin xz (m), z = levels, w = level
uniform vec4 u_oceanCascade;   // xyz = 1 / patch_size[0..3], w = atlas tile resolution N
uniform vec4 u_oceanScale;     // x = max_disp_xz (m), y = max_height (m), z = choppiness, w = foam_strength
uniform vec4 u_oceanWater;     // rgb = Beer-Lambert water body colour, a = depth (m)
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
  // Continuous distance-based cascade attenuation so ring boundaries never seam,
  // and outer rings skip sampling attenuated fine cascades completely.
  float w0 = smoothstep(3200.0, 800.0, dist);
  float w1 = smoothstep(750.0, 140.0, dist);
  float w2 = smoothstep(180.0, 35.0, dist);

  total_disp = vec3(0.0);
  vec2 slope = vec2(0.0);
  float foam_sum = 0.0;

  if (w0 > 0.001) {
    vec3 d0, n0;
    float f0;
    sample_cascade(world_xz, 0, u_oceanCascade.x, n_f, n_i, d0, n0, f0);
    total_disp += d0 * w0;
    slope += (n0.xz / max(n0.y, 0.12)) * w0;
    foam_sum += f0 * w0;
  }
  if (w1 > 0.001) {
    vec3 d1, n1;
    float f1;
    sample_cascade(world_xz, 1, u_oceanCascade.y, n_f, n_i, d1, n1, f1);
    total_disp += d1 * w1;
    slope += (n1.xz / max(n1.y, 0.12)) * w1;
    foam_sum += f1 * w1;
  }
  if (w2 > 0.001) {
    vec3 d2, n2;
    float f2;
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
  int n_i = max(int(round(u_oceanCascade.w)), 4);
  float n_f = float(n_i);

  vec2 rel_xz = u_terrainRing.xy + vec2(float(ix), float(iz)) * spacing;
  vec2 world_xz = rel_xz + u_terrainAtlas.xy;
  float dist = length(rel_xz);

  vec3 disp_fine;
  vec3 norm_fine;
  float foam_fine;
  eval_ocean(world_xz, dist, n_f, n_i, disp_fine, norm_fine, foam_fine);

  // Zero-crack ring-border morphing for odd vertices approaching the coarser ring.
  float d = float(max(abs(ix), abs(iz)));
  float start = half_n * 0.75;
  float alpha = (level + 1 < levels) ? clamp((d - start) / max(half_n - start, 1.0), 0.0, 1.0) : 0.0;
  int odd_x = abs(ix) & 1;
  int odd_z = abs(iz) & 1;

  vec3 disp = disp_fine;
  vec3 n = norm_fine;
  float foam = foam_fine;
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

  // Water body colour from Pope & Fry Beer-Lambert absorption (u_oceanWater.rgb),
  // with subtle turquoise subsurface scatter on thin steep wave crests and
  // crisp frothy whitecaps where Jacobian folding triggers foam.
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
  v_tangent = vec4(1.0, 0.0, 0.0, 1.0);
  v_tint = vec4(col, 1.0);
  v_uv2 = vec2(-1.0);
  gl_Position = u_viewProj * vec4(pos, 1.0);
}
