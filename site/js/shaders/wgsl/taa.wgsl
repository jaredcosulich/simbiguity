// Temporal anti-aliasing resolve pass (WGSL port of taa.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;
@group(1) @binding(3) var t_src3: texture_2d<f32>;

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let srcTexel = 1.0 / vec2<f32>(textureDimensions(t_src0));
  let current = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;

  var lo = current;
  var hi = current;
  for (var j: i32 = -1; j <= 1; j++) {
    for (var i: i32 = -1; i <= 1; i++) {
      let c = textureSampleLevel(t_src0, s_linear_clamp, uv + vec2<f32>(f32(i), f32(j)) * srcTexel, 0.0).rgb;
      lo = min(lo, c);
      hi = max(hi, c);
    }
  }

  var prevUv: vec2<f32>;
  var blend = u.u_pass.x;
  if (u.u_pass.y > 0.5) {
    let vel = textureSampleLevel(t_src3, s_linear_clamp, uv, 0.0).rg;
    prevUv = uv - vel;
    if (length(vel) > 0.015) { blend = max(blend, 0.5); }
  } else {
    let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
    let clip = vec4<f32>(wgpu_uv_to_ndc(uv), depth * 2.0 - 1.0, 1.0);
    let prev = u.u_reproject * clip;
    prevUv = ndc_to_wgpu_uv(prev.xy / prev.w);
  }

  if (prevUv.x < 0.0 || prevUv.y < 0.0 || prevUv.x > 1.0 || prevUv.y > 1.0) {
    blend = 1.0;
  }

  let history = clamp(textureSampleLevel(t_src1, s_linear_clamp, prevUv, 0.0).rgb, lo, hi);
  let lH = dot(max(history, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722));
  let lC = dot(max(current, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722));
  let lDiff = abs(lC - lH) / max(max(lH, lC), 0.02);
  let effBlend = select(blend, blend * mix(1.0, 0.25, lDiff * lDiff), blend < 0.99);
  let wH = (1.0 - effBlend) / (1.0 + lH);
  let wC = effBlend / (1.0 + lC);
  return vec4<f32>((history * wH + current * wC) / max(wH + wC, 1e-6), 1.0);
}
