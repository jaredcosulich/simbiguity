// Instanced shadow-map pass vertex shader (WGSL port of instanced_depth.vert).
struct VsIn {
  @location(0) a_position: vec3<f32>,
  @location(3) a_uv: vec2<f32>,
  @location(5) a_instPosScale: vec4<f32>,
  @location(6) a_instRot: vec4<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
};

fn qrot(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
  let t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
  let q = normalize(in.a_instRot);
  let world = qrot(q, in.a_position * in.a_instPosScale.w) + in.a_instPosScale.xyz;
  var out: VsOut;
  out.v_world = world;
  out.v_uv = in.a_uv;
  out.pos = gl_clip_to_wgpu(u.u_viewProj * vec4<f32>(world, 1.0));
  return out;
}
