#version 300 es
// Light in the air lookup + curved sky dome (Program::Air): a port of
// crates/simbiguity-render/src/media.rs `froxel_lookup_column` and the
// curved-atmosphere `render_sky_dome`.
//
// Reads the integrated 8 x 8 tiled froxel atlas (`u_src0`) and scene depth
// (`u_src2`). For surface pixels, lerps between the two bounding depth slices
// of the integrated atlas; for empty sky pixels with atmosphere active,
// integrates the curved atmospheric shell directly and writes a = 0.
precision highp float;

const float PI = 3.14159265358979;
const float EARTH_RADIUS = 6371000.0;
const float ATMOS_TOP = 6451000.0;
const float SOLAR_LUX = 128000.0;

uniform sampler2D u_src0;      // integrated froxel atlas (exposed inScatter rgb, T_media a)
uniform sampler2D u_src2;      // the scene's depth
uniform mat4 u_invViewProj;    // clip -> world (origin-relative)
uniform vec4 u_eye;
uniform float u_exposure;      // nits -> pixel value
uniform vec4 u_airMedium;      // sigma_s, sigma_a, g, far
uniform vec4 u_airGrid;        // density, slices, near, 0
uniform vec4 u_airFroxel;      // columns, rows, tiles_x, tiles_y
uniform vec4 u_atmosRayleigh;  // beta_R.rgb (m^-1), active (>0.5)
uniform vec4 u_atmosAerosol;   // beta_A.rgb (m^-1), g_aerosol
uniform vec4 u_atmosScale;     // H_R, H_A, floating_origin_y, sun_lux
uniform vec4 u_atmosSun;       // sun_dir.xyz, turbidity
uniform vec4 u_atmosSunColor;  // sun_color.rgb, sky_nits
uniform vec4 u_atmosSkyColor;  // sky_color.rgb, 0
uniform vec4 u_pass;           // zw: 1 / size of this (half-resolution) target

out vec4 o_color;

float hg(float g, float c) {
  float d = 1.0 + g * g - 2.0 * g * c;
  return (1.0 - g * g) / (4.0 * PI * d * sqrt(max(d, 1e-12)));
}

float rayleigh_phase(float c) {
  return (3.0 / (16.0 * PI)) * (1.0 + c * c);
}

// Kasten-Young (1989) air mass matching simbiguity-sky atmosphere.rs.
float kasten_air_mass(float sin_h) {
  float h_deg = clamp(degrees(asin(clamp(sin_h, -1.0, 1.0))), 0.0, 90.0);
  return 1.0 / (max(sin_h, 0.0) + 0.50572 * pow(h_deg + 6.07995, -1.6364));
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

vec2 atlas_uv(vec2 uv, int s, vec4 froxel) {
  float tx = mod(float(s), froxel.z);
  float ty = floor(float(s) / froxel.z);
  vec2 halfTx = 0.5 / max(froxel.xy, vec2(1.0));
  vec2 clamped = clamp(uv, halfTx, vec2(1.0) - halfTx);
  return (vec2(tx, ty) + clamped) / froxel.zw;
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
  if (end <= 0.0) {
    o_color = vec4(0.0, 0.0, 0.0, 1.0);
    return;
  }

  float slices = max(u_airGrid.y, 1.0);
  int slicesInt = max(int(slices + 0.5), 1);
  float near = max(u_airGrid.z, 1e-3);
  float lnRatio = log(max(far / near, 1.001));
  float z1_0 = near * exp(lnRatio / slices);

  if (end <= z1_0) {
    float f = clamp(end / max(z1_0, 1e-6), 0.0, 1.0);
    vec4 hi = textureLod(u_src0, atlas_uv(uv, 0, u_airFroxel), 0.0);
    o_color = mix(vec4(0.0, 0.0, 0.0, 1.0), hi, f);
    return;
  }

  float kf = clamp(slices * log(max(end, near) / near) / lnRatio, 1.0, slices);
  float idx = kf - 1.0;
  int s0 = clamp(int(floor(idx)), 0, slicesInt - 1);
  int s1 = min(s0 + 1, slicesInt - 1);
  vec4 a = textureLod(u_src0, atlas_uv(uv, s0, u_airFroxel), 0.0);
  if (s0 == s1) {
    o_color = a;
    return;
  }
  vec4 b = textureLod(u_src0, atlas_uv(uv, s1, u_airFroxel), 0.0);
  float zLo = near * exp(lnRatio * float(s0 + 1) / slices);
  float zHi = near * exp(lnRatio * float(s1 + 1) / slices);
  float f = clamp((end - zLo) / max(zHi - zLo, 1e-6), 0.0, 1.0);
  o_color = mix(a, b, f);
}
