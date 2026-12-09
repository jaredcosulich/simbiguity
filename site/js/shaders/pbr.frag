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
uniform vec4 u_surface;     // x roughness, y metallic, z transmission, w ior
uniform vec4 u_coat;        // x clearcoat, y clearcoat_roughness, z anisotropy, w anisotropy_rotation
uniform vec4 u_sheen;       // rgb sheen_color, w sheen_roughness
uniform vec4 u_film;        // x has_fresnel_lut, y film_thickness_nm, z film_max_thickness_nm, w film_variation_nm
uniform vec4 u_subsurface;  // xyz Burley d (m), w thickness/enable (0=off, <0=back-face depth, >0=constant m)
uniform vec4 u_snow;        // x coverage (0=off), y snow_albedo, z glint_strength, w mask_from_mr_r
uniform vec4 u_eye;
uniform float u_emissive;
uniform float u_exposure;   // nits -> pixel value
uniform float u_ambient;    // even all-around light, lux
uniform float u_linearOut;  // 1: write linear light for the tone-map pass; 0: encode for the screen
// Per light, four vec4s (see Command::SetLights in commands.rs):
//   [0] position.xyz (sun: direction toward it), kind 0 sun / 1 point / 2 spot / 3 projector
//   [1] colour.rgb, intensity (sun: lux, else candela)
//   [2] spot or projector axis.xyz, range (0 = none)
//   [3] spot: cos(outer), cos(inner), shadow slot + 1
//       projector: tan(half-width), tan(half-height), shadow slot + 1, blur
uniform vec4 u_lights[32];
uniform int u_lightCount;
// The picture a projector light throws (Command::BindProjector; white when
// none). crates/simbiguity-render/src/projector.rs is the CPU reference.
uniform sampler2D u_projMap;
// 2D volumetric cloud shadow transmittance map (Command::BindCloudShadow,
// shares unit 12 with u_projMap; neutral white when clouds are inactive).
uniform sampler2D u_cloudShadowMap;
uniform vec4 u_cloudShadow; // xy anchor xz, z inv_span, w active (>0.5)
// Precomputed 32x32 GGX directional-albedo table E_ss(nv, roughness)
// generated in Rust (brdf.rs `multiscatter_lut`, Command::BindLut).
uniform sampler2D u_essLut;
// Precomputed spectral conductor (64x1) or Airy thin-film (32x128) Fresnel
// lookup texture generated in Rust (`metal_fresnel_lut` / `thin_film_lut`,
// Command::BindFresnelLut, unit 14). Unit 14 also carries the back-face
// eye-distance target for thin-object SSS when u_subsurface.w < 0.
uniform sampler2D u_fresnelLut;
// Normalised linear height map for parallax occlusion mapping (unit 11,
// Command::BindHeightMap; white = flat top crest when none).
uniform sampler2D u_heightMap;
uniform float u_parallax;
uniform float u_transmissionDiffuse;
// Textures (Command::BindTextures; an empty slot is a neutral 1x1):
// colour (sRGB, decoded to linear by the GPU), metal/rough (R ambient
// occlusion, G roughness, B metalness, glTF ORM layout) and a tangent-space
// normal map. Each multiplies the material's own value.
uniform sampler2D u_albedoMap;
uniform sampler2D u_metalRoughMap;
uniform sampler2D u_normalMap;
uniform vec4 u_uvScale;     // xy repeats, z normal-map strength, w multiscatter (1 = on)
// Shadows (crates/simbiguity-render/src/shadow.rs). A light whose packed
// word [3].z is s + 1 reads shadow slot s: a flat map of distances
// (u_shadowS, through u_shadowMat[s]) for the sun and spot lamps, or a cube
// of them (u_shadowCubeS, by direction) for a point bulb. Per slot:
// u_shadowParams = texel size (m; at 1 m for perspective maps), light size
// (m; tan of angular radius for the sun), kind (0 sun, 1 spot, 2 point),
// pixels across.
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
// Irradiance probes (crates/simbiguity-render/src/probes.rs,
// Probes::uniforms and Probes::write_texels). One atlas: per probe an
// 8x8 tile (6x6 octahedral texels inside a wrapped border), irradiance
// (lux) in the top half and (mean, mean^2) distance in the bottom half.
uniform vec4 u_probeOrigin;   // first probe xyz, normal bias w
uniform vec4 u_probeSpacing;  // spacing xyz, tiles per row w
uniform vec4 u_probeCounts;   // probes per axis xyz, on w
uniform sampler2D u_probes;
// x: 1 = the screen-space passes run, so write indirect light to its own
// images (o_surface, o_indirect) instead of adding it here.
uniform vec4 u_gi;

