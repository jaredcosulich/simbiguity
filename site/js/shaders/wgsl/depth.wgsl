// Shadow-map & thickness depth pass with alpha-cutout support (WGSL port of depth.frag).
@group(1) @binding(0) var t_albedo: texture_2d<f32>;

struct FsIn {
  @location(0) v_world: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
};

struct FragOut {
  @location(0) o_depth: vec4<f32>,
  @location(1) o_unused: vec4<f32>,
};

@fragment
fn fs_main(in: FsIn) -> FragOut {
  if (ud.u_foliage.x > 0.0) {
    let uv = in.v_uv * ud.u_uvScale.xy + ud.u_triplanar.xy;
    if (textureSample(t_albedo, s_linear_repeat, uv).a < ud.u_foliage.x) {
      discard;
    }
  }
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
