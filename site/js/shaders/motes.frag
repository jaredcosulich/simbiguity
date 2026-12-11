#version 300 es
// Dust motes (Program::Motes): see crates/simbiguity-render/src/motes.rs.
//
// A speck of dust scatters the light that reaches it, mostly forward. Seen
// against its own cross-section its brightness is
//
//   L = albedo * sum over lights of ( E_light * visible * p(theta) )  +  albedo * ambient / (4 PI)
//
// (p is media.rs `henyey_greenstein`). `visible` is the light's shadow map
// at the mote, so outside a beam a mote gets only the faint ambient light
// and all but vanishes. Drawn additively: motes add light.
precision highp float;

const float PI = 3.14159265358979;
const int MAX_LIGHTS = 8;
const float NOTHING = 1.0e30;

uniform vec4 u_color;          // rgb albedo, a = g
uniform vec4 u_eye;
uniform float u_exposure;
uniform float u_ambient;
uniform vec4 u_lights[32];
uniform int u_lightCount;
uniform mat4 u_shadowMat[4];
uniform vec4 u_shadowParams[4];
uniform highp sampler2DArray u_shadowMaps;
uniform samplerCube u_shadowCube0;
uniform samplerCube u_shadowCube1;
uniform samplerCube u_shadowCube2;
uniform samplerCube u_shadowCube3;
uniform mat4 u_shadowCascadeMat1;
uniform mat4 u_shadowCascadeMat2;
uniform vec4 u_shadowCascadeSplits;
uniform vec4 u_shadowCascadeTexels;

in vec3 v_normal;
in vec3 v_world;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
// A GI scene target's surface and indirect images (pipeline.rs): adds
// nothing (zero alpha under any blend).
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

float sample_shadow_2d(int s, vec2 uv) {
  float atlas = float(textureSize(u_shadowMaps, 0).x);
  float scale = u_shadowParams[s].w / atlas;
  float halfTexel = 0.5 / atlas;
  vec2 auv = clamp(uv * scale, vec2(halfTexel), vec2(max(scale - halfTexel, halfTexel)));
  return textureLod(u_shadowMaps, vec3(auv, float(s)), 0.0).r;
}

float stored(int s, int kind, vec3 q, vec3 lp) {
  if (kind == 2) {
    vec3 d = q - lp;
    if (s == 0) return textureLod(u_shadowCube0, d, 0.0).r;
    if (s == 1) return textureLod(u_shadowCube1, d, 0.0).r;
    if (s == 2) return textureLod(u_shadowCube2, d, 0.0).r;
    return textureLod(u_shadowCube3, d, 0.0).r;
  }
  if (kind == 0 && u_shadowCascadeSplits.w > 0.5 && int(u_shadowCascadeSplits.w - 0.5) == s) {
    for (int ci = 0; ci < 3; ci++) {
      mat4 cm = ci == 0 ? u_shadowMat[s] : (ci == 1 ? u_shadowCascadeMat1 : u_shadowCascadeMat2);
      vec4 c = cm * vec4(q, 1.0);
      if (c.w <= 0.0) continue;
      vec2 uv = c.xy / c.w * 0.5 + 0.5;
      if (all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0)))) {
        vec2 qOff = ci == 0 ? vec2(0.0, 0.0) : (ci == 1 ? vec2(0.5, 0.0) : vec2(0.0, 0.5));
        return sample_shadow_2d(s, uv * 0.5 + qOff);
      }
    }
    return NOTHING;
  }
  vec4 c = u_shadowMat[s] * vec4(q, 1.0);
  if (c.w <= 0.0) return NOTHING;
  vec2 uv = c.xy / c.w * 0.5 + 0.5;
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return NOTHING;
  return sample_shadow_2d(s, uv);
}

float visible(int s, vec3 x, vec3 lp) {
  vec4 prm = u_shadowParams[s];
  int kind = int(prm.z + 0.5);
  bool sun = kind == 0;
  float dr = sun ? -dot(x, normalize(lp)) : length(x - lp);
  float texel = sun ? prm.x : prm.x * dr;
  return stored(s, kind, x, lp) < dr - 2.0 * texel ? 0.0 : 1.0;
}

float hg(float g, float c) {
  float d = 1.0 + g * g - 2.0 * g * c;
  return (1.0 - g * g) / (4.0 * PI * d * sqrt(max(d, 1e-12)));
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

// 1 inside a projector's picture frame, 0 outside (projector.rs).
float in_frame(vec3 lp, vec3 axis, float tw, float th, vec3 x) {
  vec3 right = normalize(cross(axis, vec3(0.0, 1.0, 0.0)));
  vec3 up = cross(right, axis);
  vec3 q = x - lp;
  float z = dot(q, axis);
  if (z <= 0.0) return 0.0;
  return abs(dot(q, right)) <= z * tw && abs(dot(q, up)) <= z * th ? 1.0 : 0.0;
}

void main() {
  // Toward the eye, from the mote: the scattered ray's direction.
  vec3 toEye = normalize(u_eye.xyz - v_world);
  vec3 dir = -toEye;
  float g = u_color.a;
  vec3 s = vec3(u_ambient / (4.0 * PI));
  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 p = u_lights[i * 4];
    vec4 c = u_lights[i * 4 + 1];
    vec4 a = u_lights[i * 4 + 2];
    vec4 k = u_lights[i * 4 + 3];
    vec3 l;
    float e;
    if (p.w < 0.5) {
      l = normalize(p.xyz);
      e = c.w;
    } else {
      vec3 to = p.xyz - v_world;
      float d2 = max(dot(to, to), 1e-8);
      float d = sqrt(d2);
      l = to / d;
      e = c.w / d2 * range_window(d, a.w);
      if (p.w > 2.5) e *= in_frame(p.xyz, a.xyz, k.x, k.y, v_world);
      else if (p.w > 1.5) e *= spot_cone(dot(-l, a.xyz), k.x, k.y);
    }
    int slot = int(k.z + 0.5) - 1;
    if (slot >= 0 && e > 0.0) e *= visible(slot, v_world, p.xyz);
    s += c.rgb * (hg(g, dot(l, dir)) * e);
  }
  // A round speck: full at its centre, fading to its rim.
  float edge = clamp(dot(normalize(v_normal), toEye), 0.0, 1.0);
  vec3 light = u_color.rgb * s * u_exposure * edge * edge;
  o_color = vec4(light, 1.0);
  o_emissive = vec4(0.0);
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
