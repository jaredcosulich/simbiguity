// Bloom downsample pass (WGSL port of bloom_down.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;

fn tap(uv: vec2<f32>) -> vec3<f32> {
  return textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb * u.u_pass.x
    + textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0).rgb * u.u_pass.y;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let t = 1.0 / vec2<f32>(textureDimensions(t_src0));
  let s = 4.0 * tap(uv)
    + tap(uv + vec2<f32>(-t.x, -t.y))
    + tap(uv + vec2<f32>(t.x, -t.y))
    + tap(uv + vec2<f32>(-t.x, t.y))
    + tap(uv + vec2<f32>(t.x, t.y));
  return vec4<f32>(s / 8.0, 1.0);
}
