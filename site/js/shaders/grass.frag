#version 300 es
// Fast physically exposed foliage fragment shader paired with grass.vert
// (Program::Grass): Lambert diffuse + thin-blade back-lit transmission +
// gentle grazing sun sheen in real light units (lux / nits / u_exposure).
precision highp float;

const float PI = 3.14159265358979;
const int MAX_LIGHTS = 8;

uniform vec4 u_color;
uniform vec4 u_eye;
uniform float u_exposure;
uniform float u_ambient;
uniform float u_linearOut;
uniform float u_transmissionDiffuse;
uniform vec4 u_lights[32];
uniform int u_lightCount;

in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_tangent;
in vec4 v_tint;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

vec3 srgb(vec3 c) {
  vec3 x = clamp(c, 0.0, 1.0);
  return mix(12.92 * x, 1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), x));
}

void main() {
  vec3 color = u_color.rgb * v_tint.rgb;
  vec3 n = normalize(v_normal);
  if (!gl_FrontFacing) n = -n;
  vec3 v = normalize(u_eye.xyz - v_world);

  // Even sky ambient illuminance (Lambertian).
  vec3 nits = color * (u_ambient / PI);
  float td = clamp(u_transmissionDiffuse, 0.0, 1.0);

  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 p = u_lights[i * 4];
    vec4 c = u_lights[i * 4 + 1];
    vec3 l;
    float eBack;
    if (p.w < 0.5) {
      l = normalize(p.xyz);
      eBack = c.w;
    } else {
      vec3 toLight = p.xyz - v_world;
      float d2 = max(dot(toLight, toLight), 1e-8);
      l = toLight * inversesqrt(d2);
      eBack = c.w / d2;
    }
    float nl = dot(n, l);
    float front = max(nl, 0.0);
    float back = max(-nl, 0.0) * td;
    // Soft sun sheen along bent grass crests.
    vec3 h = normalize(l + v);
    float spec = pow(max(dot(n, h), 0.0), 18.0) * 0.06 * front;
    nits += (color * ((front + back) / PI) + vec3(spec)) * eBack * c.rgb;
  }

  vec3 light = nits * u_exposure;
  o_color = vec4(u_linearOut > 0.5 ? light : srgb(light), u_color.a);
  o_emissive = vec4(0.0, 0.0, 0.0, 1.0);
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
