// Instanced particles (WGSL port of instanced.frag).
struct FsIn {
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_grain_id: f32,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let n = normalize(in.v_normal);
  let v = normalize(u.u_eye.xyz - in.v_world);
  let em = u_emissive();
  var out: FragOut;
  if (em < 0.0) {
    let l = normalize(u.u_lightDir.xyz);
    let h = normalize(l + v);
    let diffuse = max(dot(n, l), 0.0);
    let spec = select(0.0, pow(max(dot(n, h), 0.0), 24.0), diffuse > 0.0);
    let fill = 0.5 + 0.5 * n.y;
    let hash = fract(sin(in.v_grain_id * 12.9898 + 78.233) * 43758.5453);
    let shade = 0.86 + 0.28 * hash;
    let base = ud.u_color.rgb * shade;
    let lit = base * (u.u_lightColor.w * (0.55 + 0.45 * fill) + diffuse * u.u_lightColor.rgb)
      + spec * 0.14 * u.u_lightColor.rgb;
    out.o_color = vec4<f32>(lit, ud.u_color.a);
    out.o_emissive = vec4<f32>(0.0);
    out.o_surface = vec4<f32>(0.0);
    out.o_indirect = vec4<f32>(0.0);
    return out;
  }
  let core = 0.35 + 0.65 * pow(max(dot(n, v), 0.0), 1.5);
  let color = vec4<f32>(ud.u_color.rgb * core * em, 1.0);
  out.o_color = color;
  out.o_emissive = color;
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
