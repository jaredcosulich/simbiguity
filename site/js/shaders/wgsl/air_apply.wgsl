// Air & aerial perspective composite pass (WGSL port of air_apply.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;

fn tent(uv: vec2<f32>) -> vec4<f32> {
  let t = 1.0 / vec2<f32>(textureDimensions(t_src1));
  var s = vec4<f32>(0.0);
  for (var j: i32 = -1; j <= 1; j++) {
    for (var i: i32 = -1; i <= 1; i++) {
      let w = select(1.0, 2.0, i == 0) * select(1.0, 2.0, j == 0);
      s += w * textureSampleLevel(t_src1, s_linear_clamp, uv + vec2<f32>(f32(i), f32(j)) * t, 0.0);
    }
  }
  return s / 16.0;
}

fn optical_length(y0: f32, y1: f32, d: f32, H_in: f32) -> f32 {
  let H = max(H_in, 1.0);
  let a0 = max(y0, 0.0);
  let a1 = max(y1, 0.0);
  let da = (a1 - a0) / H;
  if (abs(da) < 1e-4) { return d * exp(-0.5 * (a0 + a1) / H); }
  return d * (exp(-a0 / H) - exp(-a1 / H)) / da;
}

fn tent_surface(uv: vec2<f32>) -> vec4<f32> {
  let t = 1.0 / vec2<f32>(textureDimensions(t_src1));
  var s = vec4<f32>(0.0);
  var wsum = 0.0;
  for (var j: i32 = -1; j <= 1; j++) {
    for (var i: i32 = -1; i <= 1; i++) {
      let w = select(1.0, 2.0, i == 0) * select(1.0, 2.0, j == 0);
      let tap = textureSampleLevel(t_src1, s_linear_clamp, uv + vec2<f32>(f32(i), f32(j)) * t, 0.0);
      if (tap.a > 0.001) {
        s += w * tap;
        wsum += w;
      }
    }
  }
  return select(textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0), s / wsum, wsum > 0.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let scene = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
  if (u.u_atmosRayleigh.w > 0.5) {
    let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
    if (depth >= 1.0) {
      let skySample = textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0);
      return vec4<f32>(skySample.rgb, 1.0);
    }
    let air = tent_surface(uv);
    let w = u.u_invViewProj * vec4<f32>(wgpu_uv_to_ndc(uv), depth * 2.0 - 1.0, 1.0);
    let hit = w.xyz / w.w;
    let d = length(hit - u.u_eye.xyz);
    let y0 = u.u_eye.y + u.u_atmosScale.z;
    let y1 = hit.y + u.u_atmosScale.z;
    let lr = optical_length(y0, y1, d, u.u_atmosScale.x);
    let la = optical_length(y0, y1, d, u.u_atmosScale.y);
    let T_atmos = exp(-(u.u_atmosRayleigh.xyz * lr + u.u_atmosAerosol.xyz * la));
    return vec4<f32>(scene * (air.a * T_atmos) + air.rgb, 1.0);
  }
  let air = tent(uv);
  return vec4<f32>(scene * air.a + air.rgb, 1.0);
}
