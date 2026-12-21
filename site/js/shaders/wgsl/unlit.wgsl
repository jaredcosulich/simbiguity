// Flat colour, no lighting (WGSL port of unlit.frag).
struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

@fragment
fn fs_main() -> FragOut {
  var out: FragOut;
  out.o_color = ud.u_color;
  out.o_emissive = vec4<f32>(0.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
