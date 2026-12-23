// Participating media & aerial perspective ray march (WGSL port of air.frag).
@group(1) @binding(0) var t_src2: texture_2d<f32>;
@group(1) @binding(1) var t_shadowMaps: texture_2d_array<f32>;
@group(1) @binding(2) var t_shadowCube0: texture_cube<f32>;
@group(1) @binding(3) var t_shadowCube1: texture_cube<f32>;
@group(1) @binding(4) var t_shadowCube2: texture_cube<f32>;
@group(1) @binding(5) var t_shadowCube3: texture_cube<f32>;

const PI: f32 = 3.14159265358979;
const MAX_LIGHTS: i32 = 8;
const NOTHING: f32 = 1.0e30;
const EARTH_RADIUS: f32 = 6371000.0;
const ATMOS_TOP: f32 = 6451000.0;
const SOLAR_LUX: f32 = 128000.0;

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

fn kasten_air_mass(sin_h: f32) -> f32 {
  let h_deg = clamp(degrees(asin(clamp(sin_h, -1.0, 1.0))), 0.0, 90.0);
  return 1.0 / (max(sin_h, 0.0) + 0.50572 * pow(h_deg + 6.07995, -1.6364));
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

fn render_sky_dome(eye: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
  let betaR = u.u_atmosRayleigh.xyz;
  let betaA = u.u_atmosAerosol.xyz;
  let gA = u.u_atmosAerosol.w;
  let Hr = max(u.u_atmosScale.x, 1.0);
  let Ha = max(u.u_atmosScale.y, 1.0);
  let eyeAlt = max(eye.y + u.u_atmosScale.z, 1.0);
  let sunDir = normalize(u.u_atmosSun.xyz);
  let skyNits = u.u_atmosSunColor.w;
  let skyCol = u.u_atmosSkyColor.rgb;

  let mu = dot(sunDir, dir);
  let pR = rayleigh_phase(mu);
  let pA = hg(gA, mu);
  let dy = max(dir.y, 0.008);
  let r0 = EARTH_RADIUS + eyeAlt;
  let b = r0 * dy;
  let c = r0 * r0 - ATMOS_TOP * ATMOS_TOP;
  let sMax = max(-b + sqrt(max(b * b - c, 0.0)), 1000.0);

  let mSun = kasten_air_mass(sunDir.y);
  let sunUp = smoothstep(-0.04, 0.025, sunDir.y);

  var inScatter = vec3<f32>(0.0);
  var T = vec3<f32>(1.0);
  var s0 = 0.0;
  for (var i: i32 = 1; i <= 16; i++) {
    let uf = f32(i) / 16.0;
    let s1 = sMax * uf * uf;
    let ds = s1 - s0;
    let sm = 0.5 * (s0 + s1);
    let r = sqrt(r0 * r0 + sm * sm + 2.0 * r0 * sm * dy);
    let alt = max(r - EARTH_RADIUS, 0.0);
    let rhoR = exp(-alt / Hr);
    let rhoA = exp(-alt / Ha);
    let sr = betaR * rhoR;
    let sa = betaA * rhoA;
    let sigmaT = sr + sa;

    let tauSun = (betaR * Hr * rhoR + betaA * Ha * rhoA) * mSun;
    let sunE = (SOLAR_LUX * sunUp) * exp(-tauSun);
    let multi = skyCol * (skyNits * 0.85);
    let S = sunE * (sr * pR + sa * pA) + sigmaT * multi;

    let through = exp(-sigmaT * ds);
    let gathered = select(vec3<f32>(ds), (1.0 - through) / max(sigmaT, vec3<f32>(1e-12)), sigmaT > vec3<f32>(1e-12));
    inScatter += T * S * gathered;
    T *= through;
    s0 = s1;
  }

  if (sunUp > 0.0 && dir.y > -0.02) {
    let disc = smoothstep(0.99945, 0.99985, mu);
    inScatter += T * u.u_atmosSunColor.rgb * (u.u_atmosScale.w * 2.5 * disc * sunUp);
  }
  return inScatter;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let dSize = vec2<i32>(textureDimensions(t_src2));
  let dTx = clamp(i32(floor(uv.x * f32(dSize.x))), 0, dSize.x - 1);
  let dTy = clamp(dSize.y - 1 - i32(floor((1.0 - uv.y) * f32(dSize.y))), 0, dSize.y - 1);
  let depth = textureLoad(t_src2, vec2<i32>(dTx, dTy), 0).r;
  let w = u.u_invViewProj * vec4<f32>(wgpu_uv_to_ndc(uv), depth * 2.0 - 1.0, 1.0);
  let hit = w.xyz / w.w;
  let eye = u.u_eye.xyz;
  let dir = normalize(hit - eye);
  let atmosActive = u.u_atmosRayleigh.w > 0.5;
  let expVal = u_exposure();

  if (atmosActive && depth >= 1.0) {
    let sky = render_sky_dome(eye, dir);
    return vec4<f32>(min(sky * expVal, vec3<f32>(60000.0)), 0.0);
  }

  let far = u.u_airMedium.w;
  let end = select(min(length(hit - eye), far), far, depth >= 1.0);
  let slices = u.u_airGrid.y;
  let near = u.u_airGrid.z;
  let lnRatio = log(max(far / max(near, 1e-3), 1.001));
  let fc = gl_frag_coord(pos);
  let jitter = fract(52.9829189 * fract(dot(fc, vec2<f32>(0.06711056, 0.00583715))));

  let betaR = u.u_atmosRayleigh.xyz;
  let betaA = u.u_atmosAerosol.xyz;
  let gA = u.u_atmosAerosol.w;
  let Hr = max(u.u_atmosScale.x, 1.0);
  let Ha = max(u.u_atmosScale.y, 1.0);
  let originY = u.u_atmosScale.z;
  let sunLux = u.u_atmosScale.w;
  let sunDir = select(vec3<f32>(0.0, 1.0, 0.0), normalize(u.u_atmosSun.xyz), atmosActive);
  let sunColor = u.u_atmosSunColor.rgb;
  let skyNits = u.u_atmosSunColor.w;
  let skyCol = u.u_atmosSkyColor.rgb;
  let mu = select(0.0, dot(sunDir, dir), atmosActive);
  let pR = select(0.0, rayleigh_phase(mu), atmosActive);
  let pA = select(0.0, hg(gA, mu), atmosActive);
  let localActive = (u.u_airMedium.x > 0.0 || u.u_airMedium.y > 0.0)
    && (u.u_airGrid.x > 0.0 || u.u_airVolume0Min.w > 0.0 || u.u_airVolume1Min.w > 0.0);

  var inScatter = vec3<f32>(0.0);
  var T = vec3<f32>(1.0);
  var T_media = 1.0;
  var t0 = 0.0;
  for (var k: i32 = 0; k <= 64; k++) {
    if (f32(k) > slices || t0 >= end) { break; }
    let t1 = select(min(near * exp(lnRatio * (f32(k) + jitter) / slices), end), end, f32(k) >= slices);
    let dt = t1 - t0;
    if (dt > 0.0) {
      let x = eye + dir * (0.5 * (t0 + t1));
      var sigmaSm = 0.0;
      var sigmaTm = 0.0;
      var localS = vec3<f32>(0.0);
      if (localActive) {
        let rho = density(x);
        sigmaSm = u.u_airMedium.x * rho;
        sigmaTm = (u.u_airMedium.x + u.u_airMedium.y) * rho;
        if (sigmaSm > 0.0) { localS = sigmaSm * source(x, dir); }
      }
      var sigmaT = vec3<f32>(sigmaTm);
      var totalS = localS;
      if (atmosActive) {
        let alt = max(x.y + originY, 0.0);
        let rhoR = exp(-alt / Hr);
        let rhoA = exp(-alt / Ha);
        let sr = betaR * rhoR;
        let sa = betaA * rhoA;
        sigmaT += sr + sa;
        let sunE = sunColor * sunLux;
        let ambL = skyCol * (skyNits * 0.85);
        totalS += sunE * (sr * pR + sa * pA) + (sr + sa) * ambL;
      }
      let through = exp(-sigmaT * dt);
      let gathered = select(vec3<f32>(dt), (1.0 - through) / max(sigmaT, vec3<f32>(1e-12)), sigmaT > vec3<f32>(1e-12));
      inScatter += T * totalS * gathered;
      T *= through;
      T_media *= exp(-sigmaTm * dt);
    }
    t0 = t1;
  }
  return vec4<f32>(inScatter * expVal, T_media);
}
