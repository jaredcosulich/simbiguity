#version 300 es
// The tone-map pass, to the screen: puts the bloom back and turns light
// into pixels. A port of crates/simbiguity-render/src/bloom.rs `bloom`
// (last step) and crates/simbiguity-render/src/tonemap.rs `tonemap` and
// `srgb_encode`.
//
//   light = scene · (1 − bloom) + tent(U1)
//
// With u_pass.y = 1 (the physical camera) the light is linear and exposed:
// the AgX-style filmic curve fits it into 0..1 and it is sRGB-encoded.
// With u_pass.y = 0 the scene was already drawn screen-ready, so it is
// written as it is.
precision highp float;
precision highp sampler3D;

uniform sampler2D u_src0;      // the scene's light
uniform sampler2D u_src1;      // U1, the top of the bloom chain
uniform sampler3D u_gradingLut;// 32^3 colour-grading 3D LUT (unit 11)
uniform vec4 u_pass;           // x: bloom fraction; y: 1 = filmic; zw: 1 / screen size
uniform vec4 u_vision;         // x: 1 / exposure (0 = no night vision); y: pixels per degree
uniform vec4 u_cameraLens;     // x: sensor_w/f (0=off); y: sensor_h/f; z: optical_k; w: ca_strength
uniform vec4 u_cameraGrade;    // x: lut_strength; y: grain_amp; z: frame_index; w: rcas_sharpen
uniform vec4 u_glassRain;      // x: camera-lens rain strength, y: time_s, z: wind_slant, w: scale

out vec4 o_color;

// Night vision, a port of crates/simbiguity-render/src/vision.rs: rods and
// cones mixed by CIE 191 mesopic photometry, on absolute luminance (cd/m²).
const vec3 PHOTOPIC = vec3(0.2126, 0.7152, 0.0722);   // vision.rs photopic_luminance
const vec3 SCOTOPIC = vec3(-0.1507, 1.3572, 0.9001);  // vision.rs SCOTOPIC_RGB
const vec3 NIGHT_GREY = vec3(0.7062, 0.9899, 1.9657); // vision.rs NIGHT_GREY
const float V_PRIME_555 = 0.402;

// vision.rs `mesopic`: returns (m, L_mes).
vec2 mesopic(float lp, float ls) {
  lp = max(lp, 0.0);
  ls = max(ls, 0.0);
  float m = 0.5;
  float l = 0.0;
  for (int i = 0; i < 8; i++) {
    l = (m * lp + (1.0 - m) * ls * V_PRIME_555) / (m + (1.0 - m) * V_PRIME_555);
    m = l <= 0.0 ? 0.0 : clamp(0.7670 + 0.3334 * log(l) / log(10.0), 0.0, 1.0);
  }
  return vec2(m, l);
}

// vision.rs `perceive`.
vec3 perceive(vec3 rgb) {
  float lp = dot(PHOTOPIC, rgb);
  vec2 mes = mesopic(lp, max(dot(SCOTOPIC, rgb), 0.0));
  vec3 colour = lp > 0.0 ? max(rgb, vec3(0.0)) * (mes.y / lp) : vec3(0.0);
  return mes.x * colour + (1.0 - mes.x) * NIGHT_GREY * mes.y;
}

// vision.rs `blur_radius_px`.
float blur_radius(float l, float ppd) {
  float r = 17.25 * atan(1.4 * log(max(l, 1e-6)) / log(10.0) + 0.35) + 25.72;
  return max(ppd / (2.0 * max(r, 0.5)) - 1.0, 0.0);
}

// tonemap.rs AGX_INSET and AGX_OUTSET, written column by column.
const mat3 AGX_INSET = mat3(
  0.842479062253094, 0.0423282422610123, 0.0423756549057051,
  0.0784335999999992, 0.878468636469772, 0.0784336,
  0.0792237451477643, 0.0791661274605434, 0.879142973793104);
const mat3 AGX_OUTSET = mat3(
  1.19687900512017, -0.0528968517574562, -0.0529716355144438,
  -0.0980208811401368, 1.15190312990417, -0.0980434501171241,
  -0.0990297440797205, -0.0989611768448433, 1.15107367264116);
