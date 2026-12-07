#version 300 es
// Puts the indirect light on the picture (crates/simbiguity-render/src/screen_gi.rs):
//
//   pixel = direct light
//         + diffuse indirect (from the probes) x ambient occlusion
//         + specular reflectance x reflected light x specular occlusion
//
// The reflected light comes from screen-space reflections: march the
// mirrored view ray through the depth image until it passes behind a
// surface, and take that surface's colour, blurred by roughness. Where the
// ray leaves the screen or finds nothing, the probes stand in (their
// irradiance in the mirror direction, / PI, as a soft environment).
precision highp float;

const float PI = 3.14159265358979;
const int MARCH = 32;
const int REFINE = 5;
const float PROBE_INNER = 6.0;
const float PROBE_TILE = 8.0;

uniform sampler2D u_src0;   // direct light (exposed)
uniform sampler2D u_src1;   // specular reflectance rgb, roughness a
uniform sampler2D u_src2;   // depth
uniform sampler2D u_src3;   // ambient occlusion (r)
uniform sampler2D u_src4;   // diffuse indirect light (exposed)
uniform mat4 u_invViewProj; // clip -> world
uniform mat4 u_viewProj;    // world -> clip
uniform vec4 u_eye;
uniform vec4 u_gi;          // y AO radius (0 = off), z march distance (m), w reflections on
uniform vec4 u_pass;        // zw: one pixel in uv
uniform float u_exposure;   // nits -> pixel value
uniform float u_ambient;    // lux where no probe reaches
uniform vec4 u_probeOrigin;
uniform vec4 u_probeSpacing;
uniform vec4 u_probeCounts;
uniform sampler2D u_probes;

out vec4 o_color;

vec3 world_at(vec2 uv) {
  float depth = textureLod(u_src2, uv, 0.0).r;
  vec4 w = u_invViewProj * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
  return w.xyz / w.w;
}

vec3 normal_at(vec2 uv, vec3 p) {
  vec2 px = u_pass.zw;
  vec3 r = world_at(uv + vec2(px.x, 0.0)) - p;
  vec3 l = p - world_at(uv - vec2(px.x, 0.0));
  vec3 u = world_at(uv + vec2(0.0, px.y)) - p;
  vec3 d = p - world_at(uv - vec2(0.0, px.y));
  vec3 n = normalize(cross(dot(r, r) < dot(l, l) ? r : l, dot(u, u) < dot(d, d) ? u : d));
  return dot(n, u_eye.xyz - p) < 0.0 ? -n : n;
}

// --- The probes, as in pbr.frag (probes.rs `Probes::irradiance`). ---
vec2 oct_encode(vec3 d) {
  d /= abs(d.x) + abs(d.y) + abs(d.z);
  vec2 p = d.xy;
  if (d.z < 0.0) p = (1.0 - abs(p.yx)) * vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
  return p;
}

vec4 probe_texel(float i, vec3 d, float part) {
  vec2 size = vec2(textureSize(u_probes, 0));
  float cols = u_probeSpacing.w;
  vec2 tile = vec2(mod(i, cols), floor(i / cols)) * PROBE_TILE;
  tile.y += part * size.y * 0.5;
  vec2 px = tile + 1.0 + (oct_encode(d) * 0.5 + 0.5) * PROBE_INNER;
  return textureLod(u_probes, px / size, 0.0);
}

bool probe_covers(vec3 x) {
  if (u_probeCounts.w < 0.5) return false;
  vec3 lo = u_probeOrigin.xyz - 0.5 * u_probeSpacing.xyz;
  vec3 hi = u_probeOrigin.xyz + (u_probeCounts.xyz - 0.5) * u_probeSpacing.xyz;
  return all(greaterThanEqual(x, lo - 1e-4)) && all(lessThanEqual(x, hi + 1e-4));
}

vec3 probe_irradiance(vec3 x, vec3 n) {
  vec3 biased = x + n * u_probeOrigin.w;
  vec3 counts = u_probeCounts.xyz;
  vec3 c = clamp((biased - u_probeOrigin.xyz) / u_probeSpacing.xyz, vec3(0.0), counts - 1.0);
  vec3 base = clamp(floor(c), vec3(0.0), counts - 2.0);
  vec3 alpha = clamp(c - base, 0.0, 1.0);
  vec3 sum = vec3(0.0);
  float total = 0.0;
  for (int k = 0; k < 8; k++) {
    vec3 off = vec3(float(k & 1), float((k >> 1) & 1), float((k >> 2) & 1));
    vec3 g = base + off;
    float idx = g.x + counts.x * (g.y + counts.y * g.z);
    vec3 probe = u_probeOrigin.xyz + g * u_probeSpacing.xyz;
    vec3 tri = mix(1.0 - alpha, alpha, off);
    vec3 toProbe = probe - x;
    float lt = length(toProbe);
    vec3 dirTo = lt > 1e-9 ? toProbe / lt : n;
    float facing = (dot(dirTo, n) + 1.0) * 0.5;
    float w = facing * facing + 0.2;
    vec3 fromProbe = biased - probe;
    float d = length(fromProbe);
    if (d > 1e-9) {
      vec2 m = probe_texel(idx, fromProbe / d, 1.0).rg;
      if (d > m.x) {
        float variance = abs(m.y - m.x * m.x);
        float gap = d - m.x;
        float cheb = variance / max(variance + gap * gap, 1e-12);
        w *= max(cheb * cheb * cheb, 0.05);
      }
    }
    if (w < 0.2) w = w * w * w / 0.04;
    w = max(w * tri.x * tri.y * tri.z, 0.0);
    sum += w * probe_texel(idx, n, 0.0).rgb;
    total += w;
  }
  return total > 1e-12 ? sum / total : vec3(0.0);
}
// --- end of the probes ---

