// Indirect light, contact shadows, baked/sky IBL reflections, and SSR (WGSL port of ssr.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;
@group(1) @binding(3) var t_src3: texture_2d<f32>;
@group(1) @binding(4) var t_src4: texture_2d<f32>;
@group(1) @binding(5) var t_probes: texture_2d<f32>;
@group(1) @binding(6) var t_bakedAtlas: texture_2d_array<f32>;
@group(1) @binding(7) var t_skyIbl: texture_2d<f32>;
@group(1) @binding(9) var t_reflProbes: texture_2d<f32>;
@group(1) @binding(10) var t_rtDiffuse: texture_2d<f32>;
@group(1) @binding(11) var t_rtSpec: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const MARCH: i32 = 32;
const REFINE: i32 = 5;
const CONTACT_STEPS: i32 = 8;
const MAX_LIGHTS: i32 = 8;
const PROBE_INNER: f32 = 6.0;
const PROBE_TILE: f32 = 8.0;

fn gl_mod(x: f32, y: f32) -> f32 {
  return x - y * floor(x / y);
}

fn world_at(uv: vec2<f32>) -> vec3<f32> {
  let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
  let w = u.u_invViewProj * vec4<f32>(wgpu_uv_to_ndc(uv), depth * 2.0 - 1.0, 1.0);
  return w.xyz / w.w;
}

fn normal_at(uv: vec2<f32>, p: vec3<f32>) -> vec3<f32> {
  let px = u.u_pass.zw;
  let r = world_at(uv + vec2<f32>(px.x, 0.0)) - p;
  let l = p - world_at(uv - vec2<f32>(px.x, 0.0));
  let up_d = world_at(uv - vec2<f32>(0.0, px.y)) - p;
  let dn_d = p - world_at(uv + vec2<f32>(0.0, px.y));
  let n = normalize(cross(
    select(l, r, dot(r, r) < dot(l, l)),
    select(dn_d, up_d, dot(up_d, up_d) < dot(dn_d, dn_d)),
  ));
  return select(n, -n, dot(n, u.u_eye.xyz - p) < 0.0);
}

fn oct_encode(d_in: vec3<f32>) -> vec2<f32> {
  let d = d_in / (abs(d_in.x) + abs(d_in.y) + abs(d_in.z));
  var p = d.xy;
  if (d.z < 0.0) {
    p = (1.0 - abs(p.yx)) * vec2<f32>(select(-1.0, 1.0, p.x >= 0.0), select(-1.0, 1.0, p.y >= 0.0));
  }
  return p;
}

fn probe_texel(i: f32, d: vec3<f32>, part: f32) -> vec4<f32> {
  let size = vec2<f32>(textureDimensions(t_probes));
  let cols = u.u_probeSpacing.w;
  var tile = vec2<f32>(gl_mod(i, cols), floor(i / cols)) * PROBE_TILE;
  tile.y += part * size.y * 0.5;
  let px = tile + 1.0 + (oct_encode(d) * 0.5 + 0.5) * PROBE_INNER;
  return textureSampleLevel(t_probes, s_linear_clamp, px / size, 0.0);
}

fn probe_covers(x: vec3<f32>) -> bool {
  if (u.u_probeCounts.w < 0.5) { return false; }
  let lo = u.u_probeOrigin.xyz - 0.5 * u.u_probeSpacing.xyz;
  let hi = u.u_probeOrigin.xyz + (u.u_probeCounts.xyz - 0.5) * u.u_probeSpacing.xyz;
  return all(x >= lo - vec3<f32>(1e-4)) && all(x <= hi + vec3<f32>(1e-4));
}