// shadow.rs constants.
const float MAX_FILTER_TEXELS = 24.0;
const float BIAS_CONSTANT = 0.5;
const float BIAS_SLOPE = 1.0;
const float MAX_SLOPE = 4.0;
const float NEAR = 0.02;
const float NOTHING = 1.0e30;
const vec2 POISSON[16] = vec2[16](
  vec2(-0.942016, -0.399062), vec2(0.945586, -0.768907), vec2(-0.094184, -0.929389), vec2(0.344959, 0.293878),
  vec2(-0.915886, 0.457714), vec2(-0.815442, -0.879125), vec2(-0.382775, 0.276768), vec2(0.974844, 0.756484),
  vec2(0.443233, -0.975116), vec2(0.537430, -0.473734), vec2(-0.264969, -0.418930), vec2(0.791975, 0.190909),
  vec2(-0.241888, 0.997065), vec2(-0.814100, 0.914376), vec2(0.199841, 0.786414), vec2(0.143832, -0.141008));

in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_tangent;
in vec4 v_tint;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
// A GI scene target's images (pipeline.rs): specular reflectance rgb +
// roughness a, and the diffuse indirect light (exposed).
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

const float PROBE_INNER = 6.0;
const float PROBE_TILE = 8.0;

// probes.rs `oct_encode`.
vec2 oct_encode(vec3 d) {
  d /= abs(d.x) + abs(d.y) + abs(d.z);
  vec2 p = d.xy;
  if (d.z < 0.0) p = (1.0 - abs(p.yx)) * vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
  return p;
}

// Probe `i`'s tile toward direction d: irradiance (part 0) or distances
// (part 1), filtered by the GPU across the tile's wrapped border.
vec4 probe_texel(float i, vec3 d, float part) {
  vec2 size = vec2(textureSize(u_probes, 0));
  float cols = u_probeSpacing.w;
  vec2 tile = vec2(mod(i, cols), floor(i / cols)) * PROBE_TILE;
  tile.y += part * size.y * 0.5;
  vec2 px = tile + 1.0 + (oct_encode(d) * 0.5 + 0.5) * PROBE_INNER;
  return textureLod(u_probes, px / size, 0.0);
}

// probes.rs `ProbeGrid::coverage`: is x in the room the probes look after?
bool probe_covers(vec3 x) {
  if (u_probeCounts.w < 0.5) return false;
  vec3 lo = u_probeOrigin.xyz - 0.5 * u_probeSpacing.xyz;
  vec3 hi = u_probeOrigin.xyz + (u_probeCounts.xyz - 0.5) * u_probeSpacing.xyz;
  return all(greaterThanEqual(x, lo - 1e-4)) && all(lessThanEqual(x, hi + 1e-4));
}

// probes.rs `Probes::irradiance`: the eight probes around x, weighted by
// trilinear closeness, facing and Chebyshev visibility. Lux.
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

// screen_gi.rs `env_brdf`: specular reflectance under even surroundings.
vec3 env_brdf(vec3 f0, float roughness, float nv) {
  const vec4 c0 = vec4(-1.0, -0.0275, -0.572, 0.022);
  const vec4 c1 = vec4(1.0, 0.0425, 1.04, -0.04);
  vec4 r = roughness * c0 + c1;
  float a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
  vec2 ab = vec2(-1.04, 1.04) * a004 + r.zw;
  return clamp(f0 * ab.x + ab.y, 0.0, 1.0);
}

// brdf.rs `ggx_d`.
float ggx_d(float nh, float a) {
  float a2 = a * a;
  float d = nh * nh * (a2 - 1.0) + 1.0;
  return a2 / (PI * d * d);
}

// brdf.rs `visibility`.
float visibility(float nv, float nl, float a) {
  float a2 = a * a;
  float gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
  float gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
  return 0.5 / (gv + gl);
}

// brdf.rs `schlick_f`.
vec3 schlick_f(vec3 f0, float vh) {
  float x = clamp(1.0 - vh, 0.0, 1.0);
  float x5 = x * x * x * x * x;
  return f0 + (1.0 - f0) * x5;
}

// brdf.rs `clearcoat_lobe`: returns vec2(lobe, Fc).
vec2 clearcoat_lobe(float nv, float nl, float nh, float vh, float coat, float coatRough) {
  float c = clamp(coat, 0.0, 1.0);
  if (c <= 0.0 || nv <= 0.0 || nl <= 0.0) return vec2(0.0);
  float r = clamp(coatRough, MIN_ROUGHNESS, 1.0);
  float a = r * r;
  float d = ggx_d(nh, a);
  float v = visibility(nv, nl, a);
  float f = schlick_f(vec3(DIELECTRIC_F0), vh).x * c;
  return vec2(d * v * f, f);
}

