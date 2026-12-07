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

uniform sampler2D u_src0;  // the scene's light
uniform sampler2D u_src1;  // U1, the top of the bloom chain
uniform vec4 u_pass;       // x: bloom fraction; y: 1 = filmic; zw: 1 / screen size
uniform vec4 u_vision;     // x: 1 / exposure (0 = no night vision); y: pixels per degree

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

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec3 scene = texture(u_src0, uv).rgb;
  vec3 light = scene * (1.0 - u_pass.x) + tent(uv);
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
  o_color = vec4(rgb, 1.0);
}
