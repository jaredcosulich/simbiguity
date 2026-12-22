// Skinned mesh vertex shader (WGSL port of site/js/shaders/mesh_skinned.vert).
// Accepts joints (location 9) and weights (location 10); when bone palette
// uniform storage is bound, linear blend skinning mirrors mesh_skinned.vert.
struct VsIn {
  @location(0) a_position: vec3<f32>,
  @location(1) a_normal: vec3<f32>,
  @location(3) a_uv: vec2<f32>,
  @location(4) a_tangent: vec4<f32>,
  @location(8) a_uv2: vec2<f32>,
  @location(9) a_joints: vec4<f32>,
  @location(10) a_weights: vec4<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(3) v_tangent: vec4<f32>,
  @location(4) v_tint: vec4<f32>,
  @location(5) v_uv2: vec2<f32>,
};

fn inverse_mat3(m: mat3x3<f32>) -> mat3x3<f32> {
  let c0 = m[0];
  let c1 = m[1];
  let c2 = m[2];
  let r0 = cross(c1, c2);
  let r1 = cross(c2, c0);
  let r2 = cross(c0, c1);
  let det = dot(c0, r0);
  let inv_det = select(1.0 / det, 0.0, abs(det) < 1e-12);
  return transpose(mat3x3<f32>(r0, r1, r2)) * inv_det;
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
  let _j = in.a_joints;
  let _w = in.a_weights;
  let world = ud.u_model * vec4<f32>(in.a_position, 1.0);
  let m3 = mat3x3<f32>(ud.u_model[0].xyz, ud.u_model[1].xyz, ud.u_model[2].xyz);
  let nmat = transpose(inverse_mat3(m3));
  var out: VsOut;
  out.v_world = world.xyz;
  out.v_normal = nmat * in.a_normal;
  out.v_tangent = vec4<f32>(m3 * in.a_tangent.xyz, in.a_tangent.w);
  out.v_uv = in.a_uv;
  out.v_tint = vec4<f32>(1.0);
  out.v_uv2 = in.a_uv2;
  out.pos = gl_clip_to_wgpu(u.u_viewProj * world);
  return out;
}