// brdf.rs `charlie_d`: inverted-Gaussian microfacet distribution for sheen.
float charlie_d(float nh, float sheenRough) {
  float a = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
  float invA = 1.0 / a;
  float sin2h = max(1.0 - nh * nh, 0.0);
  if (sin2h <= 0.0) return 0.0;
  return (2.0 + invA) * pow(sin2h, invA * 0.5) / (2.0 * PI);
}

// brdf.rs `neubelt_v`: smooth cloth visibility term.
float neubelt_v(float nv, float nl) {
  if (nv <= 0.0 || nl <= 0.0) return 0.0;
  float denom = 4.0 * (nl + nv - nl * nv);
  return denom > 0.0 ? 1.0 / denom : 0.0;
}

// brdf.rs `sheen_albedo_approx`.
float sheen_albedo_approx(float nx, float sheenRough) {
  float c = clamp(nx, 0.0, 1.0);
  float g = 1.0 - c;
  float r = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
  return (0.08 + 0.36 * g * g * g) * (0.4 + 0.6 * r);
}

// brdf.rs `aniso_alphas`.
vec2 aniso_alphas(float a, float aniso) {
  float k = clamp(aniso, -1.0, 1.0);
  float fl = MIN_ROUGHNESS * MIN_ROUGHNESS;
  return vec2(max(a * (1.0 + k), fl), max(a * (1.0 - k), fl));
}

// brdf.rs `ggx_d_aniso`.
float ggx_d_aniso(float nh, float th, float bh, float at, float ab) {
  float a2 = at * ab;
  float x = ab * th;
  float y = at * bh;
  float z = a2 * nh;
  float d = x * x + y * y + z * z;
  return d > 0.0 ? (a2 * a2 * a2) / (PI * d * d) : 0.0;
}

// brdf.rs `smith_v_aniso`.
float smith_v_aniso(float nv, float nl, float tv, float bv, float tl, float bl, float at, float ab) {
  float atv = at * tv;
  float abv = ab * bv;
  float atl = at * tl;
  float abl = ab * bl;
  float gv = nl * sqrt(atv * atv + abv * abv + nv * nv);
  float gl = nv * sqrt(atl * atl + abl * abl + nl * nl);
  float denom = gv + gl;
  return denom > 0.0 ? 0.5 / denom : 0.0;
}

// brdf.rs `sample_multiscatter_lut`: 32x32 texel-centre-aligned lookup.
float sample_ess_lut(float nv, float rough) {
  vec2 uv = (vec2(clamp(nv, 0.0, 1.0), clamp(rough, 0.0, 1.0)) * 31.0 + 0.5) / 32.0;
  return max(textureLod(u_essLut, uv, 0.0).r, 1e-4);
}

// brdf.rs `multiscatter_scale`: Kulla & Conty (2017) energy compensation.
vec3 multiscatter_scale(vec3 f0, float ess) {
  float e = clamp(ess, 1e-4, 1.0);
  return 1.0 + f0 * (1.0 / e - 1.0);
}

