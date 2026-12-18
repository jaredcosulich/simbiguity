#version 300 es
// Physically based screen-space transmission for glass, water and crystals.
//
// A live GPU companion to crates/simbiguity-render/src/brdf.rs:
//   - Snell's law refraction and total internal reflection
//   - Exact unpolarised dielectric Fresnel reflectance
//   - Rough refraction blurred through the existing bloom mip chain (u_src0/1/2/4)
//   - Beer-Lambert absorption exp(-sigma_a * d) with thickness d from the
//     back-face depth pre-pass (u_src3)
//   - Cauchy chromatic dispersion when u_volume.w > 0
precision highp float;

const float PI = 3.14159265358979;
const float MIN_ROUGHNESS = 0.045;
const float FRAUNHOFER_D_INV2 = 2.87956455; // 1 / 0.5893^2 (um^-2)
const int MAX_LIGHTS = 8;

uniform mat4 u_viewProj;
uniform vec4 u_color;       // rgb surface tint, a alpha
uniform vec4 u_surface;     // x roughness, y metallic, z transmission, w ior
uniform vec4 u_attenuation; // xyz sigma_a (m^-1), w Cauchy B dispersion (um^2)
uniform vec4 u_eye;
uniform float u_emissive;
uniform float u_exposure;
uniform float u_ambient;
uniform float u_linearOut;
uniform vec4 u_pass;        // zw: 1 / viewport size
uniform vec4 u_lights[32];
uniform int u_lightCount;
uniform vec4 u_glassRain;     // x intensity, y time_s, z wind_slant, w scale

uniform sampler2D u_src0;   // full-res opaque scene colour
uniform sampler2D u_src1;   // half-res blurred opaque colour
uniform sampler2D u_src2;   // quarter-res blurred opaque colour
uniform sampler2D u_src3;   // back-face eye distance (metres) in .r
uniform sampler2D u_src4;   // eighth-res blurred opaque colour

in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_tangent;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

float ggx_d(float nh, float a) {
  float a2 = a * a;
  float d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / (PI * d * d);
}

float visibility(float nv, float nl, float a) {
  float a2 = a * a;
  float gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  float gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / max(gv + gl, 1e-6);
}

float fresnel_dielectric_exact(float cos_i, float eta_i, float eta_t) {
  float ci = clamp(abs(cos_i), 0.0, 1.0);
  float sin_i = sqrt(max(1.0 - ci * ci, 0.0));
  float sin_t = (eta_i / eta_t) * sin_i;
  if (sin_t >= 1.0) return 1.0;
  float ct = sqrt(max(1.0 - sin_t * sin_t, 0.0));
  float r_par = (eta_t * ci - eta_i * ct) / max(eta_t * ci + eta_i * ct, 1e-6);
  float r_perp = (eta_i * ci - eta_t * ct) / max(eta_i * ci + eta_t * ct, 1e-6);
  return 0.5 * (r_par * r_par + r_perp * r_perp);
}

float range_window(float d, float range) {
  if (range <= 0.0) return 1.0;
  float x = d / range;
  float w = clamp(1.0 - x * x * x * x, 0.0, 1.0);
  return w * w;
}

float spot_cone(float cosAngle, float cosOuter, float cosInner) {
  if (cosAngle <= cosOuter) return 0.0;
  float t = clamp((cosAngle - cosOuter) / max(cosInner - cosOuter, 1e-4), 0.0, 1.0);
  return t * t;
}

vec3 srgb(vec3 c) {
  c = clamp(c, 0.0, 1.0);
  return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
}

vec3 srgb_to_linear(vec3 c) {
  c = clamp(c, 0.0, 1.0);
  return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c));
}

float dispersed_ior(float ior_d, float b_um2, float lam_um) {
  if (b_um2 <= 0.0) return ior_d;
  return max(1.0, ior_d + b_um2 * (1.0 / (lam_um * lam_um) - FRAUNHOFER_D_INV2));
}

