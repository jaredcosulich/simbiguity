// Octahedral billboard impostor vertex shader (WGSL port of impostor.vert).
struct VsIn {
  @location(0) a_position: vec3<f32>,
  @location(3) a_uv: vec2<f32>,
  @location(5) a_instPosScale: vec4<f32>,
  @location(6) a_instRot: vec4<f32>,
  @location(7) a_instTint: vec4<f32>,
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
  @location(1) v_normal: vec3<f32>,
  @location(2) v_uv: vec2<f32>,
  @location(4) v_tint: vec4<f32>,
  @location(5) v_instRot: vec4<f32>,
  @location(6) v_viewRadius: vec4<f32>,
};

fn qrot(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
  let t = 2.0 * cross(q.xyz, v);
  return v + q.w * t + cross(q.xyz, t);
}

fn qrot_inv(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
  let qv = -q.xyz;
  let t = 2.0 * cross(qv, v);
  return v + q.w * t + cross(qv, t);
}

fn oct_encode_yup(d: vec3<f32>) -> vec2<f32> {
  let p = vec3<f32>(d.x, d.z, d.y);
  let l1 = abs(p.x) + abs(p.y) + abs(p.z);
  if (l1 <= 1e-6) { return vec2<f32>(0.0); }
  var uv = p.xy / l1;
  if (p.z < 0.0) {
    let s = vec2<f32>(select(1.0, -1.0, uv.x < 0.0), select(1.0, -1.0, uv.y < 0.0));
    uv = (1.0 - abs(uv.yx)) * s;
  }
  return uv;
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
  let q = normalize(in.a_instRot);
  let center = in.a_instPosScale.xyz + qrot(q, vec3<f32>(0.0, u.u_impostor.w * in.a_instPosScale.w, 0.0));
  let r = in.a_instPosScale.w * max(u.u_impostor.y, 0.1);
  let to_eye = u.u_eye.xyz - center;
  let dist = max(length(to_eye), 1e-4);
  let view_dir = to_eye / dist;

  let up_hint = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(view_dir.y) > 0.98);
  let right = normalize(cross(up_hint, view_dir));
  let up = cross(view_dir, right);

  let world = center + (right * in.a_position.x + up * in.a_position.y) * r;
  let local_view = normalize(qrot_inv(q, view_dir));
  let oct = oct_encode_yup(local_view);
  let grid = max(u.u_impostor.x, 1.0);
  let cell = clamp(floor((oct * 0.5 + 0.5) * grid), vec2<f32>(0.0), vec2<f32>(grid - 1.0));

  var out: VsOut;
  out.v_world = world;
  out.v_normal = normalize(view_dir * 0.45 + vec3<f32>(0.0, 0.85, 0.0));
  out.v_uv = (cell + in.a_uv) / grid;
  out.v_tint = in.a_instTint;
  out.v_instRot = q;
  out.v_viewRadius = vec4<f32>(view_dir, r);
  out.pos = gl_clip_to_wgpu(u.u_viewProj * vec4<f32>(world, 1.0));
  return out;
}
