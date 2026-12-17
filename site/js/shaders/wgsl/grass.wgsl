// Physically exposed wind-bent grass fragment shader (WGSL port of grass.frag).
const PI: f32 = 3.14159265358979;
const MAX_LIGHTS: i32 = 8;

struct FsIn {
  @builtin(front_facing) front_facing: bool,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(3) v_tangent: vec4<f32>,
  @location(4) v_tint: vec4<f32>,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

fn srgb(c: vec3<f32>) -> vec3<f32> {
  let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
  return mix(12.92 * x, 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055, step(vec3<f32>(0.0031308), x));
}

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let color = u.u_color.rgb * in.v_tint.rgb;
  var n = normalize(in.v_normal);
  if (!in.front_facing) { n = -n; }
  let v = normalize(u.u_eye.xyz - in.v_world);

  var nits = color * (u_ambient() / PI);
  let td = clamp(u_transmissionDiffuse(), 0.0, 1.0);

  let lcCount = u_lightCount();
  for (var i: i32 = 0; i < MAX_LIGHTS; i++) {
    if (i >= lcCount) { break; }
    let p = u.u_lights[i * 4];
    let c = u.u_lights[i * 4 + 1];
    var l: vec3<f32>;
    var eBack: f32;
    if (p.w < 0.5) {
      l = normalize(p.xyz);
      eBack = c.w;
    } else {
      let toLight = p.xyz - in.v_world;
      let d2 = max(dot(toLight, toLight), 1e-8);
      l = toLight * inverseSqrt(d2);
      eBack = c.w / d2;
    }
    let nl = dot(n, l);
    let front = max(nl, 0.0);
    let back = max(-nl, 0.0) * td;
    let h = normalize(l + v);
    let spec = pow(max(dot(n, h), 0.0), 18.0) * 0.06 * front;
    nits += (color * ((front + back) / PI) + vec3<f32>(spec)) * eBack * c.rgb;
  }

  let light = nits * u_exposure();
  var out: FragOut;
  out.o_color = vec4<f32>(select(srgb(light), light, u_linearOut() > 0.5), u.u_color.a);
  out.o_emissive = vec4<f32>(0.0, 0.0, 0.0, 1.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
