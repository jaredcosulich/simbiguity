// Full-resolution cloud composite & sky dome (WGSL port of cloud_apply.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;

const PI: f32 = 3.14159265358979;

fn tent_clouds(uv: vec2<f32>) -> vec4<f32> {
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

fn sky_background(dir: vec3<f32>) -> vec3<f32> {
  let sunDir = normalize(u.u_cloudSun.xyz);
  let sunLux = u.u_cloudSun.w;
  let sunCol = u.u_cloudLight.rgb;
  let skyNits = u.u_cloudLight.w;
  let zenithCol = u.u_cloudSky.rgb;
  let cover = clamp(u.u_cloudLayer.z, 0.0, 1.0);

  let up = clamp(dir.y, 0.0, 1.0);
  let horizonMix = pow(1.0 - up, 3.2);
  let lowSun = smoothstep(0.28, -0.02, sunDir.y);
  let clearHorizon = mix(vec3<f32>(0.62, 0.80, 0.98), sunCol * vec3<f32>(1.25, 0.80, 0.55), lowSun * 0.78);
  let clearSky = mix(zenithCol * 0.78, clearHorizon, horizonMix);

  let overcastSky = mix(vec3<f32>(0.62, 0.66, 0.71), vec3<f32>(0.82, 0.85, 0.89), horizonMix);
  let skyOvercast = select(cover * 0.80, 0.0, u.u_cloudCoverage.z > 0.0 && u.u_cloudCoverage.w > 0.0);
  var sky = mix(clearSky, overcastSky, skyOvercast) * (skyNits * 1.15);

  if (dir.y < 0.0) {
    let down = clamp(-dir.y, 0.0, 1.0);
    let mist = mix(clearHorizon, vec3<f32>(0.45, 0.52, 0.58), clamp(down * 3.0, 0.0, 1.0)) * skyNits * 0.55;
    sky = mix(sky, mist, smoothstep(0.0, 0.08, down));
  }

  let sunVis = smoothstep(-0.04, 0.03, sunDir.y);
  if (sunVis > 0.0 && sunLux > 0.0) {
    let c = max(dot(dir, sunDir), 0.0);
    let glow = pow(c, 18.0) * 0.06 + pow(c, 220.0) * 0.45;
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
    let cloud = tent_clouds(uv);
    return vec4<f32>(scene.rgb * cloud.a + cloud.rgb, 1.0);
  }

  let farW = u.u_invViewProj * vec4<f32>(ndc, 1.0, 1.0);
  let dir = normalize(farW.xyz / farW.w - eye);
  let skyExposed = sky_background(dir) * u_exposure();
  let cloud = tent_clouds(uv);
  let skyAndCloud = skyExposed * cloud.a + cloud.rgb;
  let glassAlpha = sqrt(clamp(scene.a, 0.0, 1.0));
  return vec4<f32>(scene.rgb + (1.0 - glassAlpha) * skyAndCloud, 1.0);
}
