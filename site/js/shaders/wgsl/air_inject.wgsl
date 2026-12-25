// Froxel light injection (WGSL port of air_inject.frag / media.rs froxel_inject_cell).
@group(1) @binding(1) var t_shadowMaps: texture_2d_array<f32>;
@group(1) @binding(2) var t_shadowCube0: texture_cube<f32>;
@group(1) @binding(3) var t_shadowCube1: texture_cube<f32>;
@group(1) @binding(4) var t_shadowCube2: texture_cube<f32>;
@group(1) @binding(5) var t_shadowCube3: texture_cube<f32>;
@group(1) @binding(6) var t_src0: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const MAX_LIGHTS: i32 = 8;
const NOTHING: f32 = 1.0e30;

fn fix_cube_dir(d: vec3<f32>) -> vec3<f32> {
  let ad = abs(d);
  return select(vec3<f32>(d.x, -d.y, d.z), vec3<f32>(d.x, d.y, -d.z), ad.y >= ad.x && ad.y >= ad.z);
}

fn sample_shadow_2d(s: i32, uv: vec2<f32>) -> f32 {
  let atlas = f32(textureDimensions(t_shadowMaps).x);
  let scale = u.u_shadowParams[s].w / atlas;
  let halfTexel = 0.5 / atlas;
  let auv = clamp(uv * scale, vec2<f32>(halfTexel), vec2<f32>(max(scale - halfTexel, halfTexel)));
  let wgpuUv = vec2<f32>(auv.x, 1.0 - auv.y);
  return textureSampleLevel(t_shadowMaps, s_nearest_clamp, wgpuUv, s, 0.0).r;
}

fn sample_shadow_cube(s: i32, d_in: vec3<f32>) -> f32 {
  let d = fix_cube_dir(d_in);
  if (s == 0) { return textureSampleLevel(t_shadowCube0, s_nearest_clamp, d, 0.0).r; }
  if (s == 1) { return textureSampleLevel(t_shadowCube1, s_nearest_clamp, d, 0.0).r; }
  if (s == 2) { return textureSampleLevel(t_shadowCube2, s_nearest_clamp, d, 0.0).r; }
  return textureSampleLevel(t_shadowCube3, s_nearest_clamp, d, 0.0).r;
}

fn stored(s: i32, kind: i32, q: vec3<f32>, lp: vec3<f32>) -> f32 {
  if (kind == 2) {
    return sample_shadow_cube(s, q - lp);
  }
  if (kind == 0 && u.u_shadowCascadeSplits.w > 0.5 && i32(u.u_shadowCascadeSplits.w - 0.5) == s) {
    for (var ci: i32 = 0; ci < 3; ci++) {
      var cm = u.u_shadowMat[s];
      if (ci == 1) { cm = u.u_shadowCascadeMat1; }
      else if (ci == 2) { cm = u.u_shadowCascadeMat2; }
      let c = cm * vec4<f32>(q, 1.0);
      if (c.w <= 0.0) { continue; }
      let uv = c.xy / c.w * 0.5 + 0.5;
      if (uv.x >= 0.0 && uv.y >= 0.0 && uv.x <= 1.0 && uv.y <= 1.0) {
        var qOff = vec2<f32>(0.0, 0.0);
        if (ci == 1) { qOff = vec2<f32>(0.5, 0.0); }
        else if (ci == 2) { qOff = vec2<f32>(0.0, 0.5); }
        return sample_shadow_2d(s, uv * 0.5 + qOff);
      }
    }
    return NOTHING;
  }
  let c = u.u_shadowMat[s] * vec4<f32>(q, 1.0);
  if (c.w <= 0.0) { return NOTHING; }
  let uv = c.xy / c.w * 0.5 + 0.5;
  if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) { return NOTHING; }
  return sample_shadow_2d(s, uv);
}

fn visible(s: i32, x: vec3<f32>, lp: vec3<f32>) -> f32 {
  let prm = u.u_shadowParams[s];
  let kind = i32(prm.z + 0.5);
  let sun = kind == 0;
  let dr = select(length(x - lp), -dot(x, normalize(lp)), sun);
  let texel = select(prm.x * dr, prm.x, sun);
  return select(1.0, 0.0, stored(s, kind, x, lp) < dr - 2.0 * texel);
}

