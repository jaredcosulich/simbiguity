// Three- or four-cascade FFT ocean vertex shader (WGSL port of ocean.vert).
@group(1) @binding(9) var t_heightMap: texture_2d<f32>;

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
};

struct OceanSample {
  disp: vec3<f32>,
  norm: vec3<f32>,
  foam: f32,
  variance: f32,
};

struct CascadeF16Sample {
  disp: vec3<f32>,
  slope: vec2<f32>,
  variance: f32,
  foam: f32,
};

fn mod_pos(a: i32, m: i32) -> i32 {
  let r = a % m;
  return select(r, r + m, r < 0);
}

fn shore_curve(x: f32) -> f32 {
  return 3.2 * sin(x * 0.042) + 1.4 * cos(x * 0.095);
}

fn sample_cascade_f16(world_xz: vec2<f32>, cascade: i32, inv_size: f32, n_f: f32, n_i: i32) -> CascadeF16Sample {
  let uv = fract(world_xz * inv_size);
  let f = uv * n_f;
  let x0 = mod_pos(i32(floor(f.x)), n_i);
  let z0 = mod_pos(i32(floor(f.y)), n_i);
  let x1 = (x0 + 1) % n_i;
  let z1 = (z0 + 1) % n_i;
  let tx = fract(f.x);
  let tz = fract(f.y);
  let x_off = cascade * n_i;

  let d00 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, z0), 0);
  let d10 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, z0), 0);
  let d01 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, z1), 0);
  let d11 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, z1), 0);
  let df = mix(mix(d00, d10, tx), mix(d01, d11, tx), tz);

  let s00 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, n_i + z0), 0);
  let s10 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, n_i + z0), 0);
  let s01 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, n_i + z1), 0);
  let s11 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, n_i + z1), 0);
  let sf = mix(mix(s00, s10, tx), mix(s01, s11, tx), tz);

  var out: CascadeF16Sample;
  out.disp = df.xyz;
  out.slope = sf.xy;
  out.variance = max(sf.z - dot(sf.xy, sf.xy), 0.0);
  out.foam = max(df.a, sf.a);
  return out;
}

fn eval_ocean_f16(world_xz: vec2<f32>, dist: f32, n_f: f32, n_i: i32, num_c: i32) -> OceanSample {
  let w0 = smoothstep(3800.0, 700.0, dist);
  let w1 = smoothstep(950.0, 180.0, dist);
  let w2 = smoothstep(280.0, 55.0, dist);
  let has_c4 = num_c >= 4 && u.u_oceanCascade.w > 0.0 && u.u_oceanCascade.w < 1.0;
  let w3 = select(0.0, smoothstep(85.0, 16.0, dist), has_c4);

  var total_disp = vec3<f32>(0.0);
  var slope = vec2<f32>(0.0);
  var foam_sum = 0.0;
  var var_sum = 0.0;

  if (w0 > 0.001) {
    let s0 = sample_cascade_f16(world_xz, 0, u.u_oceanCascade.x, n_f, n_i);
    total_disp += s0.disp * w0;
    slope += s0.slope * w0;
    var_sum += s0.variance * w0;
    foam_sum += s0.foam * w0;
  }
  if (w1 > 0.001 && num_c >= 2) {
    let s1 = sample_cascade_f16(world_xz, 1, u.u_oceanCascade.y, n_f, n_i);
    total_disp += s1.disp * w1;
    slope += s1.slope * w1;
    var_sum += s1.variance * w1;
    foam_sum += s1.foam * w1;
  }
  if (w2 > 0.001 && num_c >= 3) {
    let s2 = sample_cascade_f16(world_xz, 2, u.u_oceanCascade.z, n_f, n_i);
    total_disp += s2.disp * w2;
    slope += s2.slope * w2;
    var_sum += s2.variance * w2;
    foam_sum += s2.foam * w2;
  }
  if (w3 > 0.001) {
    let s3 = sample_cascade_f16(world_xz, 3, u.u_oceanCascade.w, n_f, n_i);
    total_disp += s3.disp * w3;
    slope += s3.slope * w3;
    var_sum += s3.variance * w3;
    foam_sum += s3.foam * w3;
  }

  if (u.u_weatherSnow.x > 0.0) {
    let local_d = (world_xz.y - u.u_weatherSnow.y + shore_curve(world_xz.x)) * u.u_weatherSnow.x;
    let damp = smoothstep(-0.15, 2.2, local_d);
    total_disp = vec3<f32>(total_disp.x * damp, total_disp.y * mix(0.06, 1.0, damp), total_disp.z * damp);
    slope *= mix(0.25, 1.0, damp);
  }

  var out: OceanSample;
  out.disp = total_disp;
  out.norm = normalize(vec3<f32>(slope.x, 1.0, slope.y));
  out.foam = clamp(foam_sum * u.u_oceanScale.w, 0.0, 1.0);
  out.variance = clamp(var_sum, 0.0, 1.0);
  return out;
}