vec3 sample_mip(vec2 uv, float lod) {
  vec2 c = clamp(uv, vec2(0.002), vec2(0.998));
  if (lod <= 1.0) {
    return mix(textureLod(u_src0, c, 0.0).rgb, textureLod(u_src1, c, 0.0).rgb, lod);
  }
  if (lod <= 2.0) {
    return mix(textureLod(u_src1, c, 0.0).rgb, textureLod(u_src2, c, 0.0).rgb, lod - 1.0);
  }
  return mix(textureLod(u_src2, c, 0.0).rgb, textureLod(u_src4, c, 0.0).rgb, clamp(lod - 2.0, 0.0, 1.0));
}

vec3 sample_blurred_bg(vec2 uv, float rough) {
  // The bloom mip chain (u_src0/1/2/4) is already Gaussian-downsampled, so
  // trilinear-style interpolation across levels gives smooth frosted blur
  // without extra per-fragment taps.
  float lod = clamp(rough * 4.5, 0.0, 3.0);
  vec3 acc = sample_mip(uv, lod);
  return u_linearOut > 0.5 ? acc : srgb_to_linear(acc);
}

vec2 refracted_uv(vec3 n, vec3 v, float ei, float et, float dist, vec2 fallbackUv, out bool tir) {
  vec3 t = refract(-v, n, ei / et);
  if (dot(t, t) < 0.0001) {
    tir = true;
    return fallbackUv;
  }
  tir = false;
  vec3 p = v_world + t * dist;
  vec4 clip = u_viewProj * vec4(p, 1.0);
  if (clip.w <= 1e-4) return fallbackUv;
  return clip.xy / clip.w * 0.5 + 0.5;
}

