#version 300 es
// Puts the air and aerial perspective on the picture (Program::AirApply):
// a port of crates/simbiguity-render/src/media.rs `Scatter::apply` and
// `Atmosphere::transmittance`.
//
//   light = scene * (T_media * T_atmos_rgb) + inScatter
//
// The air was marched at half resolution with a per-pixel jitter in its
// slice depths. A 3x3 tent over the half-resolution image averages the
// jitter's grain away; per-channel atmospheric transmittance is evaluated
// analytically from full-resolution depth so silhouettes stay razor sharp.
precision highp float;

uniform sampler2D u_src0;  // the scene's light
uniform sampler2D u_src1;  // the air: in-scattered light (rgb), local transmittance (a)
uniform sampler2D u_src2;  // the scene's depth
uniform mat4 u_invViewProj;
uniform vec4 u_eye;
uniform vec4 u_atmosRayleigh;  // beta_R.rgb (m^-1), active (>0.5)
uniform vec4 u_atmosAerosol;   // beta_A.rgb (m^-1), g_aerosol
uniform vec4 u_atmosScale;     // H_R, H_A, floating_origin_y, sun_lux
uniform vec4 u_pass;           // zw: 1 / screen size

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

// media.rs `Atmosphere::optical_length`.
float optical_length(float y0, float y1, float d, float H) {
  float a0 = max(y0, 0.0);
  float a1 = max(y1, 0.0);
  float da = (a1 - a0) / max(H, 1.0);
  if (abs(da) < 1e-4) return d * exp(-0.5 * (a0 + a1) / max(H, 1.0));
  return d * (exp(-a0 / max(H, 1.0)) - exp(-a1 / max(H, 1.0))) / da;
}

vec4 tent_surface(vec2 uv) {
  vec2 t = 1.0 / vec2(textureSize(u_src1, 0));
  vec4 s = vec4(0.0);
  float wsum = 0.0;
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      float w = (i == 0 ? 2.0 : 1.0) * (j == 0 ? 2.0 : 1.0);
      vec4 tap = texture(u_src1, uv + vec2(float(i), float(j)) * t);
      if (tap.a > 0.001) {
        s += w * tap;
        wsum += w;
      }
    }
  }
  return wsum > 0.0 ? s / wsum : texture(u_src1, uv);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec3 scene = texture(u_src0, uv).rgb;
  if (u_atmosRayleigh.w > 0.5) {
    float depth = texture(u_src2, uv).r;
    if (depth >= 1.0) {
      // Sky pixel: air.rgb carries the integrated sky dome (no edge halo bleed).
      vec4 skySample = texture(u_src1, uv);
      o_color = vec4(skySample.rgb, 1.0);
      return;
    }
    vec4 air = tent_surface(uv);
    vec4 w = u_invViewProj * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
    vec3 hit = w.xyz / w.w;
    float d = length(hit - u_eye.xyz);
    float y0 = u_eye.y + u_atmosScale.z;
    float y1 = hit.y + u_atmosScale.z;
    float lr = optical_length(y0, y1, d, u_atmosScale.x);
    float la = optical_length(y0, y1, d, u_atmosScale.y);
    vec3 T_atmos = exp(-(u_atmosRayleigh.xyz * lr + u_atmosAerosol.xyz * la));
    o_color = vec4(scene * (air.a * T_atmos) + air.rgb, 1.0);
    return;
  }
  vec4 air = tent(uv);
  o_color = vec4(scene * air.a + air.rgb, 1.0);
}
