#version 300 es
// Octahedral billboard impostor fragment shader (Program::Impostor):
// samples the baked octahedral atlas, alpha-tests the silhouette, and shades
// with the scene's sun and sky ambient in real units matching pbr.frag.
precision highp float;

const float PI = 3.14159265358979;
const int MAX_LIGHTS = 8;

uniform sampler2D u_albedoMap;
uniform vec4 u_color;
uniform float u_exposure;
uniform float u_ambient;
uniform float u_linearOut;
uniform vec4 u_lights[32];
uniform int u_lightCount;

in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_tint;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;

vec3 srgb(vec3 c) {
  vec3 x = max(c, vec3(0.0));
  vec3 lo = x * 12.92;
  vec3 hi = 1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055;
  return mix(lo, hi, greaterThan(x, vec3(0.0031308)));
}

void main() {
  vec4 tex = texture(u_albedoMap, v_uv);
  if (tex.a < 0.45) discard;

  vec3 n = normalize(v_normal);
  vec3 albedo = tex.rgb * v_tint.rgb;
  vec3 nits = albedo * (u_ambient / PI);

  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 p = u_lights[i * 4];
    vec4 c = u_lights[i * 4 + 1];
    if (p.w < 0.5) {
      vec3 l = normalize(p.xyz);
      // Soft wrapped diffuse so silhouette billboards match 3D faceted rocks.
      float nl = clamp((dot(n, l) + 0.35) / 1.35, 0.0, 1.0);
      nits += albedo * c.rgb * (c.w * nl / PI);
    }
  }

  vec3 light = nits * u_exposure;
  o_color = vec4(u_linearOut > 0.5 ? light : srgb(light), 1.0);
  o_emissive = vec4(0.0);
}
