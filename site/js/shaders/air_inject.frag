#version 300 es
// Froxel light injection (Program::AirInject): a port of
// crates/simbiguity-render/src/media.rs `froxel_inject_cell` and
// `media_temporal.rs` `blend_froxel_sample`.
//
// Each pixel of the 8 x 8 tiled RGBA16F atlas (160 x 90 x 64 = 921,600 cells)
// evaluates density, local extinction, lights + shadow maps, ambient, and
// atmospheric in-scatter at a Halton-jittered depth inside its slice, then
// blends 0.9 / 0.1 with the reprojected previous-frame froxel history.
//
// Writes exposed in-scatter rate (rgb, cd/m^2/m * exposure) and local medium
// extinction sigma_t (a, m^-1).
precision highp float;

const float PI = 3.14159265358979;
const int MAX_LIGHTS = 8;
const float NOTHING = 1.0e30;

uniform sampler2D u_src0;      // previous frame's froxel inject atlas
uniform mat4 u_invViewProj;    // current clip -> world (origin-relative)
uniform mat4 u_reproject;      // previous frame's world -> clip
uniform vec4 u_eye;
uniform float u_exposure;      // nits -> pixel value
uniform float u_ambient;       // even all-around light, lux
uniform vec4 u_airMedium;      // sigma_s, sigma_a (per metre, density 1), g, far
uniform vec4 u_airGrid;        // everywhere-density, slices, near, 0
uniform vec4 u_airVolume0Min;  // box 0: low corner, density
uniform vec4 u_airVolume0Max;  // box 0: high corner
uniform vec4 u_airVolume1Min;
uniform vec4 u_airVolume1Max;
uniform vec4 u_airFroxel;      // columns, rows, tiles_x, tiles_y
uniform vec4 u_airTemporal;    // prev_eye.xyz, history_weight
uniform vec4 u_atmosRayleigh;  // beta_R.rgb (m^-1), active (>0.5)
uniform vec4 u_atmosAerosol;   // beta_A.rgb (m^-1), g_aerosol
uniform vec4 u_atmosScale;     // H_R, H_A, floating_origin_y, sun_lux
uniform vec4 u_atmosSun;       // sun_dir.xyz, turbidity
uniform vec4 u_atmosSunColor;  // sun_color.rgb, sky_nits
uniform vec4 u_atmosSkyColor;  // sky_color.rgb, 0
uniform vec4 u_pass;           // x: jitter, y: history_weight, zw: 1 / atlas size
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

float hg(float g, float c) {
  float d = 1.0 + g * g - 2.0 * g * c;
  return (1.0 - g * g) / (4.0 * PI * d * sqrt(max(d, 1e-12)));
}