// screen_gi.rs `env_brdf_clearcoat`: split-sum reflectance with clearcoat.
vec4 env_brdf_clearcoat(vec3 f0, float rough, float nv, float coat, float coatRough) {
  vec3 base = env_brdf(f0, rough, nv);
  float c = clamp(coat, 0.0, 1.0);
  if (c <= 0.0) return vec4(base, 0.0);
  float coatSpec = env_brdf(vec3(DIELECTRIC_F0), coatRough, nv).x * c;
  float fc = schlick_f(vec3(DIELECTRIC_F0), nv).x * c;
  return vec4(clamp(base * (1.0 - fc) + coatSpec, 0.0, 1.0), fc);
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

// The colour a projector at lp, looking along axis with half-angle tangents
// tw and th, throws onto world point x (projector.rs `picture_coords`): the
// picture's texel there, averaged over a disc of radius `blur` (a fraction
// of the picture's width), or black outside the picture or behind it.
vec3 projected(vec3 lp, vec3 axis, float tw, float th, float blur, vec3 x) {
  vec3 right = normalize(cross(axis, vec3(0.0, 1.0, 0.0)));
  vec3 up = cross(right, axis);
  vec3 q = x - lp;
  float z = dot(q, axis);
  if (z <= 0.0) return vec3(0.0);
  vec2 uv = 0.5 + 0.5 * vec2(dot(q, right) / (z * tw), dot(q, up) / (z * th));
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return vec3(0.0);
  if (blur <= 0.0) return texture(u_projMap, uv).rgb;
  // Centre plus two rings of six: a cheap disc blur. The disc is round on
  // the wall, so its height in uv is scaled by the picture's aspect.
  vec2 r = vec2(blur, blur * tw / th);
  vec3 sum = texture(u_projMap, uv).rgb;
  for (int k = 0; k < 6; k++) {
    float a = float(k) * 1.0471976;
    vec2 d = vec2(cos(a), sin(a));
    sum += texture(u_projMap, uv + d * r * 0.5).rgb;
    sum += texture(u_projMap, uv + vec2(cos(a + 0.5236), sin(a + 0.5236)) * r).rgb;
  }
  return sum / 13.0;
}

float dielectric_f0(float ior) {
  float n = ior > 1.0 ? ior : 1.5;
  float r = (n - 1.0) / (n + 1.0);
  return r * r;
}

// brdf.rs `sample_fresnel_lut`: texel-centre-aligned 1D metal or 2D thin-film lookup.
vec3 sample_fresnel_lut(float cosTheta, float filmV) {
  vec2 sz = vec2(textureSize(u_fresnelLut, 0));
  float u = (clamp(cosTheta, 0.0, 1.0) * (sz.x - 1.0) + 0.5) / sz.x;
  float v = sz.y > 1.5
    ? (clamp(filmV, 0.0, 1.0) * (sz.y - 1.0) + 0.5) / sz.y
    : 0.5;
  return textureLod(u_fresnelLut, vec2(u, v), 0.0).rgb;
}

// Normalised thickness coordinate [0, 1] for 2D thin-film LUTs, optionally
// modulated across the surface for soap bubbles and oil-on-water films.
float effective_film_v(vec2 uv, vec3 n) {
  float d = u_film.y;
  if (u_film.w > 0.0) {
    float wave = 0.55 * sin(uv.x * 12.56637 + uv.y * 6.28318)
               + 0.45 * cos(uv.y * 9.42478 - uv.x * 6.28318);
    float drain = 0.5 * (1.0 - clamp(n.y, -1.0, 1.0));
    d = max(0.0, d + u_film.w * (0.6 * wave + 0.8 * (drain - 0.5)));
  }
  float maxD = max(u_film.z, 1.0);
  return clamp(d / maxD, 0.0, 1.0);
}

vec3 eval_fresnel(vec3 f0, float cosTheta, float filmV) {
  if (u_film.x > 0.5) {
    return sample_fresnel_lut(cosTheta, filmV);
  }
  return schlick_f(f0, cosTheta);
}

// brdf.rs `diffuse_transmission`: thin-surface back-lit diffuse BTDF * cos.
vec3 diffuse_transmission(vec3 albedoT, float nl) {
  float back = max(-nl, 0.0);
  if (back <= 0.0) return vec3(0.0);
  return clamp(albedoT, 0.0, 1.0) * (back / PI);
}

// brdf.rs `brdf_in_frame`, split into diffuse and specular+coat+sheen lobes
// so subsurface scattering can blur only the diffuse lighting while keeping
// surface specular highlights crisp (Jimenez et al. 2015).
void brdf_split(
  vec3 n, vec3 t, vec3 b, vec3 v, vec3 l, vec3 color, float r, float a,
  float metallic, float ior, float transmission, vec3 ms, float filmV,
  out vec3 outDiff, out vec3 outSpec
) {
  outDiff = vec3(0.0);
  outSpec = vec3(0.0);
  float nv = dot(n, v);
  float nl = dot(n, l);
  if (nv <= 0.0 || nl <= 0.0) return;
  vec3 vl = v + l;
  float vl2 = dot(vl, vl);
  if (vl2 < 1e-10) return;
  vec3 h = vl * inversesqrt(vl2);
  float nh = clamp(dot(n, h), 0.0, 1.0);
  float vh = clamp(dot(v, h), 0.0, 1.0);
  float df0 = dielectric_f0(ior);
  vec3 f0 = df0 * (1.0 - metallic) + color * metallic;
  vec3 F = eval_fresnel(f0, vh, filmV);
  float dv;
  if (u_coat.z != 0.0) {
    vec2 ab = aniso_alphas(a, u_coat.z);
    dv = ggx_d_aniso(nh, dot(t, h), dot(b, h), ab.x, ab.y)
      * smith_v_aniso(nv, nl, dot(t, v), dot(b, v), dot(t, l), dot(b, l), ab.x, ab.y);
  } else {
    dv = ggx_d(nh, a) * visibility(nv, nl, a);
  }
  vec3 diffuse = color * (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(u_transmissionDiffuse, 0.0, 1.0)) / PI;
  outDiff = (1.0 - F) * diffuse;
  outSpec = dv * F * ms;

  vec3 sheen = clamp(u_sheen.rgb, 0.0, 1.0);
  float sheenMax = max(sheen.r, max(sheen.g, sheen.b));
  if (sheenMax > 0.0) {
    float sr = clamp(u_sheen.w, MIN_ROUGHNESS, 1.0);
    float sv = charlie_d(nh, sr) * neubelt_v(nv, nl);
    float eS = max(sheen_albedo_approx(nv, sr), sheen_albedo_approx(nl, sr));
    float atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    outDiff *= atten;
    outSpec = outSpec * atten + sheen * sv;
  }

  if (u_coat.x > 0.0) {
    vec2 cc = clearcoat_lobe(nv, nl, nh, vh, u_coat.x, u_coat.y);
    outDiff *= (1.0 - cc.y);
    outSpec = outSpec * (1.0 - cc.y) + vec3(cc.x);
  }
}

// brdf.rs `brdf_in_frame`.
vec3 brdf(vec3 n, vec3 t, vec3 b, vec3 v, vec3 l, vec3 color, float r, float a, float metallic, float ior, float transmission, vec3 ms, float filmV) {
  vec3 diff;
  vec3 spec;
  brdf_split(n, t, b, v, l, color, r, a, metallic, ior, transmission, ms, filmV, diff, spec);
  return diff + spec;
}

vec3 srgb(vec3 c) {
  c = clamp(c, 0.0, 1.0);
  return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
}

// Fixed-step Parallax Occlusion Mapping: marches the view ray through the
// tangent-space height field (1 = crest, 0 = trough) and linearly interpolates
// the crossing between the last two layers so grooves and grout show real depth.
const int POM_STEPS = 8;
vec2 parallax_uv(vec2 uv, vec3 n, vec3 v) {
  if (u_parallax <= 0.0) return uv;
  vec3 t = v_tangent.xyz - n * dot(n, v_tangent.xyz);
  if (dot(t, t) < 1e-12) return uv;
  t = normalize(t);
  vec3 b = cross(n, t) * (v_tangent.w < 0.0 ? -1.0 : 1.0);
  vec3 vts = vec3(dot(v, t), dot(v, b), max(dot(v, n), 0.25));
  vec2 maxOff = (vts.xy / vts.z) * u_parallax;
  vec2 dUv = maxOff / float(POM_STEPS);
  float dLayer = 1.0 / float(POM_STEPS);
  float curLayer = 0.0;
  vec2 curUv = uv;
  float curDepth = 1.0 - textureLod(u_heightMap, curUv, 0.0).r;
  for (int i = 0; i < POM_STEPS; i++) {
    if (curLayer >= curDepth) break;
    curUv -= dUv;
    curDepth = 1.0 - textureLod(u_heightMap, curUv, 0.0).r;
    curLayer += dLayer;
  }
  vec2 prevUv = curUv + dUv;
  float afterDepth = curDepth - curLayer;
  float beforeDepth = (1.0 - textureLod(u_heightMap, prevUv, 0.0).r) - (curLayer - dLayer);
  float denom = afterDepth - beforeDepth;
  float weight = abs(denom) > 1e-5 ? clamp(afterDepth / denom, 0.0, 1.0) : 0.0;
  return mix(curUv, prevUv, weight);
}

// Sparse ice-crystal facet sparkle for snow-covered surfaces: hashes a
// world-space micro-grid cell to a jittered crystal normal and fires a crisp
// specular glint when the half-vector h aligns with the facet.
vec3 snow_hash3(vec3 p) {
  p = fract(p * vec3(0.1031, 0.1030, 0.0973));
  p += dot(p, p.yxz + 33.33);
  return fract((p.xxy + p.yxx) * p.zyx);
}

float snow_glint(vec3 worldPos, vec3 n, vec3 v, vec3 l, float strength) {
  if (strength <= 0.0) return 0.0;
  if (dot(n, l) <= 0.0 || dot(n, v) <= 0.0) return 0.0;
  vec3 h = normalize(v + l);
  vec3 cell = floor(worldPos * 72.0);
  vec3 rnd = snow_hash3(cell);
  vec3 facet = normalize(n + (rnd - 0.5) * 0.72);
  float align = max(dot(facet, h), 0.0);
  float sparkle = smoothstep(0.9945, 0.9994, align);
  float sparse = step(0.45, rnd.x);
  return sparkle * sparkle * sparse * strength;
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

// The distance slot s's map stores in the direction of world point q from
// a light at (or, for the sun, toward) lp; NOTHING when q is off the map.
// Samplers cannot be indexed by a variable in GLSL ES 3.00, hence the ifs.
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

// shadow.rs `slope` and `depth_bias`.
float slope_of(float nl) {
  float c = clamp(nl, 0.05, 1.0);
  return min(sqrt(1.0 - c * c) / c, MAX_SLOPE);
}

// shadow.rs `penumbra_width`.
float penumbra_width(float size, float receiver, float blocker, bool sun) {
  float gap = max(receiver - blocker, 0.0);
  return sun ? size * gap : size * gap / max(blocker, NEAR);
}

// How much of light lp (kind from the slot) reaches world point x with
// normal n, from 0 (shadowed) to 1 (lit), through shadow slot s.
// 1. Blocker search: average the distances of whatever lies nearer the
//    light than the surface, over a disc as wide as the softest penumbra.
// 2. Percentage-closer filtering: the fraction of comparisons that pass,
//    over a disc as wide as the penumbra those blockers cast.
// Each sample follows the tilted surface (shadow.rs `receiver_depth_at`)
// rather than comparing against one flat depth.
float shadow_factor(int s, vec3 x, vec3 n, vec3 l, vec3 lp) {
  vec4 prm = u_shadowParams[s];
  int kind = int(prm.z + 0.5);
  bool sun = kind == 0;
  if (sun) lp = normalize(lp);
  float texel = sun ? prm.x : prm.x * length(lp - x);
  float nl = clamp(dot(n, l), 0.0, 1.0);
  // Normal offset: look the point up one texel off its surface, so the
  // surface's own texel cannot shadow it.
  vec3 p = x + n * texel;
  float dr = sun ? -dot(p, lp) : length(p - lp);
  float bias = texel * (BIAS_CONSTANT + BIAS_SLOPE * slope_of(nl));
  float follow = 1.0 / max(nl, 1.0 / sqrt(1.0 + MAX_SLOPE * MAX_SLOPE));
  // Two directions across the light's rays.
  vec3 ray = -l;
  vec3 ta = normalize(cross(ray, abs(ray.y) < 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
  vec3 tb = cross(ray, ta);
  // Turn the disc by a per-pixel angle so neighbours sample differently;
  // the eye averages the grain into a smooth edge rather than bands.
  float ang = 6.2831853 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
  mat2 rot = mat2(cos(ang), sin(ang), -sin(ang), cos(ang));

  float size = prm.y;
  float limit = MAX_FILTER_TEXELS * texel;
  float search = clamp(sun ? size * 4.0 : size * 3.0, texel, limit);
  float sum = 0.0;
  float found = 0.0;
  for (int i = 0; i < 16; i++) {
    vec2 o = rot * POISSON[i] * search;
    vec3 off = ta * o.x + tb * o.y;
    float d = stored(s, kind, p + off, lp);
    if (d < dr + dot(off, n) * follow - bias) {
      sum += d;
      found += 1.0;
    }
  }
  if (found == 0.0) return 1.0;
  float radius = clamp(penumbra_width(size, dr, sum / found, sun), texel, limit);
  float lit = 0.0;
  for (int i = 0; i < 16; i++) {
    vec2 o = rot * POISSON[i] * radius;
    vec3 off = ta * o.x + tb * o.y;
    float d = stored(s, kind, p + off, lp);
    lit += d < dr + dot(off, n) * follow - bias ? 0.0 : 1.0;
  }
  return lit / 16.0;
}

void main() {
  vec3 n = normalize(v_normal);
  vec3 v = normalize(u_eye.xyz - v_world);
  // A face seen from behind (thin wall) shades as its front.
  if (dot(n, v) < 0.0) n = -n;
  vec2 uv = parallax_uv(v_uv * u_uvScale.xy, n, v);
  n = mapped_normal(n, uv);
  // Orthonormal tangent frame for directional anisotropy (rotated by u_coat.w).
  vec3 t = v_tangent.xyz - n * dot(n, v_tangent.xyz);
  if (dot(t, t) < 1e-12) {
    vec3 helper = abs(n.x) < 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0);
    t = normalize(cross(n, helper));
  } else {
    t = normalize(t);
  }
  vec3 b = cross(n, t) * (v_tangent.w < 0.0 ? -1.0 : 1.0);
  if (u_coat.w != 0.0) {
    float cr = cos(u_coat.w);
    float sr = sin(u_coat.w);
    vec3 tr = t * cr + b * sr;
    b = b * cr - t * sr;
    t = tr;
  }

  vec3 color = u_color.rgb * v_tint.rgb * texture(u_albedoMap, uv).rgb;
  vec4 mr = texture(u_metalRoughMap, uv);
  float ao = (u_snow.x > 0.0 && u_snow.w > 0.5) ? 1.0 : mr.r;
  float r = clamp(u_surface.x * mr.g, MIN_ROUGHNESS, 1.0);
  float a = r * r;
  float metallic = clamp(u_surface.y * mr.b, 0.0, 1.0);
  float transmission = clamp(u_surface.z, 0.0, 1.0);
  float ior = u_surface.w > 0.0 ? u_surface.w : 1.5;

  // Coverage-blended snow layer (masks uploaded from Rust in u_metalRoughMap.r
  // when u_snow.w > 0.5, or uniform coverage u_snow.x otherwise).
  float snowCov = 0.0;
  if (u_snow.x > 0.0) {
    float mask = u_snow.w > 0.5 ? mr.r : 1.0;
    snowCov = clamp(u_snow.x * mask, 0.0, 1.0);
    if (snowCov > 0.0) {
      float sAlb = clamp(u_snow.y, 0.45, 0.95);
      vec3 snowColor = vec3(sAlb * 0.96, sAlb * 0.99, min(sAlb * 1.03, 0.97));
      float snowRough = mix(0.68, 0.84, clamp((sAlb - 0.50) / 0.35, 0.0, 1.0));
      color = mix(color, snowColor, snowCov);
      r = mix(r, snowRough, snowCov);
      a = r * r;
      metallic = mix(metallic, 0.0, snowCov);
      transmission = mix(transmission, 0.0, snowCov);
      ior = mix(ior, 1.309, snowCov);
    }
  }

  // Indirect light. Without probes (brdf.rs `ambient`): an even glow of
  // radiance u_ambient / PI, returned diffusely and, through Fresnel at the
  // view angle, as a mirror. Inside a probe grid the probes give the light
  // arriving around the normal instead, and the mirror part uses the
  // split-sum reflectance (screen_gi.rs `env_brdf` / `env_brdf_clearcoat`).
  float df0 = dielectric_f0(ior);
  vec3 f0 = df0 * (1.0 - metallic) + color * metallic;
  float nv = clamp(dot(n, v), 0.0, 1.0);
  float filmV = effective_film_v(v_uv, n);
  vec3 ms = u_uvScale.w > 0.5 ? multiscatter_scale(f0, sample_ess_lut(nv, r)) : vec3(1.0);
  vec3 fv = eval_fresnel(f0, nv, filmV);
  bool probed = probe_covers(v_world);
  vec3 irradiance = probed ? probe_irradiance(v_world, n) : vec3(u_ambient);
  vec3 spec;
  float coatFc = 0.0;
  if (probed) {
    vec4 eb = env_brdf_clearcoat(f0, r, nv, u_coat.x, u_coat.y);
    spec = clamp(eb.rgb * ms, 0.0, 1.0);
    coatFc = eb.a;
  } else {
    spec = fv;
  }
  vec3 diffuseIndirect = (1.0 - fv) * color * (1.0 - metallic) * (1.0 - transmission) * irradiance * ao / PI;
  if (snowCov > 0.0) {
    // Cool sky-scattered subsurface fill in snow shadows.
    diffuseIndirect += vec3(0.07, 0.13, 0.22) * color * snowCov * irradiance * ao / PI;
  }
  // Sheen and clearcoat indirect layers (brdf.rs `ambient`).
  vec3 sheenColor = clamp(u_sheen.rgb, 0.0, 1.0);
  float sheenMax = max(sheenColor.r, max(sheenColor.g, sheenColor.b));
  if (sheenMax > 0.0) {
    float sr = clamp(u_sheen.w, MIN_ROUGHNESS, 1.0);
    float eS = sheen_albedo_approx(nv, sr);
    float atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    diffuseIndirect = diffuseIndirect * atten + sheenColor * eS * irradiance / PI;
    spec *= atten;
  }
  if (!probed && u_coat.x > 0.0) {
    coatFc = schlick_f(vec3(DIELECTRIC_F0), nv).x * clamp(u_coat.x, 0.0, 1.0);
    spec = spec * (1.0 - coatFc) + vec3(coatFc);
  }
  if (coatFc > 0.0) {
    diffuseIndirect *= (1.0 - coatFc);
  }
  // With the screen-space passes the indirect light is put on later (the
  // diffuse part darkened by ambient occlusion, the mirror part replaced by
  // reflections where they find something); glass, which they cannot see
  // through, keeps it here.
  bool isSss = u_subsurface.w != 0.0 && u_color.a >= 1.0;
  bool split = !isSss && u_gi.x > 0.5 && u_color.a >= 1.0;
  vec3 specIndirect = spec * mix(1.0, ao, 0.5) * irradiance / PI;
  vec3 nits = split ? vec3(0.0) : (isSss ? specIndirect : diffuseIndirect + specIndirect);
  vec3 sssDiffNits = isSss ? diffuseIndirect : vec3(0.0);

  // Thin-object back-lit transmittance (subsurface.rs `thin_transmittance`).
  float frontDist = length(v_world - u_eye.xyz);
  vec3 thinT = vec3(0.0);
  if (isSss) {
    float thick = u_subsurface.w > 0.0
      ? u_subsurface.w
      : max(texelFetch(u_fresnelLut, ivec2(gl_FragCoord.xy), 0).r - frontDist, 0.002);
    if (u_subsurface.w < 0.0 && texelFetch(u_fresnelLut, ivec2(gl_FragCoord.xy), 0).r <= frontDist) {
      thick = 0.05;
    }
    vec3 sssD = max(u_subsurface.xyz, vec3(1e-5));
    thinT = 0.25 * exp(-thick / sssD) + 0.75 * exp(-thick / (3.0 * sssD));
  }

  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 p = u_lights[i * 4];
    vec4 c = u_lights[i * 4 + 1];
    vec4 s = u_lights[i * 4 + 2];
    vec4 k = u_lights[i * 4 + 3];
    vec3 l;
    float e;
    float eBack;
    vec3 tint = c.rgb;
    if (p.w < 0.5) {
      l = normalize(p.xyz);
      eBack = c.w;
      if (u_cloudShadow.w > 0.5) {
        vec2 cuv = (v_world.xz - u_cloudShadow.xy) * u_cloudShadow.z + 0.5;
        if (all(greaterThanEqual(cuv, vec2(0.0))) && all(lessThanEqual(cuv, vec2(1.0)))) {
          eBack *= textureLod(u_cloudShadowMap, cuv, 0.0).r;
        }
      }
      e = eBack * max(dot(n, l), 0.0);
    } else {
      vec3 toLight = p.xyz - v_world;
      float d2 = max(dot(toLight, toLight), 1e-8);
      float d = sqrt(d2);
      l = toLight / d;
      eBack = c.w / d2 * range_window(d, s.w);
      if (p.w > 2.5) tint *= projected(p.xyz, s.xyz, k.x, k.y, k.w, v_world);
      else if (p.w > 1.5) eBack *= spot_cone(dot(-l, s.xyz), k.x, k.y);
      e = eBack * max(dot(n, l), 0.0);
    }
    int slot = int(k.z + 0.5) - 1;
    float shadowVis = 1.0;
    if (slot >= 0 && e > 0.0) {
      shadowVis = shadow_factor(slot, v_world, n, l, p.xyz);
      e *= shadowVis;
    }
    if (isSss) {
      vec3 dLobe;
      vec3 sLobe;
      brdf_split(n, t, b, v, l, color, r, a, metallic, ior, transmission, ms, filmV, dLobe, sLobe);
      sssDiffNits += dLobe * e * tint;
      nits += sLobe * e * tint;
      // Thin-object back-lit transmission (Barre-Brisebois & Bouchard 2011).
      vec3 backH = normalize(l + n * 0.35);
      float viewBack = pow(clamp(dot(v, -backH), 0.0, 1.0), 3.0);
      float wrapBack = clamp(dot(-n, l) * 0.5 + 0.5, 0.0, 1.0);
      float transTerm = 0.55 * viewBack + 0.35 * wrapBack;
      sssDiffNits += color * (1.0 - metallic) * thinT * transTerm * eBack * tint / PI;
    } else {
      nits += brdf(n, t, b, v, l, color, r, a, metallic, ior, transmission, ms, filmV) * e * tint;
      if (u_transmissionDiffuse > 0.0) {
        float td = clamp(u_transmissionDiffuse, 0.0, 1.0);
        vec3 albedoT = color * (1.0 - metallic) * td;
        nits += diffuse_transmission(albedoT, dot(n, l)) * eBack * tint;
      }
    }
    if (snowCov > 0.0) {
      float nlRaw = dot(n, l);
      float wrap = max(clamp((nlRaw + 0.35) / 1.35, 0.0, 1.0) - max(nlRaw, 0.0), 0.0);
      nits += vec3(0.14, 0.22, 0.32) * color * snowCov * wrap * eBack * shadowVis * tint / PI;
      float glint = snow_glint(v_world, n, v, l, snowCov * u_snow.z);
      if (glint > 0.0) {
        nits += vec3(1.0, 1.02, 1.08) * glint * 18.0 * e * tint;
      }
    }
  }

  vec3 glow = color * u_emissive;
  vec3 light = nits * u_exposure + glow;
  if (isSss) {
    o_color = vec4(light, u_color.a);
    o_emissive = vec4(glow, 1.0);
    o_surface = vec4(sssDiffNits * u_exposure, 1.0);
    o_indirect = vec4(u_subsurface.xyz, frontDist);
  } else {
    vec3 hdrOut = min(light, vec3(60000.0));
    o_color = vec4(u_linearOut > 0.5 ? hdrOut : srgb(light), u_color.a);
    o_emissive = vec4(min(glow, vec3(60000.0)), 1.0);
    o_surface = split ? vec4(spec, r) : vec4(0.0);
    o_indirect = split ? vec4(diffuseIndirect * u_exposure, 1.0) : vec4(0.0);
  }
}
