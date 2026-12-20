// Shadowed dust motes (WGSL port of motes.frag).
@group(1) @binding(1) var t_shadowMaps: texture_2d_array<f32>;
@group(1) @binding(2) var t_shadowCube0: texture_cube<f32>;
@group(1) @binding(3) var t_shadowCube1: texture_cube<f32>;
@group(1) @binding(4) var t_shadowCube2: texture_cube<f32>;
@group(1) @binding(5) var t_shadowCube3: texture_cube<f32>;

const PI: f32 = 3.14159265358979;
const MAX_LIGHTS: i32 = 8;
const NOTHING: f32 = 1.0e30;

struct FsIn {
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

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
  if (kind == 2) { return sample_shadow_cube(s, q - lp); }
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

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let toEye = normalize(u.u_eye.xyz - in.v_world);
  let dir = -toEye;
  let g = ud.u_color.a;
  var s = vec3<f32>(u_ambient() / (4.0 * PI));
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
      let to = p.xyz - in.v_world;
      let d2 = max(dot(to, to), 1e-8);
      let d = sqrt(d2);
      l = to / d;
      e = c.w / d2 * range_window(d, a.w);
      if (p.w > 2.5) { e *= in_frame(p.xyz, a.xyz, k.x, k.y, in.v_world); }
      else if (p.w > 1.5) { e *= spot_cone(dot(-l, a.xyz), k.x, k.y); }
    }
    let slot = i32(k.z + 0.5) - 1;
    if (slot >= 0 && e > 0.0) { e *= visible(slot, in.v_world, p.xyz); }
    s += c.rgb * (hg(g, dot(l, dir)) * e);
  }
  let edge = clamp(dot(normalize(in.v_normal), toEye), 0.0, 1.0);
  let light = ud.u_color.rgb * s * u_exposure() * edge * edge;
  var out: FragOut;
  out.o_color = vec4<f32>(light, 1.0);
  out.o_emissive = vec4<f32>(0.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