fn probe_irradiance(x: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
  let biased = x + n * u.u_probeOrigin.w;
  let counts = u.u_probeCounts.xyz;
  let c = clamp((biased - u.u_probeOrigin.xyz) / u.u_probeSpacing.xyz, vec3<f32>(0.0), counts - 1.0);
  let base = clamp(floor(c), vec3<f32>(0.0), counts - 2.0);
  let alpha = clamp(c - base, vec3<f32>(0.0), vec3<f32>(1.0));
  var sum = vec3<f32>(0.0);
  var total = 0.0;
  for (var k: i32 = 0; k < 8; k++) {
    let off = vec3<f32>(f32(k & 1), f32((k >> 1) & 1), f32((k >> 2) & 1));
    let g = base + off;
    let idx = g.x + counts.x * (g.y + counts.y * g.z);
    let probe = u.u_probeOrigin.xyz + g * u.u_probeSpacing.xyz;
    let tri = mix(1.0 - alpha, alpha, off);
    let toProbe = probe - x;
    let lt = length(toProbe);
    let dirTo = select(n, toProbe / lt, lt > 1e-9);
    let facing = (dot(dirTo, n) + 1.0) * 0.5;
    var w = facing * facing + 0.2;
    let fromProbe = biased - probe;
    let d = length(fromProbe);
    if (d > 1e-9) {
      let m = probe_texel(idx, fromProbe / d, 1.0).rg;
      if (d > m.x) {
        let variance = abs(m.y - m.x * m.x);
        let gap = d - m.x;
        let cheb = variance / max(variance + gap * gap, 1e-12);
        w *= max(cheb * cheb * cheb, 0.05);
      }
    }
    if (w < 0.2) { w = w * w * w / 0.04; }
    w = max(w * tri.x * tri.y * tri.z, 0.0);
    sum += w * probe_texel(idx, n, 0.0).rgb;
    total += w;
  }
  return select(vec3<f32>(0.0), sum / total, total > 1e-12);
}

fn oct_pyramid_mip_rect(topInner: f32, mip: f32) -> vec3<f32> {
  if (mip < 0.5) { return vec3<f32>(0.0, 0.0, topInner); }
  let x0 = topInner + 2.0;
  var y0 = 0.0;
  for (var k: i32 = 1; k < 8; k++) {
    let fk = f32(k);
    let innerK = max(floor(topInner * exp2(-fk)), 4.0);
    if (fk < mip - 0.5) {
      y0 += innerK + 2.0;
    } else {
      return vec3<f32>(x0, y0, innerK);
    }
  }
  return vec3<f32>(x0, y0, 4.0);
}

fn sample_sky_ibl_mip(mip: f32, dir: vec3<f32>) -> vec3<f32> {
  let size = vec2<f32>(textureDimensions(t_skyIbl));
  let topInner = max(u.u_skyIblParams.y, 4.0);
  let rect = oct_pyramid_mip_rect(topInner, mip);
  let oct = oct_encode(normalize(dir)) * 0.5 + 0.5;
  let px = rect.xy + vec2<f32>(1.0) + oct * rect.z;
  return textureSampleLevel(t_skyIbl, s_linear_clamp, px / size, 0.0).rgb;
}

fn sample_sky_ibl(dir: vec3<f32>, rough: f32) -> vec3<f32> {
  let mMax = max(u.u_skyIblParams.x - 1.0, 0.0);
  let lod = clamp(rough, 0.0, 1.0) * mMax;
  let m0 = floor(lod);
  let m1 = min(m0 + 1.0, mMax);
  return mix(sample_sky_ibl_mip(m0, dir), sample_sky_ibl_mip(m1, dir), lod - m0);
}

fn baked_weight(k: i32) -> vec3<f32> {
  if (k == 0) { return u.u_bakedWeight0.rgb; }
  if (k == 1) { return u.u_bakedWeight1.rgb; }
  if (k == 2) { return u.u_bakedWeight2.rgb; }
  if (k == 3) { return u.u_bakedWeight3.rgb; }
  if (k == 4) { return u.u_bakedWeight4.rgb; }
  if (k == 5) { return u.u_bakedWeight5.rgb; }
  if (k == 6) { return u.u_bakedWeight6.rgb; }
  return u.u_bakedWeight7.rgb;
}

