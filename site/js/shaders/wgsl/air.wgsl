// Participating media froxel lookup & curved sky dome (WGSL port of air.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const EARTH_RADIUS: f32 = 6371000.0;
const ATMOS_TOP: f32 = 6451000.0;
const SOLAR_LUX: f32 = 128000.0;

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
  let wgpuUv = pos.xy * u.u_pass.zw;
  let glUv = vec2<f32>(wgpuUv.x, 1.0 - wgpuUv.y);
  let dSize = vec2<i32>(textureDimensions(t_src2));
  let dTx = clamp(i32(floor(wgpuUv.x * f32(dSize.x))), 0, dSize.x - 1);
  let dTy = clamp(dSize.y - 1 - i32(floor((1.0 - wgpuUv.y) * f32(dSize.y))), 0, dSize.y - 1);
  let depth = textureLoad(t_src2, vec2<i32>(dTx, dTy), 0).r;
  let w = u.u_invViewProj * vec4<f32>(wgpu_uv_to_ndc(wgpuUv), depth * 2.0 - 1.0, 1.0);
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
  if (end <= 0.0) {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
  }

  let slices = max(u.u_airGrid.y, 1.0);
  let slicesInt = max(i32(slices + 0.5), 1);
  let near = max(u.u_airGrid.z, 1e-3);
  let lnRatio = log(max(far / near, 1.001));
  let z1_0 = near * exp(lnRatio / slices);

  if (end <= z1_0) {
    let f = clamp(end / max(z1_0, 1e-6), 0.0, 1.0);
    let hi = textureSampleLevel(t_src0, s_linear_clamp, atlas_uv_wgpu(glUv, 0, u.u_airFroxel), 0.0);
    return mix(vec4<f32>(0.0, 0.0, 0.0, 1.0), hi, f);
  }

  let kf = clamp(slices * log(max(end, near) / near) / lnRatio, 1.0, slices);
  let idx = kf - 1.0;
  let s0 = clamp(i32(floor(idx)), 0, slicesInt - 1);
  let s1 = min(s0 + 1, slicesInt - 1);
  let a = textureSampleLevel(t_src0, s_linear_clamp, atlas_uv_wgpu(glUv, s0, u.u_airFroxel), 0.0);
  if (s0 == s1) {
    return a;
  }
  let b = textureSampleLevel(t_src0, s_linear_clamp, atlas_uv_wgpu(glUv, s1, u.u_airFroxel), 0.0);
  let zLo = near * exp(lnRatio * f32(s0 + 1) / slices);
  let zHi = near * exp(lnRatio * f32(s1 + 1) / slices);
  let f = clamp((end - zLo) / max(zHi - zLo, 1e-6), 0.0, 1.0);
  return mix(a, b, f);
}
