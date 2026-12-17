// Screen-space transmission for glass, water and crystals (WGSL port of transmission.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;
@group(1) @binding(3) var t_src3: texture_2d<f32>;
@group(1) @binding(4) var t_src4: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const MIN_ROUGHNESS: f32 = 0.045;
const FRAUNHOFER_D_INV2: f32 = 2.87956455;
const MAX_LIGHTS: i32 = 8;

struct FsIn {
  @builtin(position) pos: vec4<f32>,
  @builtin(front_facing) front_facing: bool,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(3) v_tangent: vec4<f32>,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

struct RefractRes {
  uv: vec2<f32>,
  tir: bool,
};

fn ggx_d(nh: f32, a: f32) -> f32 {
  let a2 = a * a;
  let d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / (PI * d * d);
}

fn visibility(nv: f32, nl: f32, a: f32) -> f32 {
  let a2 = a * a;
  let gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  let gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / max(gv + gl, 1e-6);
}

fn fresnel_dielectric_exact(cos_i: f32, eta_i: f32, eta_t: f32) -> f32 {
  let ci = clamp(abs(cos_i), 0.0, 1.0);
  let sin_i = sqrt(max(1.0 - ci * ci, 0.0));
  let sin_t = (eta_i / eta_t) * sin_i;
  if (sin_t >= 1.0) { return 1.0; }
  let ct = sqrt(max(1.0 - sin_t * sin_t, 0.0));
  let r_par = (eta_t * ci - eta_i * ct) / max(eta_t * ci + eta_i * ct, 1e-6);
  let r_perp = (eta_i * ci - eta_t * ct) / max(eta_i * ci + eta_t * ct, 1e-6);
  return 0.5 * (r_par * r_par + r_perp * r_perp);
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

fn srgb(c_in: vec3<f32>) -> vec3<f32> {
  let c = clamp(c_in, vec3<f32>(0.0), vec3<f32>(1.0));
  return mix(c * 12.92, 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, step(vec3<f32>(0.0031308), c));
}

fn srgb_to_linear(c_in: vec3<f32>) -> vec3<f32> {
  let c = clamp(c_in, vec3<f32>(0.0), vec3<f32>(1.0));
  return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3<f32>(2.4)), step(vec3<f32>(0.04045), c));
}

fn dispersed_ior(ior_d: f32, b_um2: f32, lam_um: f32) -> f32 {
  if (b_um2 <= 0.0) { return ior_d; }
  return max(1.0, ior_d + b_um2 * (1.0 / (lam_um * lam_um) - FRAUNHOFER_D_INV2));
}

fn sample_mip(uv: vec2<f32>, lod: f32) -> vec3<f32> {
  let c = clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998));
  if (lod <= 1.0) {
    return mix(textureSampleLevel(t_src0, s_linear_clamp, c, 0.0).rgb, textureSampleLevel(t_src1, s_linear_clamp, c, 0.0).rgb, lod);
  }
  if (lod <= 2.0) {
    return mix(textureSampleLevel(t_src1, s_linear_clamp, c, 0.0).rgb, textureSampleLevel(t_src2, s_linear_clamp, c, 0.0).rgb, lod - 1.0);
  }
  return mix(textureSampleLevel(t_src2, s_linear_clamp, c, 0.0).rgb, textureSampleLevel(t_src4, s_linear_clamp, c, 0.0).rgb, clamp(lod - 2.0, 0.0, 1.0));
}

fn sample_blurred_bg(uv: vec2<f32>, rough: f32) -> vec3<f32> {
  let lod = clamp(rough * 4.5, 0.0, 3.0);
  let acc = sample_mip(uv, lod);
  return select(srgb_to_linear(acc), acc, u_linearOut() > 0.5);
}

