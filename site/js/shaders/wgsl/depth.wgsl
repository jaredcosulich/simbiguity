// Shadow-map & thickness depth pass (WGSL port of depth.frag).
struct FsIn {
  @location(0) v_world: vec3<f32>,
};

struct FragOut {
  @location(0) o_depth: vec4<f32>,
  @location(1) o_unused: vec4<f32>,
};

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let d = select(
    -dot(in.v_world, u.u_shadowLight.xyz),
    length(in.v_world - u.u_shadowLight.xyz),
    u.u_shadowLight.w > 0.5,
  );
  var out: FragOut;
  out.o_depth = vec4<f32>(d, 0.0, 0.0, 1.0);
  out.o_unused = vec4<f32>(0.0);
  return out;
}
