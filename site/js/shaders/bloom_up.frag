#version 300 es
// Bloom, on the way up: doubles the smaller level (unit 1) with a 3×3 tent
// filter and mixes it with the level of this size (unit 0):
// high · (1 − spread) + tent(low) · spread. A port of
// crates/simbiguity-render/src/bloom.rs `upsample_mix` and `tent`.
precision highp float;

uniform sampler2D u_src0;  // this level, on the way down
uniform sampler2D u_src1;  // the level below, on the way up
uniform vec4 u_pass;       // x: spread; zw: 1 / this target's size

out vec4 o_color;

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

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec3 high = texture(u_src0, uv).rgb;
  o_color = vec4(high * (1.0 - u_pass.x) + tent(uv) * u_pass.x, 1.0);
}