fn box_parallax_dir(p: vec3<f32>, r: vec3<f32>, bmin: vec3<f32>, bmax: vec3<f32>, c: vec3<f32>) -> vec3<f32> {
  let safeR = vec3<f32>(
    select(r.x, select(-1e-6, 1e-6, r.x >= 0.0), abs(r.x) < 1e-6),
    select(r.y, select(-1e-6, 1e-6, r.y >= 0.0), abs(r.y) < 1e-6),
    select(r.z, select(-1e-6, 1e-6, r.z >= 0.0), abs(r.z) < 1e-6),
  );
  let invR = 1.0 / safeR;
  let t0 = (bmin - p) * invR;
  let t1 = (bmax - p) * invR;
  let tFar = max(t0, t1);
  let tHit = max(min(tFar.x, min(tFar.y, tFar.z)), 0.0);
  let hit = p + r * tHit;
  let toHit = hit - c;
  return select(r, normalize(toHit), dot(toHit, toHit) > 1e-12);
}

fn refl_probe_pos(i: i32) -> vec4<f32> {
  if (i == 0) { return u.u_reflProbePos0; }
  if (i == 1) { return u.u_reflProbePos1; }
  if (i == 2) { return u.u_reflProbePos2; }
  return u.u_reflProbePos3;
}

fn refl_probe_min(i: i32) -> vec4<f32> {
  if (i == 0) { return u.u_reflProbeMin0; }
  if (i == 1) { return u.u_reflProbeMin1; }
  if (i == 2) { return u.u_reflProbeMin2; }
  return u.u_reflProbeMin3;
}

fn refl_probe_max(i: i32) -> vec4<f32> {
  if (i == 0) { return u.u_reflProbeMax0; }
  if (i == 1) { return u.u_reflProbeMax1; }
  if (i == 2) { return u.u_reflProbeMax2; }
  return u.u_reflProbeMax3;
}

fn sample_refl_probe_pyramid(idx: i32, dir: vec3<f32>, rough: f32) -> vec3<f32> {
  let size = vec2<f32>(textureDimensions(t_reflProbes));
  let mMax = max(u.u_reflProbeParams.y - 1.0, 0.0);
  let topInner = max(u.u_reflProbeParams.z, 4.0);
  let yOff = f32(idx) * max(u.u_reflProbeParams.w, 6.0);
  let lod = clamp(rough, 0.0, 1.0) * mMax;
  let m0 = floor(lod);
  let m1 = min(m0 + 1.0, mMax);
  let oct = oct_encode(normalize(dir)) * 0.5 + 0.5;
  let r0 = oct_pyramid_mip_rect(topInner, m0);
  let r1 = oct_pyramid_mip_rect(topInner, m1);
  let uv0 = (vec2<f32>(r0.x, yOff + r0.y) + vec2<f32>(1.0) + oct * r0.z) / size;
  let uv1 = (vec2<f32>(r1.x, yOff + r1.y) + vec2<f32>(1.0) + oct * r1.z) / size;
  let c0 = textureSampleLevel(t_reflProbes, s_linear_clamp, uv0, 0.0).rgb;
  let c1 = textureSampleLevel(t_reflProbes, s_linear_clamp, uv1, 0.0).rgb;
  return mix(c0, c1, lod - m0);
}

