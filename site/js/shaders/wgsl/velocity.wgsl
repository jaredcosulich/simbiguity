// Per-node moving-object velocity overlay (WGSL port of velocity.frag).
@group(1) @binding(2) var t_src2: texture_2d<f32>;

struct FsIn {
  @builtin(position) pos: vec4<f32>,
  @location(0) v_world: vec3<f32>,
};

fn linear_depth(d: f32) -> f32 {
  let z_ndc = d * 2.0 - 1.0;
  return max(u.u_cameraDof.w / (z_ndc + u.u_cameraDof.z), 0.01);
}

@fragment
fn fs_main(in: FsIn) -> @location(0) vec4<f32> {
  let uv = in.pos.xy * u.u_pass.zw;
  let sceneDepth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
  if (in.pos.z > sceneDepth + 2.5e-4) { discard; }

  let currClip = u.u_viewProj * vec4<f32>(in.v_world, 1.0);
  let prevClip = u.u_reproject * vec4<f32>(in.v_world, 1.0);
  // Cancel this frame's Halton sub-pixel jitter (WebGPU top-down UV flips Y).
  let jitterUv = vec2<f32>(u.u_cameraDof.x, -u.u_cameraDof.y) * u.u_pass.zw;
  let currUv = ndc_to_wgpu_uv(currClip.xy / currClip.w) - jitterUv;
  let prevUv = ndc_to_wgpu_uv(prevClip.xy / prevClip.w);
  let scale = select(1.0, u.u_cameraMotion.z, u.u_cameraMotion.z > 0.0);
  let vel = (currUv - prevUv) * scale;
  return vec4<f32>(vel, linear_depth(in.pos.z), 1.0);
}
