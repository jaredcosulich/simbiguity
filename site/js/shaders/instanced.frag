#version 300 es
// Instanced particles: opaque Lambert-lit grains when u_emissive < 0, or
// self-lit additive particles (bright core fading to rim) when u_emissive >= 0.
precision highp float;

uniform vec4 u_color;
uniform vec4 u_lightDir;
uniform vec4 u_lightColor;
uniform vec4 u_eye;
uniform float u_emissive;

in vec3 v_normal;
in vec3 v_world;
in float v_grain_id;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
// A GI scene target's surface and indirect images (pipeline.rs): adds
// nothing (zero alpha under any blend).
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

void main() {
  vec3 n = normalize(v_normal);
  vec3 v = normalize(u_eye.xyz - v_world);
  if (u_emissive < 0.0) {
    vec3 l = normalize(u_lightDir.xyz);
    vec3 h = normalize(l + v);
    float diffuse = max(dot(n, l), 0.0);
    float spec = diffuse > 0.0 ? pow(max(dot(n, h), 0.0), 24.0) : 0.0;
    float fill = 0.5 + 0.5 * n.y;
    // Deterministic per-grain tonal variation so sand/gravel/sugar reads as distinct grains.
    float hash = fract(sin(v_grain_id * 12.9898 + 78.233) * 43758.5453);
    float shade = 0.86 + 0.28 * hash;
    vec3 base = u_color.rgb * shade;
    vec3 lit = base * (u_lightColor.w * (0.55 + 0.45 * fill) + diffuse * u_lightColor.rgb)
      + spec * 0.14 * u_lightColor.rgb;
    o_color = vec4(lit, u_color.a);
    o_emissive = vec4(0.0);
    o_surface = vec4(0.0);
    o_indirect = vec4(0.0);
    return;
  }
  float core = 0.35 + 0.65 * pow(max(dot(n, v), 0.0), 1.5);
  vec4 color = vec4(u_color.rgb * core * u_emissive, 1.0);
  o_color = color;
  o_emissive = color;
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