// Rain droplets and gravity-aligned sliding streaks on glass panes
// (mirrors crates/simbiguity-render/src/surface_weather.rs `glass_rain_normal`).
float gr_hash12(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

void gr_eval_rain(vec2 xy, float timeS, float inten, float slant, out vec2 nSlope, out float dropMask, out float trailMask) {
  nSlope = vec2(0.0);
  dropMask = 0.0;
  trailMask = 0.0;
  float sx = xy.x + clamp(slant, -0.65, 0.65) * xy.y;
  float sy = xy.y;
  for (int layer = 0; layer < 2; layer++) {
    float cols = layer == 0 ? 7.5 : 13.0;
    float rows = layer == 0 ? 2.2 : 3.6;
    float speed = layer == 0 ? 0.42 : 0.28;
    float amp = layer == 0 ? 1.0 : 0.72;
    float fl = float(layer);
    float gx = sx * cols;
    float gy = sy * rows;
    float col = floor(gx);
    float hCol = gr_hash12(vec2(col + fl * 31.7, 3.1 + fl * 11.3));
    float tShift = timeS * speed * (0.75 + 0.6 * hCol) + hCol * 17.0;
    float gyT = gy + tShift;
    float row = floor(gyT);
    float hCell = gr_hash12(vec2(col + 17.3, row + 5.9 + fl * 23.0));
    if (hCell > inten) continue;
    float fx = fract(gx) - 0.5;
    float fy = fract(gyT) - 0.5;
    float dropX = (hCell - 0.5) * 0.45 + 0.14 * sin(gy * 6.2831853 + hCol * 19.0);
    float dropY = -0.28 + 0.48 * fract(hCell * 7.31);
    float dx = fx - dropX;
    float dy = (fy - dropY) * (rows / cols) * 1.45;
    float dHead = length(vec2(dx, dy));
    float headR = 0.20 * amp;
    if (dHead < headR) {
      float m = smoothstep(headR, headR * 0.18, dHead);
      nSlope += vec2(dx, dy) / headR * 0.42 * m;
      dropMask = max(dropMask, m);
    }
    if (fy > dropY) {
      float trailFade = smoothstep(0.50, dropY, fy);
      float trailW = 0.068 * amp * (0.40 + 0.60 * trailFade);
      float tm = smoothstep(trailW, trailW * 0.25, abs(dx)) * trailFade;
      trailMask = max(trailMask, tm);
      if (tm > 0.0) {
        nSlope.x += (dx / max(trailW, 1e-4)) * 0.09 * tm;
      }
    }
  }
  // Fine beaded static micro-droplets outside the wiped trails.
  vec2 b = vec2(sx, sy) * 32.0;
  vec2 bi = floor(b);
  float bh = gr_hash12(bi + vec2(71.1, 19.3));
  if (bh < inten * 0.88) {
    vec2 bf = fract(b) - vec2(0.25 + 0.5 * gr_hash12(bi + vec2(3.7, 9.1)), 0.25 + 0.5 * gr_hash12(bi + vec2(11.9, 2.3)));
    float bd = length(bf);
    float br = 0.15 + 0.13 * bh;
    float bm = smoothstep(br, br * 0.20, bd) * (1.0 - 0.85 * trailMask);
    if (bm > 0.0) {
      nSlope += (bf / br) * 0.28 * bm;
      dropMask = max(dropMask, bm * 0.78);
    }
  }
}

void main() {
  bool entering = gl_FrontFacing;
  vec3 n = normalize(v_normal);
  if (!entering) n = -n;
  vec3 v = normalize(u_eye.xyz - v_world);

  float rawRough = clamp(u_surface.x, 0.0, 1.0);
  float glassRainInten = clamp(u_glassRain.x, 0.0, 1.0);
  float dropMask = 0.0;
  float trailMask = 0.0;
  if (glassRainInten > 0.0) {
    // Project world-up onto the glass pane so rain streaks always follow gravity.
    vec3 worldUp = abs(n.y) < 0.98 ? vec3(0.0, 1.0, 0.0) : vec3(0.0, 0.0, 1.0);
    vec3 gRight = normalize(cross(worldUp, n));
    vec3 gUp = normalize(cross(n, gRight));
    float scale = max(u_glassRain.w, 0.25);
    vec2 glassXY = vec2(dot(v_world, gRight), dot(v_world, gUp)) * scale;
    vec2 nSlope;
    gr_eval_rain(glassXY, u_glassRain.y, glassRainInten, u_glassRain.z, nSlope, dropMask, trailMask);
    n = normalize(n + gRight * nSlope.x + gUp * nSlope.y);
    float cleared = max(dropMask, trailMask);
    float mistRough = mix(rawRough, max(rawRough, 0.20), glassRainInten * 0.82);
    rawRough = mix(mistRough, 0.015, cleared);
  }
  float nv = clamp(dot(n, v), 0.0, 1.0);
  float r = clamp(rawRough, MIN_ROUGHNESS, 1.0);
  float a = r * r;
  float transmission = clamp(u_surface.z, 0.0, 1.0);
  float ior = max(u_surface.w, 1.0);
  float dispersion = max(u_attenuation.w, 0.0);

  float eta_i = entering ? 1.0 : ior;
  float eta_t = entering ? ior : 1.0;
  float F = fresnel_dielectric_exact(nv, eta_i, eta_t);

  vec2 screenUv = gl_FragCoord.xy * u_pass.zw;
  float frontDist = length(v_world - u_eye.xyz);
  float backDist = textureLod(u_src3, screenUv, 0.0).r;
  float thickness = entering
    ? (backDist > frontDist ? (backDist - frontDist) : 0.0)
    : frontDist;

  float refrDist = (entering ? max(thickness, 0.035) : 0.9) + dropMask * 0.13 + trailMask * 0.028;
  vec3 bgLinear;
  bool anyTir = false;
  if (dispersion > 0.0001) {
    float nR = dispersed_ior(ior, dispersion, 0.65);
    float nG = dispersed_ior(ior, dispersion, 0.55);
    float nB = dispersed_ior(ior, dispersion, 0.45);
    bool tirR, tirG, tirB;
    vec2 uvR = refracted_uv(n, v, entering ? 1.0 : nR, entering ? nR : 1.0, refrDist, screenUv, tirR);
    vec2 uvG = refracted_uv(n, v, entering ? 1.0 : nG, entering ? nG : 1.0, refrDist, screenUv, tirG);
    vec2 uvB = refracted_uv(n, v, entering ? 1.0 : nB, entering ? nB : 1.0, refrDist, screenUv, tirB);
    anyTir = tirR && tirG && tirB;
    bgLinear = vec3(
      sample_blurred_bg(uvR, rawRough).r,
      sample_blurred_bg(uvG, rawRough).g,
      sample_blurred_bg(uvB, rawRough).b
    );
  } else {
    vec2 uv = refracted_uv(n, v, eta_i, eta_t, refrDist, screenUv, anyTir);
    bgLinear = sample_blurred_bg(uv, rawRough);
  }
  if (anyTir) F = 1.0;

  // Beer-Lambert absorption across the measured path thickness.
  vec3 transmittance = exp(-max(u_attenuation.xyz, vec3(0.0)) * thickness);

  // Direct specular reflection from scene lights (Cook-Torrance GGX + exact Fresnel).
  vec3 specNits = vec3(0.0);
  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 p = u_lights[i * 4];
    vec4 c = u_lights[i * 4 + 1];
    vec4 s = u_lights[i * 4 + 2];
    vec4 k = u_lights[i * 4 + 3];
    vec3 l;
    float e;
    if (p.w < 0.5) {
      l = normalize(p.xyz);
      e = c.w * max(dot(n, l), 0.0);
    } else {
      vec3 toLight = p.xyz - v_world;
      float d2 = max(dot(toLight, toLight), 1e-8);
      float d = sqrt(d2);
      l = toLight / d;
      e = c.w * max(dot(n, l), 0.0) / d2 * range_window(d, s.w);
      if (p.w > 1.5 && p.w <= 2.5) e *= spot_cone(dot(-l, s.xyz), k.x, k.y);
    }
    float nl = dot(n, l);
    if (nl > 0.0 && e > 0.0) {
      vec3 h = normalize(v + l);
      float nh = clamp(dot(n, h), 0.0, 1.0);
      float vh = clamp(dot(v, h), 0.0, 1.0);
      float fl = fresnel_dielectric_exact(vh, eta_i, eta_t);
      float dv = ggx_d(nh, a) * visibility(nv, nl, a);
      specNits += vec3(dv * fl) * e * c.rgb;
    }
  }

  // Indirect / environment reflection (mirrors the underwater floor under TIR,
  // and gives clear grazing Fresnel reflections on windows and glass).
  vec3 envRefl;
  if (!entering) {
    vec3 reflDir = reflect(-v, n);
    vec4 rClip = u_viewProj * vec4(v_world + reflDir * 1.2, 1.0);
    vec2 rUv = rClip.w > 1e-4 ? (rClip.xy / rClip.w * 0.5 + 0.5) : screenUv;
    bool onScreen = all(greaterThanEqual(rUv, vec2(0.0))) && all(lessThanEqual(rUv, vec2(1.0)));
    vec3 underTint = vec3(0.04, 0.14, 0.19) * max(u_ambient, 12.0) / PI * u_exposure;
    vec3 rSample = textureLod(u_src0, clamp(rUv, vec2(0.002), vec2(0.998)), 0.0).rgb;
    if (u_linearOut <= 0.5) rSample = srgb_to_linear(rSample);
    envRefl = onScreen ? mix(underTint, rSample * transmittance, 0.85) : underTint;
  } else {
    envRefl = vec3(u_ambient / PI * u_exposure);
  }

  vec3 transmitted = bgLinear * transmittance * u_color.rgb * (1.0 - F);
  vec3 reflected = specNits * u_exposure + envRefl * F;
  if (glassRainInten > 0.0) {
    // Crisp glistening bead specular + subtle cleared-trail meniscus contrast.
    float dropEdge = clamp(dropMask * (1.0 - nv) * 2.8, 0.0, 1.0);
    float trailEdge = clamp(trailMask * (1.0 - nv) * 1.4, 0.0, 1.0);
    reflected += (bgLinear * 0.28 + envRefl * 1.6 + vec3(0.08, 0.10, 0.13)) * (dropEdge * 0.65 + trailEdge * 0.22);
  }
  vec3 glow = u_color.rgb * u_emissive;

  // Blend cleanly with opaque diffuse if transmission < 1.
  vec3 opaqueDiffuse = (1.0 - F) * u_color.rgb * (u_ambient / PI * u_exposure);
  vec3 light = mix(opaqueDiffuse + reflected, transmitted + reflected, transmission) + glow;

  o_color = vec4(u_linearOut > 0.5 ? light : srgb(light), 1.0);
  o_emissive = vec4(glow, 1.0);
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
