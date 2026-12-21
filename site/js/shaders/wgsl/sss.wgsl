// Separable screen-space subsurface scattering pass (WGSL port of sss.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(3) var t_src3: texture_2d<f32>;
@group(1) @binding(4) var t_src4: texture_2d<f32>;
@group(1) @binding(10) var t_rtDiffuse: texture_2d<f32>;
@group(1) @binding(11) var t_rtSpec: texture_2d<f32>;

const TAPS: i32 = 12;
const OFFSETS = array<f32, 12>(
  0.08, 0.20, 0.36, 0.56, 0.80, 1.10, 1.46, 1.90, 2.42, 3.04, 3.80, 4.75,
);
const WIDTHS = array<f32, 12>(
  0.10, 0.14, 0.18, 0.22, 0.27, 0.33, 0.40, 0.48, 0.57, 0.69, 0.85, 1.05,
);
const CENTER_W: f32 = 0.08;

fn srgb_ch(c_in: f32) -> f32 {
  let c = clamp(c_in, 0.0, 1.0);
  return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, c * 12.92, c <= 0.0031308);
}

fn srgb(c: vec3<f32>) -> vec3<f32> {
  return vec3<f32>(srgb_ch(c.r), srgb_ch(c.g), srgb_ch(c.b));
}

fn burley_1d(r: f32, d: vec3<f32>) -> vec3<f32> {
  let invD = 1.0 / d;
  return (exp(-r * invD) + exp(-r * invD / 3.0)) / (8.0 * d);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let center = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0);
  let combine = ud.u_subsurface.y > 0.5;
  if (center.a < 0.5) {
    if (!combine) { return vec4<f32>(0.0); }
    let base = textureSampleLevel(t_src3, s_linear_clamp, uv, 0.0);
    if (u.u_meta1.w > 1.5 && ud.u_bakedParams.x <= 0.5) {
      let diffFactor = textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0).rgb;
      let specFactor = textureSampleLevel(t_src4, s_linear_clamp, uv, 0.0).rgb;
      let rtDiff = textureSampleLevel(t_rtDiffuse, s_linear_clamp, uv, 0.0).rgb;
      let rtSpec = textureSampleLevel(t_rtSpec, s_linear_clamp, uv, 0.0).rgb;
      let expVal = u_exposure();
      return vec4<f32>(base.rgb + diffFactor * (rtDiff * expVal) + specFactor * (rtSpec * expVal), base.a);
    }
    return base;
  }

  let profile = textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0);
  let d = max(profile.rgb, vec3<f32>(1e-5));
  let centerDist = max(profile.a, 0.05);
  let dMax = max(d.r, max(d.g, d.b));
  let pxPerMetre = ud.u_subsurface.x / centerDist;
  let maxSpanPx = min(4.75 * dMax * pxPerMetre, 24.0);
  let pxScale = maxSpanPx / max(4.75 * dMax, 1e-6);
  let depthLimit = max(0.05, 0.08 * centerDist);

  let wCenter = burley_1d(0.0, d) * (CENTER_W * dMax);
  var sum = center.rgb * wCenter;
  var wSum = wCenter;

  for (var i: i32 = 0; i < TAPS; i++) {
    let rWorld = OFFSETS[i] * dMax;
    let dr = WIDTHS[i] * dMax;
    let w = burley_1d(rWorld, d) * dr;
    let px = rWorld * pxScale;
    let stepUv = u.u_pass.xy * px * u.u_pass.zw;

    let uvPos = clamp(uv + stepUv, vec2<f32>(0.0), vec2<f32>(1.0));
    let tapPos = textureSampleLevel(t_src0, s_linear_clamp, uvPos, 0.0);
    let distPos = textureSampleLevel(t_src1, s_linear_clamp, uvPos, 0.0).a;
    let validPos = select(0.0, 1.0, tapPos.a > 0.5 && abs(distPos - centerDist) < depthLimit);
    sum += mix(center.rgb, tapPos.rgb, validPos) * w;

    let uvNeg = clamp(uv - stepUv, vec2<f32>(0.0), vec2<f32>(1.0));
    let tapNeg = textureSampleLevel(t_src0, s_linear_clamp, uvNeg, 0.0);
    let distNeg = textureSampleLevel(t_src1, s_linear_clamp, uvNeg, 0.0).a;
    let validNeg = select(0.0, 1.0, tapNeg.a > 0.5 && abs(distNeg - centerDist) < depthLimit);
    sum += mix(center.rgb, tapNeg.rgb, validNeg) * w;

    wSum += 2.0 * w;
  }

  let blurred = sum / max(wSum, vec3<f32>(1e-6));
  if (combine) {
    let sharp = textureSampleLevel(t_src3, s_linear_clamp, uv, 0.0);
    var outRgb = sharp.rgb + blurred;
    if (ud.u_subsurface.z < 0.5) { outRgb = srgb(outRgb); }
    return vec4<f32>(outRgb, sharp.a);
  }
  return vec4<f32>(blurred, 1.0);
}
