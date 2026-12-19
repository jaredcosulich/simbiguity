// Instanced offset vertex shader (WGSL port of instanced.vert).
struct VsIn {
  @location(0) a_position: vec3<f32>,
  @location(1) a_normal: vec3<f32>,
  @location(2) a_offset: vec3<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_grain_id: f32,
};

@vertex
fn vs_main(in: VsIn, @builtin(instance_index) iid: u32) -> VsOut {
  let world = in.a_position * u_scale() + in.a_offset;
  var out: VsOut;
  out.v_world = world;
  out.v_normal = in.a_normal;
  out.v_grain_id = f32(iid);
  out.pos = gl_clip_to_wgpu(u.u_viewProj * vec4<f32>(world, 1.0));
  return out;
}