fn sample_live_refl_probes(p: vec3<f32>, rDir: vec3<f32>, rough: f32) -> vec4<f32> {
  let count = i32(u.u_reflProbeParams.x + 0.5);
  if (count <= 0) { return vec4<f32>(0.0); }
  let rUnit = normalize(rDir);
  var sum = vec3<f32>(0.0);
  var wSum = 0.0;
  var maxCov = 0.0;
  for (var i: i32 = 0; i < 4; i++) {
    if (i >= count) { break; }
    let bmin = refl_probe_min(i);
    if (bmin.w < 0.5) { continue; }
    let bmax = refl_probe_max(i);
    let pos = refl_probe_pos(i);
    let outV = max(max(bmin.xyz - p, p - bmax.xyz), vec3<f32>(0.0));
    let outer = 1.0 - smoothstep(0.0, max(pos.w, 1e-3), length(outV));
    if (outer <= 1e-4) { continue; }
    maxCov = max(maxCov, outer);
    let center = 0.5 * (bmin.xyz + bmax.xyz);
    let halfExt = max(0.5 * (bmax.xyz - bmin.xyz), vec3<f32>(1e-4));
    let rel = abs(p - center) / halfExt;
    let innerPrio = max(1.0 - max(rel.x, max(rel.y, rel.z)), 0.0) + 0.05;
    let w = outer * innerPrio;
    let dir = box_parallax_dir(p, rUnit, bmin.xyz, bmax.xyz, pos.xyz);
    sum += sample_refl_probe_pyramid(i, dir, rough) * w;
    wSum += w;
  }
  return select(vec4<f32>(0.0), vec4<f32>(sum / wSum, clamp(maxCov, 0.0, 1.0)), wSum > 1e-6);
}

fn baked_reflection(p: vec3<f32>, rDir: vec3<f32>, rough: f32) -> vec3<f32> {
  let dir = box_parallax_dir(p, normalize(rDir), u.u_bakedBoxMin.xyz, u.u_bakedBoxMax.xyz, u.u_bakedReflPos.xyz);
  let mMax = max(u.u_bakedParams.z - 1.0, 0.0);
  let lod = clamp(rough, 0.0, 1.0) * mMax;
  let m0 = floor(lod);
  let m1 = min(m0 + 1.0, mMax);
  let frac = lod - m0;
  let size = vec2<f32>(textureDimensions(t_bakedAtlas));
  let inner = max(u.u_bakedParams.w, 2.0);
  let tile = max(u.u_bakedReflPos.w, inner + 2.0);
  let reflY0 = u.u_bakedVolCounts.w;
  let oct = oct_encode(dir) * 0.5 + 0.5;
  let uv0 = vec2<f32>(m0 * tile + 1.0 + oct.x * inner, reflY0 + 1.0 + oct.y * inner) / size;
  let uv1 = vec2<f32>(m1 * tile + 1.0 + oct.x * inner, reflY0 + 1.0 + oct.y * inner) / size;
  var sum = vec3<f32>(0.0);
  let count = i32(u.u_bakedParams.x + 0.5);
  for (var k: i32 = 0; k < MAX_LIGHTS; k++) {
    if (k >= count) { break; }
    let w = baked_weight(k);
    if (w.r <= 0.0 && w.g <= 0.0 && w.b <= 0.0) { continue; }
    let c0 = textureSampleLevel(t_bakedAtlas, s_linear_clamp, uv0, k, 0.0).rgb;
    let c1 = textureSampleLevel(t_bakedAtlas, s_linear_clamp, uv1, k, 0.0).rgb;
    sum += w * mix(c0, c1, frac);
  }
  return sum;
}

fn contact_shadow_ray(p: vec3<f32>, n: vec3<f32>, lDir: vec3<f32>, jitter: f32) -> f32 {
  let maxDist = max(u.u_contactShadow.x, 0.02);
  let thickness = max(u.u_contactShadow.y, 0.01);
  let o = p + n * 0.005;
  let c0 = u.u_viewProj * vec4<f32>(o, 1.0);
  let c1 = u.u_viewProj * vec4<f32>(o + lDir * maxDist, 1.0);
  var vis = 1.0;
  for (var i: i32 = 0; i < CONTACT_STEPS; i++) {
    let frac = (f32(i) + 0.35 + 0.65 * jitter) / f32(CONTACT_STEPS);
    let c = mix(c0, c1, frac);
    if (c.w <= 0.0) { break; }
    let invW = 1.0 / c.w;
    let quv = ndc_to_wgpu_uv(c.xy * invW);
    if (quv.x < 0.0 || quv.y < 0.0 || quv.x > 1.0 || quv.y > 1.0) { break; }
    let zd = textureSampleLevel(t_src2, s_nearest_clamp, quv, 0.0).r;
    if (zd >= 1.0) { continue; }
    let rayDepth = c.z * invW * 0.5 + 0.5;
    if (rayDepth > zd + 1e-5) {
      let t = maxDist * frac;
      let q = o + lDir * t;
      let behind = length(q - u.u_eye.xyz) - length(world_at(quv) - u.u_eye.xyz);
      if (behind > 0.004 && behind < thickness + 0.15 * t) {
        let edge = min(quv, 1.0 - quv);
        let screenFade = smoothstep(0.0, 0.04, min(edge.x, edge.y));
        let endFade = smoothstep(1.0, 0.65, frac);
        vis = min(vis, 1.0 - u.u_contactShadow.z * screenFade * endFade);
        if (vis <= 0.05) { break; }
      }
    }
  }
  return vis;
}

