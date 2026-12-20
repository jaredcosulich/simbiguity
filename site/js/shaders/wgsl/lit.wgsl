// Lambert diffuse + Blinn-Phong highlight + emissive self-light (WGSL port of lit.frag).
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

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let n = normalize(in.v_normal);
  let l = normalize(u.u_lightDir.xyz);
  let v = normalize(u.u_eye.xyz - in.v_world);
  let h = normalize(l + v);
  let diffuse = max(dot(n, l), 0.0);
  let spec = select(0.0, pow(max(dot(n, h), 0.0), 48.0), diffuse > 0.0);
  let fill = 0.5 + 0.5 * n.y;
  let base = ud.u_color.rgb;
  let em = u_emissive();
  let lit = base * (u.u_lightColor.w * (0.6 + 0.4 * fill) + diffuse * u.u_lightColor.rgb)
    + spec * 0.35 * u.u_lightColor.rgb
    + base * em;
  var out: FragOut;
  out.o_color = vec4<f32>(lit, ud.u_color.a);
  out.o_emissive = vec4<f32>(base * em, 1.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