// What the surface at uv sends toward us: its direct light plus its
// occluded diffuse indirect light.
vec3 lit_at(vec2 uv) {
  float ao = u_gi.y > 0.0 ? textureLod(u_src3, uv, 0.0).r : 1.0;
  return textureLod(u_src0, uv, 0.0).rgb + textureLod(u_src4, uv, 0.0).rgb * ao;
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  vec4 light = textureLod(u_src0, uv, 0.0);
  vec4 surface = textureLod(u_src1, uv, 0.0);
  float depth = textureLod(u_src2, uv, 0.0).r;
  float ao = u_gi.y > 0.0 ? textureLod(u_src3, uv, 0.0).r : 1.0;
  vec3 color = light.rgb + textureLod(u_src4, uv, 0.0).rgb * ao;
  if (depth >= 1.0 || max(surface.r, max(surface.g, surface.b)) <= 0.0) {
    o_color = vec4(color, light.a);
    return;
  }
  vec3 p = world_at(uv);
  vec3 n = normal_at(uv, p);
  vec3 v = normalize(u_eye.xyz - p);
  float rough = surface.a;
  float nv = clamp(dot(n, v), 0.0, 1.0);
  vec3 r = reflect(-v, n);

  // The probes' stand-in: the light arriving around the mirror direction.
  vec3 e = probe_covers(p) ? probe_irradiance(p, r) : vec3(u_ambient);
  vec3 reflected = e / PI * u_exposure;

  if (u_gi.w > 0.5 && rough < 0.6) {
    float far = u_gi.z;
    float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    vec3 o = p + n * 0.02;
    float before = 0.0;
    float hitT = -1.0;
    for (int i = 0; i < MARCH; i++) {
      // Steps grow with distance: fine near the surface, coarse far away.
      float s = (float(i) + jitter) / float(MARCH);
      float t = far * s * s;
      vec3 q = o + r * t;
      vec4 c = u_viewProj * vec4(q, 1.0);
      if (c.w <= 0.0) break;
      vec2 quv = c.xy / c.w * 0.5 + 0.5;
      if (any(lessThan(quv, vec2(0.0))) || any(greaterThan(quv, vec2(1.0)))) break;
      if (textureLod(u_src2, quv, 0.0).r < 1.0) {
        float behind = length(q - u_eye.xyz) - length(world_at(quv) - u_eye.xyz);
        if (behind > 0.0 && behind < 0.15 + 0.08 * t) {
          // Bisect between the last step in front and this one.
          float lo = before;
          float hi = t;
          for (int k = 0; k < REFINE; k++) {
            float mid = 0.5 * (lo + hi);
            vec3 m = o + r * mid;
            vec4 mc = u_viewProj * vec4(m, 1.0);
            vec2 muv = mc.xy / mc.w * 0.5 + 0.5;
            if (length(m - u_eye.xyz) > length(world_at(muv) - u_eye.xyz)) hi = mid; else lo = mid;
          }
          hitT = hi;
          break;
        }
      }
      before = t;
    }
    if (hitT > 0.0) {
      vec4 hc = u_viewProj * vec4(o + r * hitT, 1.0);
      vec2 huv = hc.xy / hc.w * 0.5 + 0.5;
      // Rougher surfaces, and longer rays, blur what they reflect.
      vec2 blur = rough * hitT * 0.06 / max(hc.w, 1e-3) * vec2(u_pass.z / u_pass.w, 1.0);
      vec3 seen = lit_at(huv) * 0.4
        + (lit_at(huv + vec2(blur.x, 0.0)) + lit_at(huv - vec2(blur.x, 0.0))
         + lit_at(huv + vec2(0.0, blur.y)) + lit_at(huv - vec2(0.0, blur.y))) * 0.15;
      // Trust the hit less near the screen's edge, near the march's end,
      // and on rougher surfaces.
      vec2 edge = min(huv, 1.0 - huv);
      float trust = smoothstep(0.0, 0.08, min(edge.x, edge.y))
        * (1.0 - smoothstep(0.7 * far, far, hitT))
        * (1.0 - smoothstep(0.35, 0.6, rough));
      reflected = mix(reflected, seen, trust);
    }
  }

  // Specular occlusion (Lagarde): a crevice hides its reflections too.
  float so = clamp(pow(nv + ao, exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);
  color += surface.rgb * reflected * so;
  o_color = vec4(color, light.a);
}
