// Octahedral billboard impostor fragment shader (WGSL port of impostor.frag).
@group(1) @binding(0) var t_albedo: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const MAX_LIGHTS: i32 = 8;

struct FsIn {
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(4) v_tint: vec4<f32>,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

fn srgb(c: vec3<f32>) -> vec3<f32> {
  let x = max(c, vec3<f32>(0.0));
  let lo = x * 12.92;
  let hi = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055;
  return mix(lo, hi, step(vec3<f32>(0.0031308), x));
}

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let tex = textureSample(t_albedo, s_linear_repeat, in.v_uv);
  if (tex.a < 0.45) { discard; }

  let n = normalize(in.v_normal);
  let albedo = tex.rgb * in.v_tint.rgb;
  var nits = albedo * (u_ambient() / PI);

  let lcCount = u_lightCount();
  for (var i: i32 = 0; i < MAX_LIGHTS; i++) {
    if (i >= lcCount) { break; }
    let p = u.u_lights[i * 4];
    let c = u.u_lights[i * 4 + 1];
    if (p.w < 0.5) {
      let l = normalize(p.xyz);
      let nl = clamp((dot(n, l) + 0.35) / 1.35, 0.0, 1.0);
      nits += albedo * c.rgb * (c.w * nl / PI);
    }
  }

  let light = nits * u_exposure();
  var out: FragOut;
  out.o_color = vec4<f32>(select(srgb(light), light, u_linearOut() > 0.5), 1.0);
  out.o_emissive = vec4<f32>(0.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
