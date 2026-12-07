#version 300 es
// Bloom, on the way down: halves an image with a small blur. A port of
// crates/simbiguity-render/src/bloom.rs `downsample`: four times the sample
// at this pixel's centre plus four samples one source pixel away
// diagonally, over eight. Linear filtering makes each sample the average of
// a 2×2 block, so the image's average brightness is kept.
//
// The first level reads the scene: u_pass.x of its light (unit 0) plus
// u_pass.y of its glow image (unit 1). Later levels read the level above
// at weight (1, 0).
precision highp float;

uniform sampler2D u_src0;
uniform sampler2D u_src1;
uniform vec4 u_pass;  // x, y: weights of src0, src1; zw: 1 / this target's size

out vec4 o_color;

vec3 tap(vec2 uv) {
  return texture(u_src0, uv).rgb * u_pass.x + texture(u_src1, uv).rgb * u_pass.y;
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec2 t = 1.0 / vec2(textureSize(u_src0, 0));
  vec3 s = 4.0 * tap(uv)
    + tap(uv + vec2(-t.x, -t.y))
    + tap(uv + vec2(t.x, -t.y))
    + tap(uv + vec2(-t.x, t.y))
    + tap(uv + vec2(t.x, t.y));
  o_color = vec4(s / 8.0, 1.0);
}