// tonemap.rs CONTRAST, and curve_pivot()^CONTRAST = 0.18^1.5 · (1/0.18 − 1).
const float CONTRAST = 1.5;
const float PIVOT_POW = 0.34789654;

vec3 tent(vec2 uv) {
  vec2 t = 1.0 / vec2(textureSize(u_src1, 0));
  vec3 s = vec3(0.0);
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      float w = (i == 0 ? 2.0 : 1.0) * (j == 0 ? 2.0 : 1.0);
      s += w * texture(u_src1, uv + vec2(float(i), float(j)) * t).rgb;
    }
  }
  return s / 16.0;
}

vec3 filmic_curve(vec3 x) {
  vec3 xc = pow(max(x, vec3(0.0)), vec3(CONTRAST));
  return xc / (xc + PIVOT_POW);
}

// Each output divided by its outset row's sum, so a grey stays exactly on
// the curve below white (tonemap.rs `tonemap`).
vec3 tonemap(vec3 rgb) {
  vec3 rowSums = AGX_OUTSET * vec3(1.0);
  return clamp(AGX_OUTSET * filmic_curve(AGX_INSET * rgb) / rowSums, 0.0, 1.0);
}

vec3 srgb_encode(vec3 c) {
  c = clamp(c, 0.0, 1.0);
  return mix(12.92 * c, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}

// Mirror of tonemap.rs `pcg` and `grain_hash` — deterministic per (pixel, frame).
uint pcg(uint v) {
  uint state = v * 747796405u + 2891336453u;
  uint word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
  return (word >> 22u) ^ word;
}

float grain_hash(uint x, uint y, uint frame) {
  uint seed = pcg(x ^ pcg(y ^ pcg(frame + 1u)));
  uint h1 = pcg(seed);
  uint h2 = pcg(h1);
  return float(h1 & 0xFFFFu) / 65535.0 + float(h2 & 0xFFFFu) / 65535.0 - 1.0;
}

vec3 apply_grain(vec3 rgb, uvec2 px, uint frame, float strength) {
  float lum = clamp(dot(rgb, PHOTOPIC), 0.0, 1.0);
  float env = clamp(lum / 0.025, 0.0, 1.0) * (1.0 - 0.65 * lum);
  float amp = strength * env;
  uint seed = pcg(px.x ^ pcg(px.y ^ pcg(frame + 1u)));
  uint h1 = pcg(seed);
  uint h2 = pcg(h1);
  uint h3 = pcg(h2);
  uint h4 = pcg(h3);
  float lumaN = float(h1 & 0xFFFFu) / 65535.0 + float(h2 & 0xFFFFu) / 65535.0 - 1.0;
  float cr = float(h3 & 0xFFFFu) / 32767.5 - 1.0;
  float cg = float((h3 >> 16u) & 0xFFFFu) / 32767.5 - 1.0;
  float cb = float(h4 & 0xFFFFu) / 32767.5 - 1.0;
  vec3 n = vec3(
    0.75 * lumaN + 0.25 * cr,
    0.75 * lumaN + 0.25 * cg,
    0.75 * lumaN + 0.25 * cb
  );
  return clamp(rgb + amp * n, 0.0, 1.0);
}

// HDR-safe Robust Contrast-Adaptive Sharpening (RCAS, AMD FidelityFX),
// mirroring crates/simbiguity-render/src/taa.rs `rcas_sharpen`. Runs outside
// the TAA history feedback loop with local min/max clamping (zero ringing).
float rcas_tone_luma(vec3 rgb) {
  float l = max(dot(max(rgb, vec3(0.0)), PHOTOPIC), 0.0);
  return l / (1.0 + l);
}

vec3 rcas_sharpen(vec2 uv, float strength) {
  vec2 t = 1.0 / vec2(textureSize(u_src0, 0));
  vec3 c = texture(u_src0, uv).rgb;
  vec3 n = texture(u_src0, clamp(uv + vec2(0.0, t.y), vec2(0.0), vec2(1.0))).rgb;
  vec3 s = texture(u_src0, clamp(uv - vec2(0.0, t.y), vec2(0.0), vec2(1.0))).rgb;
  vec3 e = texture(u_src0, clamp(uv + vec2(t.x, 0.0), vec2(0.0), vec2(1.0))).rgb;
  vec3 w = texture(u_src0, clamp(uv - vec2(t.x, 0.0), vec2(0.0), vec2(1.0))).rgb;
  float tc = rcas_tone_luma(c);
  float tn = rcas_tone_luma(n);
  float ts = rcas_tone_luma(s);
  float te = rcas_tone_luma(e);
  float tw = rcas_tone_luma(w);
  float tMin = min(min(min(tn, ts), min(te, tw)), tc);
  float tMax = max(max(max(tn, ts), max(te, tw)), tc);
  float ratio = clamp(min(tMin, 1.0 - tMax) / max(tMax, 1e-4), 0.0, 1.0);
  float weight = -sqrt(ratio) * clamp(strength, 0.0, 1.0) * 0.16;
  vec3 mn = min(min(min(n, s), min(e, w)), c);
  vec3 mx = max(max(max(n, s), max(e, w)), c);
  vec3 sharp = (c + weight * (n + s + e + w)) / max(1.0 + 4.0 * weight, 1e-4);
  return clamp(sharp, mn, mx);
}

// Out-of-focus camera-lens raindrops (soft refractive bokeh drops on the front
// lens element, subtle enough to preserve frame legibility).
float lens_hash12(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

vec4 lens_rain_drops(vec2 uv, float aspect, float timeS, float strength, float slant) {
  vec2 p = vec2((uv.x - 0.5) * aspect, uv.y - 0.5);
  float edgeBias = smoothstep(0.18, 0.62, length(p));
  vec2 offset = vec2(0.0);
  float mask = 0.0;
  float rim = 0.0;
  for (int layer = 0; layer < 2; layer++) {
    float scale = layer == 0 ? 5.5 : 10.5;
    float speed = layer == 0 ? 0.045 : 0.025;
    float fl = float(layer);
    vec2 g = vec2(p.x + slant * p.y * 0.25, p.y) * scale;
    vec2 col = vec2(floor(g.x), 0.0);
    float hCol = lens_hash12(vec2(col.x + fl * 19.3, 4.7 + fl * 13.1));
    g.y += timeS * speed * (0.6 + 0.8 * hCol) + hCol * 9.0;
    vec2 cell = floor(g);
    float h = lens_hash12(cell + vec2(37.1 * fl + 11.3, 17.9));
    float thresh = strength * (0.22 + 0.52 * edgeBias);
    if (h > thresh) continue;
    vec2 center = vec2(
      0.24 + 0.52 * lens_hash12(cell + vec2(3.1, 29.7)),
      0.24 + 0.52 * lens_hash12(cell + vec2(41.3, 7.1))
    );
    vec2 d = fract(g) - center;
    float r = 0.16 + 0.14 * fract(h * 11.7);
    float dist = length(d);
    if (dist < r) {
      float m = smoothstep(r, r * 0.12, dist);
      // Soft directional specular crescent on the upper-left curve of the lens drop.
      float rimBand = smoothstep(r * 0.58, r * 0.86, dist) * (1.0 - smoothstep(r * 0.86, r, dist));
      float crescent = max(dot(normalize(d + vec2(1e-5)), vec2(-0.45, 0.89)), 0.0);
      offset += (d / r) * m * (layer == 0 ? 0.022 : 0.012);
      mask = max(mask, m * (layer == 0 ? 0.85 : 0.60));
      rim = max(rim, rimBand * (0.18 + 0.82 * crescent));
    }
  }
  return vec4(offset, mask, rim);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  float lensDropMask = 0.0;
  float lensDropRim = 0.0;
  if (u_glassRain.x > 0.0 && u_pass.y > 0.5) {
    float aspect = u_pass.w / max(u_pass.z, 1e-6);
    vec4 ld = lens_rain_drops(uv, aspect, u_glassRain.y, clamp(u_glassRain.x, 0.0, 1.0), u_glassRain.z);
    uv = clamp(uv + ld.xy, vec2(0.002), vec2(0.998));
    lensDropMask = ld.z;
    lensDropRim = ld.w;
  }
  vec3 scene = u_cameraGrade.w > 0.0 ? rcas_sharpen(uv, u_cameraGrade.w) : texture(u_src0, uv).rgb;
  if (lensDropMask > 0.001) {
    vec2 bOff = u_pass.zw * (3.0 + 4.0 * lensDropMask);
    vec3 bokeh = (
      texture(u_src0, clamp(uv + vec2(bOff.x, bOff.y), vec2(0.002), vec2(0.998))).rgb +
      texture(u_src0, clamp(uv + vec2(-bOff.x, bOff.y), vec2(0.002), vec2(0.998))).rgb +
      texture(u_src0, clamp(uv + vec2(bOff.x, -bOff.y), vec2(0.002), vec2(0.998))).rgb +
      texture(u_src0, clamp(uv + vec2(-bOff.x, -bOff.y), vec2(0.002), vec2(0.998))).rgb
    ) * 0.25;
    scene = mix(scene, bokeh * 1.04, lensDropMask * 0.72) + vec3(0.018, 0.022, 0.028) * lensDropRim * clamp(u_glassRain.x, 0.0, 1.0);
  }
  if (u_cameraLens.w > 0.0 && u_pass.y > 0.5) {
    // Subtle radial lateral chromatic aberration toward the frame corners.
    vec2 centered = uv - 0.5;
    float r2 = dot(centered, centered);
    vec2 shift = centered * r2 * u_cameraLens.w * 4.0;
    vec3 raw = texture(u_src0, uv).rgb;
    scene = vec3(
      scene.r + (texture(u_src0, clamp(uv + shift, vec2(0.0), vec2(1.0))).r - raw.r),
      scene.g,
      scene.b + (texture(u_src0, clamp(uv - shift, vec2(0.0), vec2(1.0))).b - raw.b)
    );
  }
  vec3 light = scene * (1.0 - u_pass.x) + tent(uv);
  if (u_cameraLens.x > 0.0 && u_pass.y > 0.5) {
    // Natural cos^4(theta) falloff + aperture-scaled optical vignetting (tonemap.rs).
    vec2 off = (uv - 0.5) * u_cameraLens.xy;
    float tan2 = dot(off, off);
    float inv = 1.0 / (1.0 + tan2);
    float natural = inv * inv;
    float optical = clamp(1.0 - u_cameraLens.z * tan2, 0.0, 1.0);
    light *= natural * optical;
  }
  if (u_vision.x > 0.0) {
    // Back to cd/m², blur to the eye's acuity at this brightness, see it,
    // and expose again.
    vec3 cd = light * u_vision.x;
    float r = blur_radius(dot(PHOTOPIC, cd), u_vision.y);
    if (r > 0.25) {
      vec2 d = r * u_pass.zw;
      vec3 around = texture(u_src0, uv + vec2(d.x, d.y)).rgb + texture(u_src0, uv + vec2(-d.x, d.y)).rgb
        + texture(u_src0, uv + vec2(d.x, -d.y)).rgb + texture(u_src0, uv + vec2(-d.x, -d.y)).rgb;
      cd += (around * 0.25 - scene) * (1.0 - u_pass.x) * u_vision.x * 0.8;
    }
    light = perceive(cd) / u_vision.x;
  }
  vec3 rgb = u_pass.y > 0.5 ? srgb_encode(tonemap(light)) : light;
  if (u_pass.y > 0.5 && u_cameraGrade.x > 0.0) {
    vec3 lutCoord = clamp(rgb, 0.0, 1.0) * (31.0 / 32.0) + (0.5 / 32.0);
    vec3 graded = texture(u_gradingLut, lutCoord).rgb;
    rgb = mix(rgb, graded, u_cameraGrade.x);
  }
  if (u_pass.y > 0.5 && u_cameraGrade.y > 0.0) {
    rgb = apply_grain(rgb, uvec2(gl_FragCoord.xy), uint(max(u_cameraGrade.z, 0.0) + 0.5), u_cameraGrade.y);
  }
  o_color = vec4(rgb, 1.0);
}
