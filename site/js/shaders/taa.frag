#version 300 es
// Temporal anti-aliasing resolve: a port of crates/simbiguity-render/src/taa.rs
// `resolve`, plus the reprojection the CPU reference takes as given.
//
//   prev  = where this pixel's surface was last frame (depth + u_reproject)
//   h     = history at prev, clamped to this frame's 3×3 min..max
//   out   = mix(h, current, blend)
//
// Rust picks the blend (1/(n+1) on a still view, never below 1/16; at
// least 0.1 while the camera moves) and the matrix; this only applies them.
precision highp float;

uniform sampler2D u_src0;   // this frame's (jittered) scene light
uniform sampler2D u_src1;   // last frame's resolved image
uniform sampler2D u_src2;   // this frame's depth
uniform sampler2D u_src3;   // optional shared velocity buffer (u_pass.y > 0.5)
uniform mat4 u_reproject;   // this frame's clip → last frame's clip
uniform vec4 u_pass;        // x: blend; y: 1 = read u_src3 velocity; zw: 1 / size

out vec4 o_color;

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec2 srcTexel = 1.0 / vec2(textureSize(u_src0, 0));
  vec3 current = texture(u_src0, uv).rgb;

  vec3 lo = current;
  vec3 hi = current;
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec3 c = texture(u_src0, uv + vec2(float(i), float(j)) * srcTexel).rgb;
      lo = min(lo, c);
      hi = max(hi, c);
    }
  }

  vec2 prevUv;
  float blend = u_pass.x;
  if (u_pass.y > 0.5) {
    vec2 vel = texture(u_src3, uv).rg;
    prevUv = uv - vel;
    if (length(vel) > 0.015) blend = max(blend, 0.5);
  } else {
    float depth = texture(u_src2, uv).r;
    vec4 clip = vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
    vec4 prev = u_reproject * clip;
    prevUv = prev.xy / prev.w * 0.5 + 0.5;
  }

  // Off-screen last frame: nothing to remember there.
  if (any(lessThan(prevUv, vec2(0.0))) || any(greaterThan(prevUv, vec2(1.0)))) blend = 1.0;

  vec3 history = clamp(texture(u_src1, prevUv).rgb, lo, hi);
  // Karis (2014) luminance-weighted blend with relative-luma contrast
  // anti-flicker: suppresses single-frame sub-pixel edge and normal-map
  // specular fireflies under high-gain night auto-exposure while reducing to
  // exact linear mix(history, current, blend) on smooth surfaces and uniform
  // lighting changes (since history is already clamped to the 3x3 range).
  float lH = dot(max(history, vec3(0.0)), vec3(0.2126, 0.7152, 0.0722));
  float lC = dot(max(current, vec3(0.0)), vec3(0.2126, 0.7152, 0.0722));
  float lDiff = abs(lC - lH) / max(max(lH, lC), 0.02);
  float effBlend = blend < 0.99 ? blend * mix(1.0, 0.25, lDiff * lDiff) : blend;
  float wH = (1.0 - effBlend) / (1.0 + lH);
  float wC = effBlend / (1.0 + lC);
  o_color = vec4((history * wH + current * wC) / max(wH + wC, 1e-6), 1.0);
}