fn contact_shadow_factor(p: vec3<f32>, n: vec3<f32>, jitter: f32) -> f32 {
  let lcCount = u_lightCount();
  if (u.u_contactShadow.w < 0.5 || lcCount <= 0) { return 1.0; }
  var bestW = 0.0;
  var bestDir = vec3<f32>(0.0);
  for (var i: i32 = 0; i < MAX_LIGHTS; i++) {
    if (i >= lcCount) { break; }
    let lp = u.u_lights[i * 4];
    let lc = u.u_lights[i * 4 + 1];
    let lk = u.u_lights[i * 4 + 3];
    if (lk.z < 0.5) { continue; }
    var lDir: vec3<f32>;
    var w: f32;
    if (lp.w < 0.5) {
      lDir = normalize(lp.xyz);
      w = lc.w;
    } else {
      let toL = lp.xyz - p;
      let d2 = max(dot(toL, toL), 1e-4);
      lDir = toL * inverseSqrt(d2);
      w = lc.w / d2;
    }
    let nl = dot(n, lDir);
    if (nl <= 0.02 || w <= 0.0) { continue; }
    w *= nl;
    if (w > bestW) {
      bestW = w;
      bestDir = lDir;
    }
  }
  return select(1.0, contact_shadow_ray(p, n, bestDir, jitter), bestW > 0.0);
}

fn lit_at(uv: vec2<f32>) -> vec3<f32> {
  let ao = select(1.0, textureSampleLevel(t_src3, s_linear_clamp, uv, 0.0).r, u.u_gi.y > 0.0);
  return textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb
       + textureSampleLevel(t_src4, s_linear_clamp, uv, 0.0).rgb * ao;
}

