#version 300 es
// Full-resolution cloud composite (Program::CloudApply): upsamples the
// half-resolution temporally reprojected cloud pass with depth-aware bilateral
// filtering, draws the physical sky dome behind background pixels, and
// composites before the air/fog pass. Depth-aware weights eliminate silhouette
// bleed across foreground geometry (mountains, buildings, window frames).
precision highp float;

const float PI = 3.14159265358979;

uniform sampler2D u_src0;       // scene colour (exposed linear HDR)
uniform sampler2D u_src1;       // half-res clouds (inScatter rgb, T a)
uniform sampler2D u_src2;       // full-res scene depth
uniform mat4 u_invViewProj;
uniform vec4 u_eye;
uniform float u_exposure;
uniform vec4 u_pass;            // zw: 1 / full screen size
uniform vec4 u_cloudLayer;      // base_m, top_m, cover, kind
uniform vec4 u_cloudSun;        // sun_dir.xyz, sun_lux
uniform vec4 u_cloudLight;      // sun_color.rgb, sky_nits
uniform vec4 u_cloudSky;        // sky_color.rgb, shadow_extent_m
uniform vec4 u_cloudCoverage;   // xmin, zmin, inv_dx, inv_dz (z <= 0 = off)

out vec4 o_color;

// Depth-aware bilateral upsample from the half-resolution cloud buffer:
// uses crisp hardware bilinear sampling across pure sky / smooth surfaces
// (preserving fine Worley cauliflower detail), and switches to depth-weighted
// rejection only at foreground-vs-sky silhouette edges so geometry never halos.
vec4 upsample_clouds_bilateral(vec2 uv, float centerDepth) {
  vec2 t = 1.0 / vec2(textureSize(u_src1, 0));
  bool centerSky = centerDepth >= 0.9999;
  float minD = centerDepth;
  float maxD = centerDepth;
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 tapUv = clamp(uv + vec2(float(i), float(j)) * t, vec2(0.0), vec2(1.0));
      float d = texture(u_src2, tapUv).r;
      minD = min(minD, d);
      maxD = max(maxD, d);
    }
  }
  if ((centerSky && minD >= 0.9999) || (!centerSky && maxD < 0.9999 && (maxD - minD) < 0.002)) {
    return texture(u_src1, uv);
  }
  vec4 accum = vec4(0.0);
  float wSum = 0.0;
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 tapUv = clamp(uv + vec2(float(i), float(j)) * t, vec2(0.0), vec2(1.0));
      float wSpatial = (i == 0 ? 2.5 : 1.0) * (j == 0 ? 2.5 : 1.0);
      float tapDepth = texture(u_src2, tapUv).r;
      float wDepth;
      if (centerSky) {
        wDepth = tapDepth >= 0.9999 ? 1.0 : 0.015;
      } else {
        wDepth = tapDepth >= 0.9999 ? 0.04 : exp(-abs(tapDepth - centerDepth) * 90.0);
      }
      float w = wSpatial * wDepth;
      accum += w * texture(u_src1, tapUv);
      wSum += w;
    }
  }
  return wSum > 1e-5 ? (accum / wSum) : texture(u_src1, uv);
}

// Physical clear-to-overcast sky dome behind the clouds (linear cd/m^2).
vec3 sky_background(vec3 dir) {
  vec3 sunDir = normalize(u_cloudSun.xyz);
  float sunLux = u_cloudSun.w;
  vec3 sunCol = u_cloudLight.rgb;
  float skyNits = u_cloudLight.w;
  vec3 zenithCol = u_cloudSky.rgb;
  float cover = clamp(u_cloudLayer.z, 0.0, 1.0);

  float up = clamp(dir.y, 0.0, 1.0);
  float horizonMix = pow(1.0 - up, 3.2);

  // Horizon brightens and warms near sunset, with deeper Rayleigh zenith blue aloft.
  float lowSun = smoothstep(0.30, -0.03, sunDir.y);
  vec3 clearHorizon = mix(vec3(0.58, 0.78, 0.98), sunCol * vec3(1.38, 0.68, 0.34), lowSun * 0.86);
  vec3 zenithTint = mix(zenithCol * 0.68, vec3(0.10, 0.15, 0.30), lowSun * 0.52);
  vec3 clearSky = mix(zenithTint, clearHorizon, horizonMix);

  // Clear sky between scattered/broken cumulus stays vivid blue or sunset-gold;
  // only heavy overcast (cover > 0.76) softens gaps toward flat grey.
  vec3 overcastSky = mix(vec3(0.58, 0.62, 0.68), vec3(0.78, 0.82, 0.86), horizonMix);
  float skyOvercast = (u_cloudCoverage.z > 0.0 && u_cloudCoverage.w > 0.0) ? 0.0 : smoothstep(0.76, 1.0, cover) * 0.88;
  vec3 sky = mix(clearSky, overcastSky, skyOvercast) * (skyNits * mix(1.12, 0.78, lowSun));

  // Below horizon (seen from altitude above clouds): hazy distant ground mist.
  if (dir.y < 0.0) {
    float down = clamp(-dir.y, 0.0, 1.0);
    vec3 mist = mix(clearHorizon, vec3(0.45, 0.52, 0.58), clamp(down * 3.0, 0.0, 1.0)) * skyNits * 0.55;
    sky = mix(sky, mist, smoothstep(0.0, 0.08, down));
  }

  // Forward solar aureole + sun disc behind cloud gaps.
  float sunVis = smoothstep(-0.04, 0.03, sunDir.y);
  if (sunVis > 0.0 && sunLux > 0.0) {
    float c = max(dot(dir, sunDir), 0.0);
    float glow = pow(c, 16.0) * 0.07 + pow(c, 220.0) * 0.48;
    float disc = smoothstep(0.99975, 0.99993, c) * 6.0;
    sky += sunCol * (sunLux / PI) * sunVis * (glow + disc);
  }
  return sky;
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec4 scene = texture(u_src0, uv);
  float depth = texture(u_src2, uv).r;
  vec3 eye = u_eye.xyz;
  float baseM = u_cloudLayer.x;

  if (depth < 1.0) {
    vec4 hitW = u_invViewProj * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
    vec3 hit = hitW.xyz / hitW.w;
    // Both eye and surface are below the cloud base: clouds cannot occlude it.
    if (eye.y < baseM - 1.0 && hit.y < baseM - 1.0) {
      o_color = vec4(scene.rgb, 1.0);
      return;
    }
    vec4 cloud = upsample_clouds_bilateral(uv, depth);
    o_color = vec4(scene.rgb * cloud.a + cloud.rgb, 1.0);
    return;
  }

  vec4 farW = u_invViewProj * vec4(uv * 2.0 - 1.0, 1.0, 1.0);
  vec3 dir = normalize(farW.xyz / farW.w - eye);
  vec3 skyExposed = sky_background(dir) * u_exposure;
  vec4 cloud = upsample_clouds_bilateral(uv, depth);
  vec3 skyAndCloud = skyExposed * cloud.a + cloud.rgb;

  // Translucent window geometry (RainOnGlass) blended with Blend::Alpha over
  // transparent clear [0,0,0,0] stores a_g^2 in scene.a, so a_g = sqrt(scene.a).
  float glassAlpha = sqrt(clamp(scene.a, 0.0, 1.0));
  o_color = vec4(scene.rgb + (1.0 - glassAlpha) * skyAndCloud, 1.0);
}
