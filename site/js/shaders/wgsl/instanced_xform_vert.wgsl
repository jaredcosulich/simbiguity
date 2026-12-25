// Full-transform instanced PBR vertex shader (WGSL port of instanced_xform.vert).
struct VsIn {
  @location(0) a_position: vec3<f32>,
  @location(1) a_normal: vec3<f32>,
  @location(3) a_uv: vec2<f32>,
  @location(4) a_tangent: vec4<f32>,
  @location(5) a_instPosScale: vec4<f32>,
  @location(6) a_instRot: vec4<f32>,
  @location(7) a_instTint: vec4<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(3) v_tangent: vec4<f32>,
  @location(4) v_tint: vec4<f32>,
  @location(5) v_uv2: vec2<f32>,
  @location(6) v_wear: vec4<f32>,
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
  out.v_normal = normalize(qrot(q, in.a_normal));
  out.v_tangent = vec4<f32>(normalize(qrot(q, in.a_tangent.xyz)), in.a_tangent.w);
  out.v_uv = in.a_uv;
  out.v_tint = in.a_instTint;
  out.v_uv2 = vec2<f32>(-1.0);
  out.v_wear = vec4<f32>(0.0);
  out.pos = gl_clip_to_wgpu(u.u_viewProj * vec4<f32>(world, 1.0));
  return out;
}
