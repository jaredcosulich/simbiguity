#version 300 es
// Light in the air (Program::Air): a port of crates/simbiguity-render/src/media.rs
// `march` and `march_atmosphere`, where every formula is documented and tested.
//
// Each pixel's ray leaves the eye and stops at the surface it sees (the
// scene's depth). It is cut at the froxel slice boundaries, spaced
// exponentially, near * (far/near)^(k/slices). Local participating media
// (fog, dust, smoke) and horizon-scale aerial perspective (Rayleigh + aerosol
// extinction and sky in-scattering) compose in the same froxel pass.
//
// Writes exposed in-scattered light (rgb) and local-medium transmittance (a).
// Per-channel RGB atmospheric transmittance is applied analytically at full
// resolution in air_apply.frag; for sky pixels (depth >= 1.0) with atmosphere
// active, integrates the curved atmospheric shell directly and writes a = 0.
precision highp float;

const float PI = 3.14159265358979;
const int MAX_LIGHTS = 8;
const float NOTHING = 1.0e30;
const float EARTH_RADIUS = 6371000.0;
const float ATMOS_TOP = 6451000.0;
const float SOLAR_LUX = 128000.0;

uniform sampler2D u_src2;      // the scene's depth
uniform mat4 u_invViewProj;    // clip -> world (camera-relative)
uniform vec4 u_eye;
uniform float u_exposure;      // nits -> pixel value
uniform float u_ambient;       // even all-around light, lux
uniform vec4 u_airMedium;      // sigma_s, sigma_a (per metre, density 1), g, far
uniform vec4 u_airGrid;        // everywhere-density, slices, near
uniform vec4 u_airVolume0Min;  // box 0: low corner, density
uniform vec4 u_airVolume0Max;  // box 0: high corner
uniform vec4 u_airVolume1Min;
uniform vec4 u_airVolume1Max;
uniform vec4 u_atmosRayleigh;  // beta_R.rgb (m^-1), active (>0.5)
uniform vec4 u_atmosAerosol;   // beta_A.rgb (m^-1), g_aerosol
uniform vec4 u_atmosScale;     // H_R, H_A, floating_origin_y, sun_lux
uniform vec4 u_atmosSun;       // sun_dir.xyz, turbidity
uniform vec4 u_atmosSunColor;  // sun_color.rgb, sky_nits
uniform vec4 u_atmosSkyColor;  // sky_color.rgb, 0
uniform vec4 u_pass;           // zw: 1 / size of this (half-resolution) target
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

out vec4 o_color;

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

// media.rs `henyey_greenstein`.
float hg(float g, float c) {
  float d = 1.0 + g * g - 2.0 * g * c;
  return (1.0 - g * g) / (4.0 * PI * d * sqrt(max(d, 1e-12)));
}

// media.rs `rayleigh_phase`.
float rayleigh_phase(float c) {
  return (3.0 / (16.0 * PI)) * (1.0 + c * c);
}

