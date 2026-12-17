// Bloom upsample + tent filter pass (WGSL port of bloom_up.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;

fn tent(uv: vec2<f32>) -> vec3<f32> {
  let t = 1.0 / vec2<f32>(textureDimensions(t_src1));
  var s = vec3<f32>(0.0);
  for (var j: i32 = -1; j <= 1; j++) {
    for (var i: i32 = -1; i <= 1; i++) {
      let w = select(1.0, 2.0, i == 0) * select(1.0, 2.0, j == 0);
      s += w * textureSampleLevel(t_src1, s_linear_clamp, uv + vec2<f32>(f32(i), f32(j)) * t, 0.0).rgb;
    }
  }
  return s / 16.0;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let high = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
  return vec4<f32>(high * (1.0 - u.u_pass.x) + tent(uv) * u.u_pass.x, 1.0);
}
