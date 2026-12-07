#version 300 es
// Light in the air (Program::Air): a port of crates/simbiguity-render/src/media.rs
// `march`, where every formula is documented and tested. Change it there first.
//
// Each pixel's ray leaves the eye and stops at the surface it sees (the
// scene's depth). It is cut at the froxel slice boundaries, spaced
// exponentially, near * (far/near)^(k/slices). In each segment:
//
//   S        = sum over lights of  p(theta) * E_light * visible   +  ambient / PI
//   inScatter += T * sigma_s * S * (1 - e^(-sigma_t * dt)) / sigma_t
//   T        *= e^(-sigma_t * dt)                                  (Beer-Lambert)
//
// `visible` is the light's shadow map, looked up at the air itself: air in
// a shadow gets no light from that lamp, which carves the sunbeams.
// Writes in-scattered light (exposed, rgb) and transmittance (a).
precision highp float;

const float PI = 3.14159265358979;
const int MAX_LIGHTS = 8;
const float NOTHING = 1.0e30;

uniform sampler2D u_src2;      // the scene's depth
uniform mat4 u_invViewProj;    // clip -> world
uniform vec4 u_eye;
uniform float u_exposure;      // nits -> pixel value
uniform float u_ambient;       // even all-around light, lux
uniform vec4 u_airMedium;      // sigma_s, sigma_a (per metre, density 1), g, far
uniform vec4 u_airGrid;        // everywhere-density, slices, near
uniform vec4 u_airVolume0Min;  // box 0: low corner, density
uniform vec4 u_airVolume0Max;  // box 0: high corner
uniform vec4 u_airVolume1Min;
uniform vec4 u_airVolume1Max;
uniform vec4 u_pass;           // zw: 1 / size of this (half-resolution) target
uniform vec4 u_lights[32];
uniform int u_lightCount;
uniform mat4 u_shadowMat[4];
uniform vec4 u_shadowParams[4];
uniform sampler2D u_shadow0;
uniform sampler2D u_shadow1;
uniform sampler2D u_shadow2;
uniform sampler2D u_shadow3;
uniform samplerCube u_shadowCube0;
uniform samplerCube u_shadowCube1;
uniform samplerCube u_shadowCube2;
uniform samplerCube u_shadowCube3;

out vec4 o_color;

// The distance slot s's map stores toward world point q (as in pbr.frag).
float stored(int s, int kind, vec3 q, vec3 lp) {
  if (kind == 2) {
    vec3 d = q - lp;
    if (s == 0) return textureLod(u_shadowCube0, d, 0.0).r;
    if (s == 1) return textureLod(u_shadowCube1, d, 0.0).r;
    if (s == 2) return textureLod(u_shadowCube2, d, 0.0).r;
    return textureLod(u_shadowCube3, d, 0.0).r;
  }
  vec4 c = u_shadowMat[s] * vec4(q, 1.0);
  if (c.w <= 0.0) return NOTHING;
  vec2 uv = c.xy / c.w * 0.5 + 0.5;
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return NOTHING;
  if (s == 0) return textureLod(u_shadow0, uv, 0.0).r;
  if (s == 1) return textureLod(u_shadow1, uv, 0.0).r;
  if (s == 2) return textureLod(u_shadow2, uv, 0.0).r;
  return textureLod(u_shadow3, uv, 0.0).r;
}

// 1 where light lp reaches air at x, 0 in its shadow. Air has no surface to
// tilt, so one comparison with a small allowance of a couple of texels.
float visible(int s, vec3 x, vec3 lp) {
  vec4 prm = u_shadowParams[s];
  int kind = int(prm.z + 0.5);
  bool sun = kind == 0;
  float dr = sun ? -dot(x, normalize(lp)) : length(x - lp);
  float texel = sun ? prm.x : prm.x * dr;
  return stored(s, kind, x, lp) < dr - 2.0 * texel ? 0.0 : 1.0;
}

// media.rs `henyey_greenstein`.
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

// media.rs `density_at`.
float density(vec3 x) {
  float d = u_airGrid.x;
  if (all(greaterThanEqual(x, u_airVolume0Min.xyz)) && all(lessThanEqual(x, u_airVolume0Max.xyz))) d += u_airVolume0Min.w;
  if (all(greaterThanEqual(x, u_airVolume1Min.xyz)) && all(lessThanEqual(x, u_airVolume1Max.xyz))) d += u_airVolume1Min.w;
  return d;
}

// media.rs `light_source_term` summed over the lights, plus the ambient.
vec3 source(vec3 x, vec3 dir) {
  float g = u_airMedium.z;
  vec3 s = vec3(u_ambient / PI);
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
      vec3 to = p.xyz - x;
      float d2 = max(dot(to, to), 1e-8);
      float d = sqrt(d2);
      l = to / d;
      e = c.w / d2 * range_window(d, a.w);
      if (p.w > 2.5) e *= in_frame(p.xyz, a.xyz, k.x, k.y, x);
      else if (p.w > 1.5) e *= spot_cone(dot(-l, a.xyz), k.x, k.y);
    }
    int slot = int(k.z + 0.5) - 1;
    if (slot >= 0 && e > 0.0) e *= visible(slot, x, p.xyz);
    s += c.rgb * (hg(g, dot(l, dir)) * e);
  }
  return s;
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  float depth = texture(u_src2, uv).r;
  vec4 w = u_invViewProj * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
  vec3 hit = w.xyz / w.w;
  vec3 eye = u_eye.xyz;
  vec3 dir = normalize(hit - eye);
  float far = u_airMedium.w;
  // Background (nothing drawn): march as far as the medium reaches.
  float end = depth >= 1.0 ? far : min(length(hit - eye), far);

  float slices = u_airGrid.y;
  float near = u_airGrid.z;
  float lnRatio = log(far / near);
  // Interleaved gradient noise: neighbouring pixels start their slices at
  // different depths, so the eye blends the steps into a smooth gradient.
  float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));

  vec3 inScatter = vec3(0.0);
  float T = 1.0;
  float t0 = 0.0;
  for (int k = 0; k <= 64; k++) {
    if (float(k) > slices || t0 >= end) break;
    float t1 = float(k) >= slices ? end : min(near * exp(lnRatio * (float(k) + jitter) / slices), end);
    float dt = t1 - t0;
    if (dt > 0.0) {
      vec3 x = eye + dir * (0.5 * (t0 + t1));
      float rho = density(x);
      float sigmaS = u_airMedium.x * rho;
      float sigmaT = (u_airMedium.x + u_airMedium.y) * rho;
      float through = exp(-sigmaT * dt);
      float gathered = sigmaT > 0.0 ? (1.0 - through) / sigmaT : dt;
      if (sigmaS > 0.0) inScatter += T * sigmaS * gathered * source(x, dir);
      T *= through;
    }
    t0 = t1;
  }
  o_color = vec4(inScatter * u_exposure, T);
}
