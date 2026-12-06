#version 300 es
// Puts the air on the picture (Program::AirApply): a port of
// crates/simbiguity-render/src/media.rs `Scatter::apply`.
//
//   light = scene * T + inScatter
//
// The air was marched at half resolution with a per-pixel jitter in its
// slice depths. A 3x3 tent over the half-resolution image (the same filter
// as composite.frag's bloom upsample) averages the jitter's grain away;
// light in the air varies smoothly, so nothing real is lost.
precision highp float;

uniform sampler2D u_src0;  // the scene's light
uniform sampler2D u_src1;  // the air: in-scattered light (rgb), transmittance (a)
uniform vec4 u_pass;       // zw: 1 / screen size

out vec4 o_color;

vec4 tent(vec2 uv) {
  vec2 t = 1.0 / vec2(textureSize(u_src1, 0));
  vec4 s = vec4(0.0);
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      float w = (i == 0 ? 2.0 : 1.0) * (j == 0 ? 2.0 : 1.0);
      s += w * texture(u_src1, uv + vec2(float(i), float(j)) * t);
    }
  }
  return s / 16.0;
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec4 air = tent(uv);
  o_color = vec4(texture(u_src0, uv).rgb * air.a + air.rgb, 1.0);
}