fn ssr_hash12(p: vec2<f32>) -> f32 {
  var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

fn ssr_puddle_ripple_normal(xz: vec2<f32>, timeS: f32, rainStr: f32) -> vec3<f32> {
  if (rainStr <= 0.0) { return vec3<f32>(0.0, 1.0, 0.0); }
  let g = xz * 2.4;
  let ig = floor(g);
  var dh = vec2<f32>(0.0);
  for (var dz: i32 = -1; dz <= 1; dz++) {
    for (var dx: i32 = -1; dx <= 1; dx++) {
      let cell = ig + vec2<f32>(f32(dx), f32(dz));
      let h1 = ssr_hash12(cell + vec2<f32>(13.7, 7.3));
      let h2 = ssr_hash12(cell + vec2<f32>(29.1, 41.9));
      let h3 = ssr_hash12(cell + vec2<f32>(53.3, 19.7));
      let center = cell + vec2<f32>(0.2 + 0.6 * h1, 0.2 + 0.6 * h2);
      let off = g - center;
      let dist = length(off);
      let age = fract(timeS * (0.75 + 0.55 * h3) + h3);
      let radius = age * 0.55;
      let delta = dist - radius;
      let env = exp(-delta * delta * 95.0) * (1.0 - age) * (1.0 - age);
      let waveGrad = (42.0 * cos(delta * 42.0) - 190.0 * delta * sin(delta * 42.0)) * env * 0.0045 * rainStr;
      if (dist > 1e-4) {
        dh += waveGrad * (off / dist);
      }
    }
  }
  return normalize(vec3<f32>(-dh.x, 1.0, -dh.y));
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let light = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0);
  let surface = textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0);
  let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
  let aoData = select(vec4<f32>(1.0, 0.0, 0.0, 0.0), textureSampleLevel(t_src3, s_linear_clamp, uv, 0.0), u.u_gi.y > 0.0);
  let ao = aoData.r;
  let bentN = aoData.gba;
  if (depth >= 1.0) {
    return vec4<f32>(light.rgb + textureSampleLevel(t_src4, s_linear_clamp, uv, 0.0).rgb * ao, light.a);
  }
  let p = world_at(uv);
  let n = normal_at(uv, p);
  let fc = gl_frag_coord(pos);
  let jitter = fract(52.9829189 * fract(dot(fc, vec2<f32>(0.06711056, 0.00583715))));
  let contactVis = contact_shadow_factor(p, n, jitter);
  let useBakedRefl = u.u_bakedParams.x > 0.5 && u.u_bakedParams.z > 0.5;
  let expVal = u_exposure();
  if (u.u_meta1.w > 1.5 && u.u_bakedParams.x <= 0.5) {
    let t4 = textureSampleLevel(t_src4, s_linear_clamp, uv, 0.0);
    let isUnlit = surface.a <= 0.0 && t4.a <= 0.0;
    let directVis = select(contactVis, 1.0, isUnlit);
    let rtDiff = textureSampleLevel(t_rtDiffuse, s_linear_clamp, uv, 0.0).rgb;
    let rtSpec = textureSampleLevel(t_rtSpec, s_linear_clamp, uv, 0.0).rgb;
    let rtColor = light.rgb * directVis + t4.rgb * (rtDiff * expVal) + surface.rgb * (rtSpec * expVal);
    return vec4<f32>(rtColor, light.a);
  }
  var color = light.rgb * contactVis + textureSampleLevel(t_src4, s_linear_clamp, uv, 0.0).rgb * ao;
  if (max(surface.r, max(surface.g, surface.b)) <= 0.0) {
    return vec4<f32>(color, light.a);
  }
  let v = normalize(u.u_eye.xyz - p);
  let rough = surface.a;
  var nRefl = n;
  if (u.u_weatherAnim.x > 0.0 && rough < 0.045 && n.y > 0.90) {
    let rippleW = (1.0 - smoothstep(0.02, 0.045, rough)) * smoothstep(0.90, 0.98, n.y);
    let ripN = ssr_puddle_ripple_normal(p.xz, u.u_weatherAnim.y, u.u_weatherAnim.x);
    nRefl = normalize(mix(n, ripN, rippleW));
  }
  let nv = clamp(dot(nRefl, v), 0.0, 1.0);
  let r = reflect(-v, nRefl);

  let useSkyIbl = u.u_skySh6.w > 0.5 && u.u_skyIblParams.x > 0.5 && (u.u_skyIblParams.w > 0.5 || !probe_covers(p));
  var distantEnv: vec3<f32>;
  if (useSkyIbl) {
    distantEnv = sample_sky_ibl(r, rough) * expVal;
  } else {
    let e = select(vec3<f32>(u_ambient()), probe_irradiance(p, r), probe_covers(p));
    distantEnv = e / PI * expVal;
  }
  var reflected: vec3<f32>;
  if (useBakedRefl) {
    reflected = baked_reflection(p, r, rough) * expVal;
  } else if (u.u_reflProbeParams.x > 0.5) {
    let rp = sample_live_refl_probes(p, r, rough);
    let metalEst = smoothstep(0.15, 0.5, max(surface.r, max(surface.g, surface.b)));
    let rpWeight = rp.a * (1.0 - rough * rough * (1.0 - metalEst));
    reflected = mix(distantEnv, rp.rgb * expVal, rpWeight);
  } else {
    reflected = distantEnv;
  }

  let ssrFade = (1.0 - smoothstep(0.20, 0.65, rough)) * (1.0 - smoothstep(0.75, 0.98, dot(r, v)));
  if (u.u_gi.w > 0.5 && ssrFade > 1e-3) {
    let far = u.u_gi.z;
    let o = p + n * 0.02;
    let rc0 = u.u_viewProj * vec4<f32>(o, 1.0);
    let rc1 = u.u_viewProj * vec4<f32>(o + r * far, 1.0);
    var before = 0.0;
    var hitT = -1.0;
    for (var i: i32 = 0; i < MARCH; i++) {
      let s = (f32(i) + jitter) / f32(MARCH);
      let frac = s * s;
      let t = far * frac;
      let c = mix(rc0, rc1, frac);
      if (c.w <= 0.0) { break; }
      let invW = 1.0 / c.w;
      let quv = ndc_to_wgpu_uv(c.xy * invW);
      if (quv.x < 0.0 || quv.y < 0.0 || quv.x > 1.0 || quv.y > 1.0) { break; }
      let zd = textureSampleLevel(t_src2, s_nearest_clamp, quv, 0.0).r;
      if (zd < 1.0 && (c.z * invW * 0.5 + 0.5) > zd) {
        let q = o + r * t;
        let behind = length(q - u.u_eye.xyz) - length(world_at(quv) - u.u_eye.xyz);
        if (behind > 0.0 && behind < 0.15 + 0.08 * t) {
          var lo = before;
          var hi = t;
          for (var k: i32 = 0; k < REFINE; k++) {
            let mid = 0.5 * (lo + hi);
            let mc = mix(rc0, rc1, mid / far);
            let muv = ndc_to_wgpu_uv(mc.xy / mc.w);
            let m = o + r * mid;
            if (length(m - u.u_eye.xyz) > length(world_at(muv) - u.u_eye.xyz)) { hi = mid; } else { lo = mid; }
          }
          hitT = hi;
          break;
        }
      }
      before = t;
    }
    if (hitT > 0.0) {
      let hc = u.u_viewProj * vec4<f32>(o + r * hitT, 1.0);
      let huv = ndc_to_wgpu_uv(hc.xy / hc.w);
      let blur = rough * hitT * 0.06 / max(hc.w, 1e-3) * vec2<f32>(u.u_pass.z / u.u_pass.w, 1.0);
      let seen = lit_at(huv) * 0.4
        + (lit_at(huv + vec2<f32>(blur.x, 0.0)) + lit_at(huv - vec2<f32>(blur.x, 0.0))
         + lit_at(huv + vec2<f32>(0.0, blur.y)) + lit_at(huv - vec2<f32>(0.0, blur.y))) * 0.15;
      let edge = min(huv, 1.0 - huv);
      let trust = smoothstep(0.0, 0.08, min(edge.x, edge.y))
        * (1.0 - smoothstep(0.7 * far, far, hitT))
        * ssrFade;
      reflected = mix(reflected, seen, trust);
    }
  }

  let so = clamp(pow(max(nv + ao, 1e-4), exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);
  var horiz = clamp(1.0 + 1.3 * dot(r, n), 0.0, 1.0);
  horiz *= horiz;
  let bnLen = length(bentN);
  var bnOcc = 1.0;
  if (u.u_gi.y > 0.0 && bnLen > 0.01) {
    let cosCone = 1.0 - clamp(ao, 0.0, 1.0);
    let width = 0.15 + 0.35 * clamp(rough, 0.0, 1.0);
    bnOcc = mix(0.25, 1.0, smoothstep(cosCone - width, cosCone, dot(r, bentN / bnLen)));
  }
  color += surface.rgb * reflected * so * horiz * bnOcc;
  return vec4<f32>(min(color, vec3<f32>(60000.0)), light.a);
}