fn hg(g: f32, c: f32) -> f32 {
  let d = 1.0 + g * g - 2.0 * g * c;
  return (1.0 - g * g) / (4.0 * PI * d * sqrt(max(d, 1e-12)));
}

fn rayleigh_phase(c: f32) -> f32 {
  return (3.0 / (16.0 * PI)) * (1.0 + c * c);
}

fn range_window(d: f32, range: f32) -> f32 {
  if (range <= 0.0) { return 1.0; }
  let x = d / range;
  let w = clamp(1.0 - x * x * x * x, 0.0, 1.0);
  return w * w;
}

fn spot_cone(cosAngle: f32, cosOuter: f32, cosInner: f32) -> f32 {
  if (cosAngle <= cosOuter) { return 0.0; }
  let t = clamp((cosAngle - cosOuter) / max(cosInner - cosOuter, 1e-4), 0.0, 1.0);
  return t * t;
}

fn in_frame(lp: vec3<f32>, axis: vec3<f32>, tw: f32, th: f32, x: vec3<f32>) -> f32 {
  let right = normalize(cross(axis, vec3<f32>(0.0, 1.0, 0.0)));
  let up = cross(right, axis);
  let q = x - lp;
  let z = dot(q, axis);
  if (z <= 0.0) { return 0.0; }
  return select(0.0, 1.0, abs(dot(q, right)) <= z * tw && abs(dot(q, up)) <= z * th);
}

fn density(x: vec3<f32>) -> f32 {
  var d = u.u_airGrid.x;
  if (all(x >= u.u_airVolume0Min.xyz) && all(x <= u.u_airVolume0Max.xyz)) { d += u.u_airVolume0Min.w; }
  if (all(x >= u.u_airVolume1Min.xyz) && all(x <= u.u_airVolume1Max.xyz)) { d += u.u_airVolume1Min.w; }
  return d;
}

fn source(x: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
  let g = u.u_airMedium.z;
  var s = vec3<f32>(u_ambient() / PI);
  let lcCount = u_lightCount();
  for (var i: i32 = 0; i < MAX_LIGHTS; i++) {
    if (i >= lcCount) { break; }
    let p = u.u_lights[i * 4];
    let c = u.u_lights[i * 4 + 1];
    let a = u.u_lights[i * 4 + 2];
    let k = u.u_lights[i * 4 + 3];
    var l: vec3<f32>;
    var e: f32;
    if (p.w < 0.5) {
      l = normalize(p.xyz);
      e = c.w;
    } else {
      let to = p.xyz - x;
      let d2 = max(dot(to, to), 1e-8);
      let d = sqrt(d2);
      l = to / d;
      e = c.w / d2 * range_window(d, a.w);
      if (p.w > 2.5) { e *= in_frame(p.xyz, a.xyz, k.x, k.y, x); }
      else if (p.w > 1.5) { e *= spot_cone(dot(-l, a.xyz), k.x, k.y); }
    }
    let slot = i32(k.z + 0.5) - 1;
    if (slot >= 0 && e > 0.0) { e *= visible(slot, x, p.xyz); }
    s += c.rgb * (hg(g, dot(l, dir)) * e);
  }
  return s;
}

