// Full-resolution cloud composite & sky dome (WGSL port of cloud_apply.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;

const PI: f32 = 3.14159265358979;

fn upsample_clouds_bilateral(uv: vec2<f32>, centerDepth: f32) -> vec4<f32> {
  let t = 1.0 / vec2<f32>(textureDimensions(t_src1));
  let centerSky = centerDepth >= 0.9999;
  var minD = centerDepth;
  var maxD = centerDepth;
  for (var j: i32 = -1; j <= 1; j++) {
    for (var i: i32 = -1; i <= 1; i++) {
      let tapUv = clamp(uv + vec2<f32>(f32(i), f32(j)) * t, vec2<f32>(0.0), vec2<f32>(1.0));
      let d = textureSampleLevel(t_src2, s_nearest_clamp, tapUv, 0.0).r;
      minD = min(minD, d);
      maxD = max(maxD, d);
    }
  }
  if ((centerSky && minD >= 0.9999) || (!centerSky && maxD < 0.9999 && (maxD - minD) < 0.002)) {
    return textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0);
  }
  var accum = vec4<f32>(0.0);
  var wSum = 0.0;
  for (var j: i32 = -1; j <= 1; j++) {
    for (var i: i32 = -1; i <= 1; i++) {
      let tapUv = clamp(uv + vec2<f32>(f32(i), f32(j)) * t, vec2<f32>(0.0), vec2<f32>(1.0));
      let wSpatial = select(1.0, 2.5, i == 0) * select(1.0, 2.5, j == 0);
      let tapDepth = textureSampleLevel(t_src2, s_nearest_clamp, tapUv, 0.0).r;
      var wDepth: f32;
      if (centerSky) {
        wDepth = select(0.015, 1.0, tapDepth >= 0.9999);
      } else {
        wDepth = select(exp(-abs(tapDepth - centerDepth) * 90.0), 0.04, tapDepth >= 0.9999);
      }
      let w = wSpatial * wDepth;
      accum += w * textureSampleLevel(t_src1, s_linear_clamp, tapUv, 0.0);
      wSum += w;
    }
  }
  return select(textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0), accum / wSum, wSum > 1e-5);
}

fn sky_background(dir: vec3<f32>) -> vec3<f32> {
  let sunDir = normalize(u.u_cloudSun.xyz);
  let sunLux = u.u_cloudSun.w;
  let sunCol = u.u_cloudLight.rgb;
  let skyNits = u.u_cloudLight.w;
  let zenithCol = u.u_cloudSky.rgb;
  let cover = clamp(u.u_cloudLayer.z, 0.0, 1.0);

  let up = clamp(dir.y, 0.0, 1.0);
  let horizonMix = pow(1.0 - up, 3.2);
  let lowSun = smoothstep(0.30, -0.03, sunDir.y);
  let clearHorizon = mix(vec3<f32>(0.58, 0.78, 0.98), sunCol * vec3<f32>(1.38, 0.68, 0.34), lowSun * 0.86);
  let zenithTint = mix(zenithCol * 0.68, vec3<f32>(0.10, 0.15, 0.30), lowSun * 0.52);
  let clearSky = mix(zenithTint, clearHorizon, horizonMix);

  let overcastSky = mix(vec3<f32>(0.58, 0.62, 0.68), vec3<f32>(0.78, 0.82, 0.86), horizonMix);
  let skyOvercast = select(smoothstep(0.76, 1.0, cover) * 0.88, 0.0, u.u_cloudCoverage.z > 0.0 && u.u_cloudCoverage.w > 0.0);
  var sky = mix(clearSky, overcastSky, skyOvercast) * (skyNits * mix(1.12, 0.78, lowSun));

  if (dir.y < 0.0) {
    let down = clamp(-dir.y, 0.0, 1.0);
    let mist = mix(clearHorizon, vec3<f32>(0.45, 0.52, 0.58), clamp(down * 3.0, 0.0, 1.0)) * skyNits * 0.55;
    sky = mix(sky, mist, smoothstep(0.0, 0.08, down));
  }

  let sunVis = smoothstep(-0.04, 0.03, sunDir.y);
  if (sunVis > 0.0 && sunLux > 0.0) {
    let c = max(dot(dir, sunDir), 0.0);
    let glow = pow(c, 16.0) * 0.07 + pow(c, 220.0) * 0.48;
    let disc = smoothstep(0.99975, 0.99993, c) * 6.0;
    sky += sunCol * (sunLux / PI) * sunVis * (glow + disc);
  }
  return sky;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;
  let scene = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0);
  let depth = textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r;
  let eye = u.u_eye.xyz;
  let baseM = u.u_cloudLayer.x;
  let ndc = wgpu_uv_to_ndc(uv);

  if (depth < 1.0) {
    let hitW = u.u_invViewProj * vec4<f32>(ndc, depth * 2.0 - 1.0, 1.0);
    let hit = hitW.xyz / hitW.w;
    if (eye.y < baseM - 1.0 && hit.y < baseM - 1.0) {
      return vec4<f32>(scene.rgb, 1.0);
    }
    let cloud = upsample_clouds_bilateral(uv, depth);
    return vec4<f32>(scene.rgb * cloud.a + cloud.rgb, 1.0);
  }

  let farW = u.u_invViewProj * vec4<f32>(ndc, 1.0, 1.0);
  let dir = normalize(farW.xyz / farW.w - eye);
  let skyExposed = sky_background(dir) * u_exposure();
  let cloud = upsample_clouds_bilateral(uv, depth);
  let skyAndCloud = skyExposed * cloud.a + cloud.rgb;
  let glassAlpha = sqrt(clamp(scene.a, 0.0, 1.0));
  return vec4<f32>(scene.rgb + (1.0 - glassAlpha) * skyAndCloud, 1.0);
}