fn sample_cascade(world_xz: vec2<f32>, cascade: i32, inv_size: f32, n_f: f32, n_i: i32) -> OceanSample {
  let uv = fract(world_xz * inv_size);
  let f = uv * n_f;
  let x0 = mod_pos(i32(floor(f.x)), n_i);
  let z0 = mod_pos(i32(floor(f.y)), n_i);
  let x1 = (x0 + 1) % n_i;
  let z1 = (z0 + 1) % n_i;
  let tx = fract(f.x);
  let tz = fract(f.y);
  let x_off = cascade * n_i;

  let d00 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, z0), 0);
  let d10 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, z0), 0);
  let d01 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, z1), 0);
  let d11 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, z1), 0);
  let df = mix(mix(d00, d10, tx), mix(d01, d11, tx), tz);

  let n00 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, n_i + z0), 0);
  let n10 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, n_i + z0), 0);
  let n01 = textureLoad(t_heightMap, vec2<i32>(x_off + x0, n_i + z1), 0);
  let n11 = textureLoad(t_heightMap, vec2<i32>(x_off + x1, n_i + z1), 0);
  let nf = mix(mix(n00, n10, tx), mix(n01, n11, tx), tz);

  var out: OceanSample;
  out.disp = vec3<f32>(
    (df.r * 2.0 - 1.0) * u.u_oceanScale.x,
    (df.g * 2.0 - 1.0) * u.u_oceanScale.y,
    (df.b * 2.0 - 1.0) * u.u_oceanScale.x,
  );
  out.norm = normalize(vec3<f32>(nf.r * 2.0 - 1.0, max(nf.g, 0.08), nf.b * 2.0 - 1.0));
  out.foam = df.a;
  out.variance = 0.0;
  return out;
}

