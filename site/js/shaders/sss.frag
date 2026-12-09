#version 300 es
// Separable screen-space subsurface scattering pass (Program::Sss):
// port of crates/simbiguity-render/src/subsurface.rs `burley_separable_kernel`
// (Christensen & Burley 2015; Jimenez et al. 2015).
//
// Pass 1 (u_subsurface.y < 0.5): horizontal Burley profile blur of the
//   diffuse+transmission buffer (u_src0), masked to SSS pixels (u_src0.a > 0.5).
// Pass 2 (u_subsurface.y > 0.5): vertical Burley profile blur of the
//   horizontally blurred buffer, recombined with sharp specular + non-SSS
//   scene pixels from u_src3.
precision highp float;

uniform sampler2D u_src0;       // diffuse+transmission (rgb), SSS mask (a)
uniform sampler2D u_src1;       // Burley shape d.rgb (m), eye distance (a, m)
uniform sampler2D u_src2;       // scene depth
uniform sampler2D u_src3;       // sharp scene colour (Pass 2 only)
uniform vec4 u_pass;            // xy = blur direction, zw = 1 / screen size
uniform vec4 u_subsurface;      // x = focal_px, y = combine (0/1), z = linearOut (0/1)

out vec4 o_color;

// Dense 12-pair symmetric quadrature over [0, 5.2 * d_max] so adjacent tap
// stride stays smooth (no discrete banding across sharp shadow terminators).
const int TAPS = 12;
const float OFFSETS[TAPS] = float[TAPS](
  0.08, 0.20, 0.36, 0.56, 0.80, 1.10, 1.46, 1.90, 2.42, 3.04, 3.80, 4.75
);
const float WIDTHS[TAPS] = float[TAPS](
  0.10, 0.14, 0.18, 0.22, 0.27, 0.33, 0.40, 0.48, 0.57, 0.69, 0.85, 1.05
);
const float CENTER_W = 0.08;

float srgb_ch(float c) {
  c = clamp(c, 0.0, 1.0);
  return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

vec3 srgb(vec3 c) {
  return vec3(srgb_ch(c.r), srgb_ch(c.g), srgb_ch(c.b));
}

// 1D separable Burley kernel K(r, d) = (exp(-r/d) + exp(-r/(3d))) / (8 d).
vec3 burley_1d(float r, vec3 d) {
  vec3 invD = 1.0 / d;
  return (exp(-r * invD) + exp(-r * invD / 3.0)) / (8.0 * d);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec4 center = texture(u_src0, uv);
  bool combine = u_subsurface.y > 0.5;

  // Stencilled to SSS pixels: untouched pixels pass straight through.
  if (center.a < 0.5) {
    o_color = combine ? texture(u_src3, uv) : vec4(0.0);
    return;
  }

  vec4 profile = texture(u_src1, uv);
  vec3 d = max(profile.rgb, vec3(1e-5));
  float centerDist = max(profile.a, 0.05);
  float dMax = max(d.r, max(d.g, d.b));
  float pxPerMetre = u_subsurface.x / centerDist;
  // Cap maximum kernel span so tap stride never exceeds ~2 pixels.
  float maxSpanPx = min(4.75 * dMax * pxPerMetre, 24.0);
  float pxScale = maxSpanPx / max(4.75 * dMax, 1e-6);
  float depthLimit = max(0.05, 0.08 * centerDist);

  vec3 wCenter = burley_1d(0.0, d) * (CENTER_W * dMax);
  vec3 sum = center.rgb * wCenter;
  vec3 wSum = wCenter;

  for (int i = 0; i < TAPS; i++) {
    float rWorld = OFFSETS[i] * dMax;
    float dr = WIDTHS[i] * dMax;
    vec3 w = burley_1d(rWorld, d) * dr;
    float px = rWorld * pxScale;
    vec2 stepUv = u_pass.xy * px * u_pass.zw;

    vec2 uvPos = clamp(uv + stepUv, vec2(0.0), vec2(1.0));
    vec4 tapPos = texture(u_src0, uvPos);
    float distPos = texture(u_src1, uvPos).a;
    float validPos = (tapPos.a > 0.5 && abs(distPos - centerDist) < depthLimit) ? 1.0 : 0.0;
    sum += mix(center.rgb, tapPos.rgb, validPos) * w;

    vec2 uvNeg = clamp(uv - stepUv, vec2(0.0), vec2(1.0));
    vec4 tapNeg = texture(u_src0, uvNeg);
    float distNeg = texture(u_src1, uvNeg).a;
    float validNeg = (tapNeg.a > 0.5 && abs(distNeg - centerDist) < depthLimit) ? 1.0 : 0.0;
    sum += mix(center.rgb, tapNeg.rgb, validNeg) * w;

    wSum += 2.0 * w;
  }

  vec3 blurred = sum / max(wSum, vec3(1e-6));
  if (combine) {
    vec4 sharp = texture(u_src3, uv);
    vec3 outRgb = sharp.rgb + blurred;
    if (u_subsurface.z < 0.5) outRgb = srgb(outRgb);
    o_color = vec4(outRgb, sharp.a);
  } else {
    o_color = vec4(blurred, 1.0);
  }
}