fn refracted_uv(v_world: vec3<f32>, n: vec3<f32>, v: vec3<f32>, ei: f32, et: f32, dist: f32, fallbackUv: vec2<f32>) -> RefractRes {
  let t = refract(-v, n, ei / et);
  if (dot(t, t) < 0.0001) {
    return RefractRes(fallbackUv, true);
  }
  let p = v_world + t * dist;
  let clip = u.u_viewProj * vec4<f32>(p, 1.0);
  if (clip.w <= 1e-4) { return RefractRes(fallbackUv, false); }
  return RefractRes(ndc_to_wgpu_uv(clip.xy / clip.w), false);
}

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let entering = in.front_facing;
  var n = normalize(in.v_normal);
  if (!entering) { n = -n; }
  let v = normalize(u.u_eye.xyz - in.v_world);
  let nv = clamp(dot(n, v), 0.0, 1.0);

  let rawRough = clamp(u.u_surface.x, 0.0, 1.0);
  let r = clamp(rawRough, MIN_ROUGHNESS, 1.0);
  let a = r * r;
  let transmission = clamp(u.u_surface.z, 0.0, 1.0);
  let ior = max(u.u_surface.w, 1.0);
  let dispersion = max(u.u_attenuation.w, 0.0);

  let eta_i = select(ior, 1.0, entering);
  let eta_t = select(1.0, ior, entering);
  var F = fresnel_dielectric_exact(nv, eta_i, eta_t);

  let screenUv = in.pos.xy * u.u_pass.zw;
  let frontDist = length(in.v_world - u.u_eye.xyz);
  let backDist = textureSampleLevel(t_src3, s_linear_clamp, screenUv, 0.0).r;
  let thickness = select(frontDist, select(0.0, backDist - frontDist, backDist > frontDist), entering);

  let refrDist = select(0.9, max(thickness, 0.08), entering);
  var bgLinear: vec3<f32>;
  var anyTir = false;
  if (dispersion > 0.0001) {
    let nR = dispersed_ior(ior, dispersion, 0.65);
    let nG = dispersed_ior(ior, dispersion, 0.55);
    let nB = dispersed_ior(ior, dispersion, 0.45);
    let rR = refracted_uv(in.v_world, n, v, select(nR, 1.0, entering), select(1.0, nR, entering), refrDist, screenUv);
    let rG = refracted_uv(in.v_world, n, v, select(nG, 1.0, entering), select(1.0, nG, entering), refrDist, screenUv);
    let rB = refracted_uv(in.v_world, n, v, select(nB, 1.0, entering), select(1.0, nB, entering), refrDist, screenUv);
    anyTir = rR.tir && rG.tir && rB.tir;
    bgLinear = vec3<f32>(
      sample_blurred_bg(rR.uv, rawRough).r,
      sample_blurred_bg(rG.uv, rawRough).g,
      sample_blurred_bg(rB.uv, rawRough).b,
    );
  } else {
    let rr = refracted_uv(in.v_world, n, v, eta_i, eta_t, refrDist, screenUv);
    anyTir = rr.tir;
    bgLinear = sample_blurred_bg(rr.uv, rawRough);
  }
  if (anyTir) { F = 1.0; }

  let transmittance = exp(-max(u.u_attenuation.xyz, vec3<f32>(0.0)) * thickness);
  var specNits = vec3<f32>(0.0);
  let lcCount = u_lightCount();
  for (var i: i32 = 0; i < MAX_LIGHTS; i++) {
    if (i >= lcCount) { break; }
    let p = u.u_lights[i * 4];
    let c = u.u_lights[i * 4 + 1];
    let s = u.u_lights[i * 4 + 2];
    let k = u.u_lights[i * 4 + 3];
    var l: vec3<f32>;
    var e: f32;
    if (p.w < 0.5) {
      l = normalize(p.xyz);
      e = c.w * max(dot(n, l), 0.0);
    } else {
      let toLight = p.xyz - in.v_world;
      let d2 = max(dot(toLight, toLight), 1e-8);
      let d = sqrt(d2);
      l = toLight / d;
      e = c.w * max(dot(n, l), 0.0) / d2 * range_window(d, s.w);
      if (p.w > 1.5 && p.w <= 2.5) { e *= spot_cone(dot(-l, s.xyz), k.x, k.y); }
    }
    let nl = dot(n, l);
    if (nl > 0.0 && e > 0.0) {
      let h = normalize(v + l);
      let nh = clamp(dot(n, h), 0.0, 1.0);
      let vh = clamp(dot(v, h), 0.0, 1.0);
      let fl = fresnel_dielectric_exact(vh, eta_i, eta_t);
      let dv = ggx_d(nh, a) * visibility(nv, nl, a);
      specNits += vec3<f32>(dv * fl) * e * c.rgb;
    }
  }

  let expVal = u_exposure();
  let ambVal = u_ambient();
  let linOut = u_linearOut();
  var envRefl: vec3<f32>;
  if (!entering) {
    let reflDir = reflect(-v, n);
    let rClip = u.u_viewProj * vec4<f32>(in.v_world + reflDir * 1.2, 1.0);
    let rUv = select(screenUv, ndc_to_wgpu_uv(rClip.xy / rClip.w), rClip.w > 1e-4);
    let onScreen = rUv.x >= 0.0 && rUv.y >= 0.0 && rUv.x <= 1.0 && rUv.y <= 1.0;
    let underTint = vec3<f32>(0.04, 0.14, 0.19) * max(ambVal, 12.0) / PI * expVal;
    var rSample = textureSampleLevel(t_src0, s_linear_clamp, clamp(rUv, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb;
    if (linOut <= 0.5) { rSample = srgb_to_linear(rSample); }
    envRefl = select(underTint, mix(underTint, rSample * transmittance, 0.85), onScreen);
  } else {
    envRefl = vec3<f32>(ambVal / PI * expVal);
  }

  let transmitted = bgLinear * transmittance * u.u_color.rgb * (1.0 - F);
  let reflected = specNits * expVal + envRefl * F;
  let glow = u.u_color.rgb * u_emissive();
  let opaqueDiffuse = (1.0 - F) * u.u_color.rgb * (ambVal / PI * expVal);
  let light = mix(opaqueDiffuse + reflected, transmitted + reflected, transmission) + glow;

  var out: FragOut;
  out.o_color = vec4<f32>(select(srgb(light), light, linOut > 0.5), 1.0);
  out.o_emissive = vec4<f32>(glow, 1.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
