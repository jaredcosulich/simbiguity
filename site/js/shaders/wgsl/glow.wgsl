// Additive view-facing halo (WGSL port of glow.frag).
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
  let v = normalize(u.u_eye.xyz - in.v_world);
  let facing = max(dot(n, v), 0.0);
  let halo = pow(facing, 3.0) * u_emissive();
  var out: FragOut;
  out.o_color = vec4<f32>(ud.u_color.rgb * halo, halo);
  out.o_emissive = vec4<f32>(ud.u_color.rgb * halo, 1.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