fn eval_ocean(world_xz: vec2<f32>, dist: f32, n_f: f32, n_i: i32) -> OceanSample {
  let w0 = smoothstep(3200.0, 800.0, dist);
  let w1 = smoothstep(750.0, 140.0, dist);
  let w2 = smoothstep(180.0, 35.0, dist);

  var total_disp = vec3<f32>(0.0);
  var slope = vec2<f32>(0.0);
  var foam_sum = 0.0;

  if (w0 > 0.001) {
    let s0 = sample_cascade(world_xz, 0, u.u_oceanCascade.x, n_f, n_i);
    total_disp += s0.disp * w0;
    slope += (s0.norm.xz / max(s0.norm.y, 0.12)) * w0;
    foam_sum += s0.foam * w0;
  }
  if (w1 > 0.001) {
    let s1 = sample_cascade(world_xz, 1, u.u_oceanCascade.y, n_f, n_i);
    total_disp += s1.disp * w1;
    slope += (s1.norm.xz / max(s1.norm.y, 0.12)) * w1;
    foam_sum += s1.foam * w1;
  }
  if (w2 > 0.001) {
    let s2 = sample_cascade(world_xz, 2, u.u_oceanCascade.z, n_f, n_i);
    total_disp += s2.disp * w2;
    slope += (s2.norm.xz / max(s2.norm.y, 0.12)) * w2;
    foam_sum += s2.foam * w2;
  }

  var out: OceanSample;
  out.disp = total_disp;
  out.norm = normalize(vec3<f32>(slope.x, 1.0, slope.y));
  out.foam = clamp(foam_sum * u.u_oceanScale.w, 0.0, 1.0);
  out.variance = 0.0;
  return out;
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
  let ix = i32(round(in.a_position.x));
  let iz = i32(round(in.a_position.z));
  let spacing = u.u_terrainRing.z;
  let half_n = u.u_terrainRing.w;
  let levels = max(i32(round(u.u_terrainAtlas.z)), 1);
  let level = i32(round(u.u_terrainAtlas.w));
  let atlas_dims = textureDimensions(t_heightMap);
  let tex_n = i32(atlas_dims.y / 2u);

  let rel_xz = u.u_terrainRing.xy + vec2<f32>(f32(ix), f32(iz)) * spacing;
  let world_xz = rel_xz + u.u_terrainAtlas.xy;
  let dist = length(rel_xz);

  let d = f32(max(abs(ix), abs(iz)));
  let start = half_n * 0.75;
  let alpha = select(0.0, clamp((d - start) / max(half_n - start, 1.0), 0.0, 1.0), level + 1 < levels);
  let odd_x = abs(ix) & 1;
  let odd_z = abs(iz) & 1;

  let flags = i32(u.u_weatherAnim.w + 0.5);
  let is_float = (flags & 1) != 0;

  if (is_float) {
    let n_i = max(tex_n, 4);
    let num_c = clamp(i32(atlas_dims.x) / n_i, 1, 4);
    let n_f = f32(n_i);
    let fine = eval_ocean_f16(world_xz, dist, n_f, n_i, num_c);
    var disp = fine.disp;
    var n = fine.norm;
    var foam = fine.foam;
    var vert_var = fine.variance;
    if (alpha > 0.0 && (odd_x != 0 || odd_z != 0)) {
      let step_off = vec2<f32>(f32(odd_x), f32(odd_z)) * spacing;
      let sa = eval_ocean_f16(world_xz - step_off, length(rel_xz - step_off), n_f, n_i, num_c);
      let sb = eval_ocean_f16(world_xz + step_off, length(rel_xz + step_off), n_f, n_i, num_c);
      disp = mix(fine.disp, 0.5 * (sa.disp + sb.disp), alpha);
      n = normalize(mix(fine.norm, normalize(sa.norm + sb.norm), alpha));
      foam = mix(fine.foam, 0.5 * (sa.foam + sb.foam), alpha);
      vert_var = mix(fine.variance, 0.5 * (sa.variance + sb.variance), alpha);
    }
    let pos = vec3<f32>(rel_xz.x + disp.x, disp.y, rel_xz.y + disp.z);
    let has_c4 = u.u_oceanCascade.w > 0.0 && u.u_oceanCascade.w < 1.0;
    var out: VsOut;
    out.v_world = pos;
    out.v_normal = n;
    out.v_uv = world_xz * select(u.u_oceanCascade.z, u.u_oceanCascade.w, has_c4);
    out.v_tangent = vec4<f32>(disp.y, foam, dist, vert_var);
    out.v_tint = vec4<f32>(u.u_oceanWater.rgb, 1.0);
    out.v_uv2 = world_xz;
    out.pos = gl_clip_to_wgpu(u.u_viewProj * vec4<f32>(pos, 1.0));
    return out;
  }

  let n_i = select(max(i32(round(u.u_oceanCascade.w)), 4), tex_n, tex_n >= 4);
  let n_f = f32(n_i);
  let fine = eval_ocean(world_xz, dist, n_f, n_i);
  var disp = fine.disp;
  var n = fine.norm;
  var foam = fine.foam;
  if (alpha > 0.0 && (odd_x != 0 || odd_z != 0)) {
    let step_off = vec2<f32>(f32(odd_x), f32(odd_z)) * spacing;
    let sa = eval_ocean(world_xz - step_off, length(rel_xz - step_off), n_f, n_i);
    let sb = eval_ocean(world_xz + step_off, length(rel_xz + step_off), n_f, n_i);
    disp = mix(fine.disp, 0.5 * (sa.disp + sb.disp), alpha);
    n = normalize(mix(fine.norm, normalize(sa.norm + sb.norm), alpha));
    foam = mix(fine.foam, 0.5 * (sa.foam + sb.foam), alpha);
  }

  let pos = vec3<f32>(rel_xz.x + disp.x, disp.y, rel_xz.y + disp.z);
  let crest = smoothstep(0.05, 0.65, disp.y / max(u.u_oceanScale.y * 0.35, 0.08))
            * clamp(1.0 - n.y * 0.85, 0.0, 1.0);
  let scatter_tint = mix(vec3<f32>(0.03, 0.22, 0.24), vec3<f32>(0.08, 0.36, 0.34), clamp(1.0 - u.u_oceanWater.a / 12.0, 0.0, 1.0));
  let water_col = u.u_oceanWater.rgb + scatter_tint * crest * 0.55;
  let foam_col = vec3<f32>(0.94, 0.96, 0.99);
  let foam_mask = smoothstep(0.08, 0.58, foam);
  let col = mix(water_col, foam_col, foam_mask);

  var out: VsOut;
  out.v_world = pos;
  out.v_normal = n;
  out.v_uv = world_xz * u.u_oceanCascade.z;
  out.v_tangent = vec4<f32>(disp.y, foam, dist, 0.0);
  out.v_tint = vec4<f32>(col, 1.0);
  out.v_uv2 = world_xz;
  out.pos = gl_clip_to_wgpu(u.u_viewProj * vec4<f32>(pos, 1.0));
  return out;
}