// Kasten-Young (1989) air mass matching simbiguity-sky atmosphere.rs.
float kasten_air_mass(float sin_h) {
  float h_deg = clamp(degrees(asin(clamp(sin_h, -1.0, 1.0))), 0.0, 90.0);
  return 1.0 / (max(sin_h, 0.0) + 0.50572 * pow(h_deg + 6.07995, -1.6364));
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

float in_frame(vec3 lp, vec3 axis, float tw, float th, vec3 x) {
  vec3 right = normalize(cross(axis, vec3(0.0, 1.0, 0.0)));
  vec3 up = cross(right, axis);
  vec3 q = x - lp;
  float z = dot(q, axis);
  if (z <= 0.0) return 0.0;
  return abs(dot(q, right)) <= z * tw && abs(dot(q, up)) <= z * th ? 1.0 : 0.0;
}

float density(vec3 x) {
  float d = u_airGrid.x;
  if (all(greaterThanEqual(x, u_airVolume0Min.xyz)) && all(lessThanEqual(x, u_airVolume0Max.xyz))) d += u_airVolume0Min.w;
  if (all(greaterThanEqual(x, u_airVolume1Min.xyz)) && all(lessThanEqual(x, u_airVolume1Max.xyz))) d += u_airVolume1Min.w;
  return d;
}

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

// Integrates Rayleigh + aerosol sky radiance along a ray escaping to space
// through Earth's curved atmospheric shell so the sky dome matches distant
// aerial perspective seamlessly at every sun elevation.
vec3 render_sky_dome(vec3 eye, vec3 dir) {
  vec3 betaR = u_atmosRayleigh.xyz;
  vec3 betaA = u_atmosAerosol.xyz;
  float gA = u_atmosAerosol.w;
  float Hr = max(u_atmosScale.x, 1.0);
  float Ha = max(u_atmosScale.y, 1.0);
  float eyeAlt = max(eye.y + u_atmosScale.z, 1.0);
  vec3 sunDir = normalize(u_atmosSun.xyz);
  float skyNits = u_atmosSunColor.w;
  vec3 skyCol = u_atmosSkyColor.rgb;

  float mu = dot(sunDir, dir);
  float pR = rayleigh_phase(mu);
  float pA = hg(gA, mu);
  float dy = max(dir.y, 0.008);
  float r0 = EARTH_RADIUS + eyeAlt;
  float b = r0 * dy;
  float c = r0 * r0 - ATMOS_TOP * ATMOS_TOP;
  float sMax = max(-b + sqrt(max(b * b - c, 0.0)), 1000.0);

  float mSun = kasten_air_mass(sunDir.y);
  float sunUp = smoothstep(-0.04, 0.025, sunDir.y);

  vec3 inScatter = vec3(0.0);
  vec3 T = vec3(1.0);
  const int STEPS = 16;
  float s0 = 0.0;
  for (int i = 1; i <= STEPS; i++) {
    float u = float(i) / float(STEPS);
    float s1 = sMax * u * u;
    float ds = s1 - s0;
    float sm = 0.5 * (s0 + s1);
    float r = sqrt(r0 * r0 + sm * sm + 2.0 * r0 * sm * dy);
    float alt = max(r - EARTH_RADIUS, 0.0);
    float rhoR = exp(-alt / Hr);
    float rhoA = exp(-alt / Ha);
    vec3 sr = betaR * rhoR;
    vec3 sa = betaA * rhoA;
    vec3 sigmaT = sr + sa;

    vec3 tauSun = (betaR * Hr * rhoR + betaA * Ha * rhoA) * mSun;
    vec3 sunE = (SOLAR_LUX * sunUp) * exp(-tauSun);
    vec3 multi = skyCol * (skyNits * 0.85);
    vec3 S = sunE * (sr * pR + sa * pA) + sigmaT * multi;

    vec3 through = exp(-sigmaT * ds);
    vec3 gathered = mix(vec3(ds), (1.0 - through) / max(sigmaT, vec3(1e-12)), greaterThan(sigmaT, vec3(1e-12)));
    inScatter += T * S * gathered;
    T *= through;
    s0 = s1;
  }

  // Subtle solar disc when looking directly at the sun above the horizon.
  if (sunUp > 0.0 && dir.y > -0.02) {
    float disc = smoothstep(0.99945, 0.99985, mu);
    inScatter += T * u_atmosSunColor.rgb * (u_atmosScale.w * 2.5 * disc * sunUp);
  }
  return inScatter;
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  float depth = texture(u_src2, uv).r;
  vec4 w = u_invViewProj * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
  vec3 hit = w.xyz / w.w;
  vec3 eye = u_eye.xyz;
  vec3 dir = normalize(hit - eye);
  bool atmosActive = u_atmosRayleigh.w > 0.5;

  // Empty sky with aerial perspective active: render the curved-atmosphere sky
  // dome directly (T_media = 0 so it replaces the background cleanly).
  if (atmosActive && depth >= 1.0) {
    vec3 sky = render_sky_dome(eye, dir);
    o_color = vec4(min(sky * u_exposure, vec3(60000.0)), 0.0);
    return;
  }

  float far = u_airMedium.w;
  float end = depth >= 1.0 ? far : min(length(hit - eye), far);

  float slices = u_airGrid.y;
  float near = u_airGrid.z;
  float lnRatio = log(max(far / max(near, 1e-3), 1.001));
  float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));

  vec3 betaR = u_atmosRayleigh.xyz;
  vec3 betaA = u_atmosAerosol.xyz;
  float gA = u_atmosAerosol.w;
  float Hr = max(u_atmosScale.x, 1.0);
  float Ha = max(u_atmosScale.y, 1.0);
  float originY = u_atmosScale.z;
  float sunLux = u_atmosScale.w;
  vec3 sunDir = atmosActive ? normalize(u_atmosSun.xyz) : vec3(0.0, 1.0, 0.0);
  vec3 sunColor = u_atmosSunColor.rgb;
  float skyNits = u_atmosSunColor.w;
  vec3 skyCol = u_atmosSkyColor.rgb;
  float mu = atmosActive ? dot(sunDir, dir) : 0.0;
  float pR = atmosActive ? rayleigh_phase(mu) : 0.0;
  float pA = atmosActive ? hg(gA, mu) : 0.0;
  bool localActive = (u_airMedium.x > 0.0 || u_airMedium.y > 0.0)
    && (u_airGrid.x > 0.0 || u_airVolume0Min.w > 0.0 || u_airVolume1Min.w > 0.0);

  vec3 inScatter = vec3(0.0);
  vec3 T = vec3(1.0);
  float T_media = 1.0;
  float t0 = 0.0;
  for (int k = 0; k <= 64; k++) {
    if (float(k) > slices || t0 >= end) break;
    float t1 = float(k) >= slices ? end : min(near * exp(lnRatio * (float(k) + jitter) / slices), end);
    float dt = t1 - t0;
    if (dt > 0.0) {
      vec3 x = eye + dir * (0.5 * (t0 + t1));
      float sigmaSm = 0.0;
      float sigmaTm = 0.0;
      vec3 localS = vec3(0.0);
      if (localActive) {
        float rho = density(x);
        sigmaSm = u_airMedium.x * rho;
        sigmaTm = (u_airMedium.x + u_airMedium.y) * rho;
        if (sigmaSm > 0.0) localS = sigmaSm * source(x, dir);
      }

      vec3 sigmaT = vec3(sigmaTm);
      vec3 totalS = localS;
      if (atmosActive) {
        float alt = max(x.y + originY, 0.0);
        float rhoR = exp(-alt / Hr);
        float rhoA = exp(-alt / Ha);
        vec3 sr = betaR * rhoR;
        vec3 sa = betaA * rhoA;
        sigmaT += sr + sa;
        vec3 sunE = sunColor * sunLux;
        vec3 ambL = skyCol * (skyNits * 0.85);
        totalS += sunE * (sr * pR + sa * pA) + (sr + sa) * ambL;
      }

      vec3 through = exp(-sigmaT * dt);
      vec3 gathered = mix(vec3(dt), (1.0 - through) / max(sigmaT, vec3(1e-12)), greaterThan(sigmaT, vec3(1e-12)));
      inScatter += T * totalS * gathered;
      T *= through;
      T_media *= exp(-sigmaTm * dt);
    }
    t0 = t1;
  }
  o_color = vec4(inScatter * u_exposure, T_media);
}