float rayleigh_phase(float c) {
  return (3.0 / (16.0 * PI)) * (1.0 + c * c);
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

vec2 atlas_uv(vec2 uv, int s, vec4 froxel) {
  float tx = mod(float(s), froxel.z);
  float ty = floor(float(s) / froxel.z);
  vec2 halfTx = 0.5 / max(froxel.xy, vec2(1.0));
  vec2 clamped = clamp(uv, halfTx, vec2(1.0) - halfTx);
  return (vec2(tx, ty) + clamped) / froxel.zw;
}

void main() {
  int cols = max(int(u_airFroxel.x + 0.5), 1);
  int rows = max(int(u_airFroxel.y + 0.5), 1);
  int tilesX = max(int(u_airFroxel.z + 0.5), 1);
  int slicesInt = max(int(u_airGrid.y + 0.5), 1);

  ivec2 px = ivec2(floor(gl_FragCoord.xy));
  int tileX = px.x / cols;
  int tileY = px.y / rows;
  int col = px.x - tileX * cols;
  int row = px.y - tileY * rows;
  int slice = tileY * tilesX + tileX;

  if (slice >= slicesInt) {
    o_color = vec4(0.0);
    return;
  }

  vec2 uv = vec2((float(col) + 0.5) / float(cols), (float(row) + 0.5) / float(rows));
  vec4 w = u_invViewProj * vec4(uv * 2.0 - 1.0, 1.0, 1.0);
  vec3 eye = u_eye.xyz;
  vec3 dir = normalize(w.xyz / w.w - eye);

  float far = u_airMedium.w;
  float slices = u_airGrid.y;
  float near = u_airGrid.z;
  float lnRatio = log(max(far / max(near, 1e-3), 1.001));
  float z0 = slice == 0 ? 0.0 : near * exp(lnRatio * float(slice) / slices);
  float z1 = near * exp(lnRatio * float(slice + 1) / slices);
  float jitter = clamp(u_pass.x, 0.0, 1.0);
  float zSample = z0 + jitter * (z1 - z0);
  vec3 x = eye + dir * zSample;

  bool localActive = (u_airMedium.x > 0.0 || u_airMedium.y > 0.0)
    && (u_airGrid.x > 0.0 || u_airVolume0Min.w > 0.0 || u_airVolume1Min.w > 0.0);
  bool atmosActive = u_atmosRayleigh.w > 0.5;

  float sigmaTm = 0.0;
  vec3 totalS = vec3(0.0);
  if (localActive) {
    float rho = density(x);
    float sigmaSm = u_airMedium.x * rho;
    sigmaTm = (u_airMedium.x + u_airMedium.y) * rho;
    if (sigmaSm > 0.0) totalS = sigmaSm * source(x, dir);
  }
  if (atmosActive) {
    float alt = max(x.y + u_atmosScale.z, 0.0);
    float Hr = max(u_atmosScale.x, 1.0);
    float Ha = max(u_atmosScale.y, 1.0);
    vec3 sr = u_atmosRayleigh.xyz * exp(-alt / Hr);
    vec3 sa = u_atmosAerosol.xyz * exp(-alt / Ha);
    vec3 sunDir = normalize(u_atmosSun.xyz);
    float mu = dot(sunDir, dir);
    float pR = rayleigh_phase(mu);
    float pA = hg(u_atmosAerosol.w, mu);
    vec3 sunE = u_atmosSunColor.rgb * u_atmosScale.w;
    vec3 ambL = u_atmosSkyColor.rgb * (u_atmosSunColor.w * 0.85);
    totalS += sunE * (sr * pR + sa * pA) + (sr + sa) * ambL;
  }

  vec4 cur = vec4(min(totalS * u_exposure, vec3(60000.0)), sigmaTm);

  float histWeight = u_airTemporal.w;
  if (histWeight > 0.0) {
    float z1_0 = near * exp(lnRatio / slices);
    float zCenter = slice == 0 ? 0.5 * z1 : near * exp(lnRatio * (float(slice) + 0.5) / slices);
    vec3 xCenter = eye + dir * zCenter;
    vec4 prevClip = u_reproject * vec4(xCenter, 1.0);
    if (prevClip.w > 0.0) {
      vec2 prevUv = prevClip.xy / prevClip.w * 0.5 + 0.5;
      float prevDist = length(xCenter - u_airTemporal.xyz);
      if (all(greaterThanEqual(prevUv, vec2(0.0)))
          && all(lessThanEqual(prevUv, vec2(1.0)))
          && prevDist > 0.0
          && prevDist <= far) {
        float prevSliceF = prevDist <= z1_0
          ? 0.0
          : clamp(slices * log(max(prevDist, near) / near) / lnRatio - 0.5, 0.0, slices - 1.0);
        int sLo = int(floor(prevSliceF));
        int sHi = min(sLo + 1, slicesInt - 1);
        float sFrac = prevSliceF - float(sLo);
        vec4 hLo = textureLod(u_src0, atlas_uv(prevUv, sLo, u_airFroxel), 0.0);
        vec4 hHi = sHi == sLo ? hLo : textureLod(u_src0, atlas_uv(prevUv, sHi, u_airFroxel), 0.0);
        vec4 hist = mix(hLo, hHi, sFrac);
        cur = mix(cur, hist, histWeight);
      }
    }
  }

  o_color = cur;
}