fn atlas_uv_wgpu(glUv: vec2<f32>, s: i32, froxel: vec4<f32>) -> vec2<f32> {
  let sf = f32(s);
  let ty = floor(sf / froxel.z);
  let tx = sf - ty * froxel.z;
  let halfTx = 0.5 / max(froxel.xy, vec2<f32>(1.0));
  let clamped = clamp(glUv, halfTx, vec2<f32>(1.0) - halfTx);
  let glAtlas = (vec2<f32>(tx, ty) + clamped) / froxel.zw;
  return gl_uv_to_wgpu(glAtlas);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let cols = max(i32(u.u_airFroxel.x + 0.5), 1);
  let rows = max(i32(u.u_airFroxel.y + 0.5), 1);
  let tilesX = max(i32(u.u_airFroxel.z + 0.5), 1);
  let slicesInt = max(i32(u.u_airGrid.y + 0.5), 1);

  let fc = gl_frag_coord(pos);
  let px = i32(floor(fc.x));
  let py = i32(floor(fc.y));
  let tileX = px / cols;
  let tileY = py / rows;
  let col = px - tileX * cols;
  let row = py - tileY * rows;
  let slice = tileY * tilesX + tileX;

  if (slice >= slicesInt) {
    return vec4<f32>(0.0);
  }

  let glUv = vec2<f32>((f32(col) + 0.5) / f32(cols), (f32(row) + 0.5) / f32(rows));
  let w = u.u_invViewProj * vec4<f32>(glUv * 2.0 - 1.0, 1.0, 1.0);
  let eye = u.u_eye.xyz;
  let dir = normalize(w.xyz / w.w - eye);

  let far = u.u_airMedium.w;
  let slices = u.u_airGrid.y;
  let near = u.u_airGrid.z;
  let lnRatio = log(max(far / max(near, 1e-3), 1.001));
  let z0 = select(near * exp(lnRatio * f32(slice) / slices), 0.0, slice == 0);
  let z1 = near * exp(lnRatio * f32(slice + 1) / slices);
  let jitter = clamp(u.u_pass.x, 0.0, 1.0);
  let zSample = z0 + jitter * (z1 - z0);
  let x = eye + dir * zSample;

  let localActive = (u.u_airMedium.x > 0.0 || u.u_airMedium.y > 0.0)
    && (u.u_airGrid.x > 0.0 || u.u_airVolume0Min.w > 0.0 || u.u_airVolume1Min.w > 0.0);
  let atmosActive = u.u_atmosRayleigh.w > 0.5;

  var sigmaTm = 0.0;
  var totalS = vec3<f32>(0.0);
  if (localActive) {
    let rho = density(x);
    let sigmaSm = u.u_airMedium.x * rho;
    sigmaTm = (u.u_airMedium.x + u.u_airMedium.y) * rho;
    if (sigmaSm > 0.0) { totalS = sigmaSm * source(x, dir); }
  }
  if (atmosActive) {
    let alt = max(x.y + u.u_atmosScale.z, 0.0);
    let Hr = max(u.u_atmosScale.x, 1.0);
    let Ha = max(u.u_atmosScale.y, 1.0);
    let sr = u.u_atmosRayleigh.xyz * exp(-alt / Hr);
    let sa = u.u_atmosAerosol.xyz * exp(-alt / Ha);
    let sunDir = normalize(u.u_atmosSun.xyz);
    let mu = dot(sunDir, dir);
    let pR = rayleigh_phase(mu);
    let pA = hg(u.u_atmosAerosol.w, mu);
    let sunE = u.u_atmosSunColor.rgb * u.u_atmosScale.w;
    let ambL = u.u_atmosSkyColor.rgb * (u.u_atmosSunColor.w * 0.85);
    totalS += sunE * (sr * pR + sa * pA) + (sr + sa) * ambL;
  }

  var cur = vec4<f32>(min(totalS * u_exposure(), vec3<f32>(60000.0)), sigmaTm);

  let histWeight = u.u_airTemporal.w;
  if (histWeight > 0.0) {
    let z1_0 = near * exp(lnRatio / slices);
    let zCenter = select(near * exp(lnRatio * (f32(slice) + 0.5) / slices), 0.5 * z1, slice == 0);
    let xCenter = eye + dir * zCenter;
    let prevClip = u.u_reproject * vec4<f32>(xCenter, 1.0);
    if (prevClip.w > 0.0) {
      let prevGlUv = prevClip.xy / prevClip.w * 0.5 + 0.5;
      let prevDist = length(xCenter - u.u_airTemporal.xyz);
      if (prevGlUv.x >= 0.0 && prevGlUv.y >= 0.0
          && prevGlUv.x <= 1.0 && prevGlUv.y <= 1.0
          && prevDist > 0.0 && prevDist <= far) {
        let prevSliceF = select(
          clamp(slices * log(max(prevDist, near) / near) / lnRatio - 0.5, 0.0, slices - 1.0),
          0.0,
          prevDist <= z1_0,
        );
        let sLo = i32(floor(prevSliceF));
        let sHi = min(sLo + 1, slicesInt - 1);
        let sFrac = prevSliceF - f32(sLo);
        let hLo = textureSampleLevel(t_src0, s_linear_clamp, atlas_uv_wgpu(prevGlUv, sLo, u.u_airFroxel), 0.0);
        let hHi = select(
          textureSampleLevel(t_src0, s_linear_clamp, atlas_uv_wgpu(prevGlUv, sHi, u.u_airFroxel), 0.0),
          hLo,
          sHi == sLo,
        );
        let hist = mix(hLo, hHi, sFrac);
        cur = mix(cur, hist, histWeight);
      }
    }
  }

  return cur;
}
