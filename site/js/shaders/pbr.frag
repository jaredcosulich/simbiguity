#version 300 es
// Physically based shading in real light units.
//
// A line-for-line port of crates/simbiguity-render/src/brdf.rs, where every
// formula is documented, sourced and unit-tested in f64 (energy
// conservation, reciprocity, the inverse-square law). Change it there first.
//
//   f = (1 - F) * diffuse / PI + D * V * F       (Lambert + Cook-Torrance)
//   E = I * cos(theta) / d^2                     (lux from candela)
//   L = f * E                                    (nits)
//   pixel = L * exposure, then sRGB-encoded
precision highp float;

const float PI = 3.14159265358979;
const float DIELECTRIC_F0 = 0.04;
const float MIN_ROUGHNESS = 0.045;
const int MAX_LIGHTS = 8;

uniform vec4 u_color;       // rgb albedo / metal reflectance, a = alpha
uniform vec4 u_surface;     // x roughness, y metallic
uniform vec4 u_eye;
uniform float u_emissive;
uniform float u_exposure;   // nits -> pixel value
uniform float u_ambient;    // even all-around light, lux
uniform float u_linearOut;  // 1: write linear light for the tone-map pass; 0: encode for the screen
// Per light, four vec4s (see Command::SetLights in commands.rs):
//   [0] position.xyz (sun: direction toward it), kind 0 sun / 1 point / 2 spot
//   [1] colour.rgb, intensity (sun: lux, else candela)
//   [2] spot axis.xyz, range (0 = none)
//   [3] cos(outer), cos(inner)
uniform vec4 u_lights[32];
uniform int u_lightCount;
// Textures (Command::BindTextures; an empty slot is a neutral 1x1):
// colour (sRGB, decoded to linear by the GPU), metal/rough (G roughness,
// B metalness, glTF layout) and a tangent-space normal map. Each multiplies
// the material's own value.
uniform sampler2D u_albedoMap;
uniform sampler2D u_metalRoughMap;
uniform sampler2D u_normalMap;
uniform vec4 u_uvScale;     // xy repeats, z normal-map strength

in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_tangent;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;

float ggx_d(float nh, float a) {
  float a2 = a * a;
  float d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / (PI * d * d);
}

float visibility(float nv, float nl, float a) {
  float a2 = a * a;
  float gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  float gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / (gv + gl);
}

vec3 schlick_f(vec3 f0, float vh) {
  float x = clamp(1.0 - vh, 0.0, 1.0);
  float x5 = x * x * x * x * x;
  return f0 + (1.0 - f0) * x5;
}

float range_window(float d, float range) {
  if (range <= 0.0) return 1.0;
  float x = d / range;
  float w = clamp(1.0 - x * x * x * x, 0.0, 1.0);
  return w * w;
}

float spot_cone(float cosAngle, float cosOuter, float cosInner) {
  if (cosAngle <= cosOuter) return 0.0;
  float t = clamp((cosAngle - cosOuter) / max(cosInner - cosOuter, 1e-4), 0.0, 1.0);
  return t * t;
}

vec3 brdf(vec3 n, vec3 v, vec3 l, vec3 color, float a, float metallic) {
  float nv = dot(n, v);
  float nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) return vec3(0.0);
  vec3 h = normalize(v + l);
  float nh = clamp(dot(n, h), 0.0, 1.0);
  float vh = clamp(dot(v, h), 0.0, 1.0);
  vec3 f0 = DIELECTRIC_F0 * (1.0 - metallic) + color * metallic;
  vec3 F = schlick_f(f0, vh);
  float dv = ggx_d(nh, a) * visibility(nv, nl, a);
  vec3 diffuse = color * (1.0 - metallic) / PI;
  return (1.0 - F) * diffuse + dv * F;
}

vec3 srgb(vec3 c) {
  c = clamp(c, 0.0, 1.0);
  return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
}

// Tilts the geometric normal n by the normal map at uv. The map stores a
// direction in tangent space (x along u, y along v, z out of the surface),
// byte b meaning (b - 128) / 127; the TBN frame turns it into world space.
vec3 mapped_normal(vec3 n, vec2 uv) {
  vec3 ts = (texture(u_normalMap, uv).xyz * 255.0 - 128.0) / 127.0;
  ts.xy *= u_uvScale.z;
  // Gram-Schmidt: make the interpolated tangent perpendicular to n again.
  vec3 t = v_tangent.xyz - n * dot(n, v_tangent.xyz);
  if (dot(t, t) < 1e-12) return n;
  t = normalize(t);
  vec3 b = cross(n, t) * (v_tangent.w < 0.0 ? -1.0 : 1.0);
  return normalize(t * ts.x + b * ts.y + n * ts.z);
}

void main() {
  vec3 n = normalize(v_normal);
  vec3 v = normalize(u_eye.xyz - v_world);
  // A face seen from behind (thin wall) shades as its front.
  if (dot(n, v) < 0.0) n = -n;
  vec2 uv = v_uv * u_uvScale.xy;
  n = mapped_normal(n, uv);
  vec3 color = u_color.rgb * texture(u_albedoMap, uv).rgb;
  vec4 mr = texture(u_metalRoughMap, uv);
  float r = clamp(u_surface.x * mr.g, MIN_ROUGHNESS, 1.0);
  float a = r * r;
  float metallic = clamp(u_surface.y * mr.b, 0.0, 1.0);

  // Ambient (brdf.rs `ambient`): an even glow of radiance u_ambient / PI,
  // returned diffusely and, through Fresnel at the view angle, as a mirror.
  vec3 f0 = DIELECTRIC_F0 * (1.0 - metallic) + color * metallic;
  vec3 fv = schlick_f(f0, clamp(dot(n, v), 0.0, 1.0));
  vec3 nits = ((1.0 - fv) * color * (1.0 - metallic) + fv) * (u_ambient / PI);

  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 p = u_lights[i * 4];
    vec4 c = u_lights[i * 4 + 1];
    vec4 s = u_lights[i * 4 + 2];
    vec4 k = u_lights[i * 4 + 3];
    vec3 l;
    float e;
    if (p.w < 0.5) {
      l = normalize(p.xyz);
      e = c.w * max(dot(n, l), 0.0);
    } else {
      vec3 toLight = p.xyz - v_world;
      float d2 = max(dot(toLight, toLight), 1e-8);
      float d = sqrt(d2);
      l = toLight / d;
      e = c.w * max(dot(n, l), 0.0) / d2 * range_window(d, s.w);
      if (p.w > 1.5) e *= spot_cone(dot(-l, s.xyz), k.x, k.y);
    }
    nits += brdf(n, v, l, color, a, metallic) * e * c.rgb;
  }

  vec3 glow = color * u_emissive;
  vec3 light = nits * u_exposure + glow;
  o_color = vec4(u_linearOut > 0.5 ? light : srgb(light), u_color.a);
  o_emissive = vec4(glow, 1.0);
}
