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
const float SPECULAR_AA_VARIANCE = 0.25;
const float SPECULAR_AA_THRESHOLD = 0.25;
const float TOKSVIG_MAX_VARIANCE = 0.5;
const int MAX_LIGHTS = 8;

uniform vec4 u_color;       // rgb albedo / metal reflectance, a = alpha
uniform vec4 u_surface;     // x roughness, y metallic, z transmission, w ior
uniform vec4 u_coat;        // x clearcoat, y clearcoat_roughness, z anisotropy, w anisotropy_rotation
uniform vec4 u_sheen;       // rgb sheen_color, w sheen_roughness
uniform vec4 u_film;        // x has_fresnel_lut, y film_thickness_nm, z film_max_thickness_nm, w film_variation_nm (<0: sample u_heightMap.r)
uniform vec4 u_subsurface;  // xyz Burley d (m), w thickness/enable (0=off, <0=back-face depth, >0=constant m)
uniform vec4 u_snow;        // x coverage (0=off), y snow_albedo, z glint_strength, w mask_from_mr_r
// Unified surface weather layer (crates/simbiguity-render/src/surface_weather.rs):
uniform vec4 u_weatherSurface; // x wetness, y porosity, z puddle_level, w dust
uniform vec4 u_weatherSnow;    // x snow_coverage (up-facing only), y snow_albedo, z snow_glint, w exposure
uniform vec4 u_weatherAnim;    // x rain_strength (ripples), y time_s, z wind_slant, w flags (bit0=heightMap, bit1=packedH, bit2=fullPuddle)
// Lived-in per-vertex wear targets (crates/simbiguity-render/src/wear.rs):
uniform vec4 u_wearBare;       // rgb bare-substrate colour, w active
uniform vec4 u_wearTint;       // rgb tint-shift target (sun fade / brass oxide), w 1=metal tarnish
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
// Per-light normalised 8-band emission spectra (2 vec4s per light, Command::SetLightSpectra)
// and current surface 8-band reflectance (Uniform::SpectralLo / SpectralHi).
uniform vec4 u_lightBands[16];
uniform vec4 u_spectralLo;
uniform vec4 u_spectralHi;
// The picture a projector light throws (Command::BindProjector; white when
// none), or the 2D volumetric cloud shadow map (Command::BindCloudShadow)
// sharing unit 12. crates/simbiguity-render/src/projector.rs is the CPU reference.
uniform sampler2D u_projMap;
uniform vec4 u_cloudShadow; // xy anchor xz, z inv_span, w active (>0.5)
uniform mat4 u_causticMap;  // col 0/1 light-space uv, col 2 sun+w_emit, col 3.x mode (0/1/2)
// Precomputed 32x32 GGX directional-albedo table E_ss(nv, roughness)
// generated in Rust (brdf.rs `multiscatter_lut`, Command::BindLut), or when
// u_lightLutParams.w > 0.5 the combined RGBA16F LTC + IES lighting LUT
// (Command::UploadLightLut) sharing unit 13.
uniform sampler2D u_essLut;
uniform vec4 u_lightLutParams; // x ltc_size, y total_height, z ies_rows, w active
// Sky IBL 2nd-order spherical harmonics (Sloan 7-vec4 polynomial, ibl.rs).
uniform vec4 u_skySh0;
uniform vec4 u_skySh1;
uniform vec4 u_skySh2;
uniform vec4 u_skySh3;
uniform vec4 u_skySh4;
uniform vec4 u_skySh5;
uniform vec4 u_skySh6; // xyz c22, w active (>0.5)
uniform vec4 u_skyIblParams; // x mip_count, y top_inner, z tile_size, w outdoor
// Prefiltered 256^2 GGX octahedral sky mip pyramid (unit 5) and live local
// reflection-probe GGX mip pyramids (unit 6).
uniform sampler2D u_skyIbl;
uniform sampler2D u_reflProbes;
uniform vec4 u_reflProbeParams; // x count, y mip_count, z top_inner, w probe_height
uniform vec4 u_reflProbePos0;
uniform vec4 u_reflProbePos1;
uniform vec4 u_reflProbePos2;
uniform vec4 u_reflProbePos3;
uniform vec4 u_reflProbeMin0;
uniform vec4 u_reflProbeMin1;
uniform vec4 u_reflProbeMin2;
uniform vec4 u_reflProbeMin3;
uniform vec4 u_reflProbeMax0;
uniform vec4 u_reflProbeMax1;
uniform vec4 u_reflProbeMax2;
uniform vec4 u_reflProbeMax3;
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
// x = alpha_cutoff (>0 enables discard), y = foliage_translucency, z = double_sided (>0.5), w = reserved
uniform vec4 u_foliage;
// Textures (Command::BindTextures; an empty slot is a neutral 1x1):
// colour (sRGB, decoded to linear by the GPU), metal/rough (R ambient
// occlusion, G roughness, B metalness, glTF ORM layout) and a tangent-space
// normal map. Each multiplies the material's own value.
uniform sampler2D u_albedoMap;
uniform sampler2D u_metalRoughMap;
uniform sampler2D u_normalMap;
uniform vec4 u_uvScale;     // xy repeats, z normal-map strength, w multiscatter (1 = on)
uniform vec4 u_triplanar;   // xy uv_offset, z world-space scale (repeats/m), w triplanar (>0.5)
// x detail_scale, y detail_strength, z macro_variation, w flags (bit0=packed, bit1=isoStoch, bit2=plankStoch, bit3=terrainSplat)
uniform vec4 u_surfaceDetail;
uniform vec4 u_terrainRing;
uniform vec4 u_terrainAtlas;
uniform vec4 u_terrainHeight;
// x = LOD dither cross-fade (0 = off, >0 fine fading out keeping bayer < x, <0 coarse fading in keeping bayer >= -x)
uniform vec4 u_lodFade;
// Shadows (crates/simbiguity-render/src/shadow.rs). A light whose packed
// word [3].z is s + 1 reads shadow slot s: layer s of the shared flat
// shadow-map array (u_shadowMaps, through u_shadowMat[s]) for the sun and
// spot lamps, or a cube of them (u_shadowCubeS, by direction) for a point
// bulb. Smaller tiered flat maps draw into the bottom-left corner of their
// layer and are scaled by u_shadowParams[s].w / textureSize(u_shadowMaps, 0).x.
// Per slot: u_shadowParams = texel size (m; at 1 m for perspective maps),
// light size (m; tan of angular radius for the sun), kind (0 sun, 1 spot,
// 2 point), pixels across.
uniform mat4 u_shadowMat[4];
uniform vec4 u_shadowParams[4];
uniform highp sampler2DArray u_shadowMaps;
uniform samplerCube u_shadowCube0;
uniform samplerCube u_shadowCube1;
uniform samplerCube u_shadowCube2;
uniform samplerCube u_shadowCube3;
uniform float u_shadowFrame;
uniform mat4 u_shadowCascadeMat1;
uniform mat4 u_shadowCascadeMat2;
uniform vec4 u_shadowCascadeSplits;
uniform vec4 u_shadowCascadeTexels;
uniform vec4 u_shadowCascadeDir;
// Irradiance probes (crates/simbiguity-render/src/probes.rs,
// Probes::uniforms and Probes::write_texels). One atlas: per probe an
// 8x8 tile (6x6 octahedral texels inside a wrapped border), irradiance
// (lux) in the top half and (mean, mean^2) distance in the bottom half.
uniform vec4 u_probeOrigin;   // first probe xyz, normal bias w
uniform vec4 u_probeSpacing;  // spacing xyz, tiles per row w
uniform vec4 u_probeCounts;   // probes per axis xyz, on w
uniform sampler2D u_probes;
// Per-light path-traced baked lighting (crates/simbiguity-render/src/bake.rs):
// single combined 2D-array atlas on unit 4 holding per-light diffuse lightmaps
// (rows 0..lm_h), GGX reflection probe strips (rows lm_h..lm_h+refl_h), and
// movable-object irradiance volumes (rows lm_h+refl_h..atlas_h).
uniform vec4 u_bakedParams;     // x light_count, y use_lightmap_for_node, z refl_mips, w refl_inner
uniform vec4 u_bakedReflPos;    // xyz probe centre, w refl_tile
uniform vec4 u_bakedBoxMin;     // xyz room box min, w has_volume
uniform vec4 u_bakedBoxMax;     // xyz room box max, w vol_cols
uniform vec4 u_bakedVolOrigin;  // xyz volume origin, w normal_bias
uniform vec4 u_bakedVolSpacing; // xyz volume spacing, w lm_width
uniform vec4 u_bakedVolCounts;  // xyz volume counts, w lm_height
uniform vec4 u_bakedWeight0;
uniform vec4 u_bakedWeight1;
uniform vec4 u_bakedWeight2;
uniform vec4 u_bakedWeight3;
uniform vec4 u_bakedWeight4;
uniform vec4 u_bakedWeight5;
uniform vec4 u_bakedWeight6;
uniform vec4 u_bakedWeight7;
uniform highp sampler2DArray u_bakedAtlas;
// x: 1 = the screen-space passes run, so write indirect light to its own
// images (o_surface, o_indirect) instead of adding it here.
uniform vec4 u_gi;

// shadow.rs constants.
const float MAX_FILTER_TEXELS = 24.0;
const float MIN_FILTER_TEXELS = 1.5;
const float BIAS_CONSTANT = 0.5;
const float BIAS_SLOPE = 1.0;
const float NORMAL_BIAS_BASE = 1.5;
const float NORMAL_BIAS_SLOPE = 2.0;
const float MAX_SLOPE = 4.0;
const float NEAR = 0.02;
const float NOTHING = 1.0e30;
const int PCF_TAPS = 12;
const vec2 POISSON_12[12] = vec2[12](
  vec2( 0.204124,  0.000000), vec2(-0.260699,  0.238822), vec2( 0.039904, -0.454688), vec2( 0.328595,  0.428593),
  vec2(-0.603011, -0.106664), vec2( 0.571225, -0.363367), vec2(-0.191064,  0.710747), vec2(-0.364379, -0.701590),
  vec2( 0.790557,  0.288710), vec2(-0.822442,  0.339492), vec2( 0.396472, -0.847237), vec2( 0.292982,  0.934074));

in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_tangent;
in vec4 v_tint;
in vec2 v_uv2;
in vec4 v_wear;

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

// --- Per-light baked lighting (crates/simbiguity-render/src/bake.rs) ---
vec3 baked_weight(int k) {
  if (k == 0) return u_bakedWeight0.rgb;
  if (k == 1) return u_bakedWeight1.rgb;
  if (k == 2) return u_bakedWeight2.rgb;
  if (k == 3) return u_bakedWeight3.rgb;
  if (k == 4) return u_bakedWeight4.rgb;
  if (k == 5) return u_bakedWeight5.rgb;
  if (k == 6) return u_bakedWeight6.rgb;
  return u_bakedWeight7.rgb;
}

// bake.rs `charlie_directional_albedo`: fitted Charlie+Neubelt hemispherical albedo.
float charlie_directional_albedo(float nv, float sheenRough) {
  float c = clamp(nv, 0.0, 1.0);
  float r = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
  float s = r / (r + 0.25);
  float g = 1.0 - c;
  float g3 = g * g * g;
  return clamp((-0.1296 + 0.3354 * s) + (0.1606 + 0.1137 * s) * g + (1.2315 - 1.3157 * s) * g3, 0.0, 1.0);
}

// bake.rs `BakedLight::sample_lightmap`.
vec3 baked_lightmap_irradiance(vec2 uv2) {
  vec2 atlasSize = vec2(textureSize(u_bakedAtlas, 0).xy);
  vec2 lmSize = vec2(max(u_bakedVolSpacing.w, 1.0), max(u_bakedVolCounts.w, 1.0));
  vec2 px = clamp(uv2 * lmSize, vec2(0.5), lmSize - 0.5);
  vec2 atlasUv = px / atlasSize;
  vec3 sum = vec3(0.0);
  int count = int(u_bakedParams.x + 0.5);
  for (int k = 0; k < MAX_LIGHTS; k++) {
    if (k >= count) break;
    vec3 w = baked_weight(k);
    if (w.r <= 0.0 && w.g <= 0.0 && w.b <= 0.0) continue;
    sum += w * textureLod(u_bakedAtlas, vec3(atlasUv, float(k)), 0.0).rgb;
  }
  return sum;
}

// bake.rs `BakedLight::box_parallax_direction`.
vec3 box_parallax_dir(vec3 p, vec3 r, vec3 bmin, vec3 bmax, vec3 c) {
  vec3 safeR = vec3(
    abs(r.x) < 1e-6 ? (r.x >= 0.0 ? 1e-6 : -1e-6) : r.x,
    abs(r.y) < 1e-6 ? (r.y >= 0.0 ? 1e-6 : -1e-6) : r.y,
    abs(r.z) < 1e-6 ? (r.z >= 0.0 ? 1e-6 : -1e-6) : r.z
  );
  vec3 invR = 1.0 / safeR;
  vec3 t0 = (bmin - p) * invR;
  vec3 t1 = (bmax - p) * invR;
  vec3 tFar = max(t0, t1);
  float tHit = max(min(tFar.x, min(tFar.y, tFar.z)), 0.0);
  vec3 hit = p + r * tHit;
  vec3 toHit = hit - c;
  return dot(toHit, toHit) > 1e-12 ? normalize(toHit) : r;
}

// bake.rs `BakedLight::sample_reflection`: parallax-corrected GGX mip strip.
vec3 baked_reflection(vec3 p, vec3 rDir, float rough) {
  vec3 dir = box_parallax_dir(p, normalize(rDir), u_bakedBoxMin.xyz, u_bakedBoxMax.xyz, u_bakedReflPos.xyz);
  float mMax = max(u_bakedParams.z - 1.0, 0.0);
  float lod = clamp(rough, 0.0, 1.0) * mMax;
  float m0 = floor(lod);
  float m1 = min(m0 + 1.0, mMax);
  float frac = lod - m0;
  vec2 size = vec2(textureSize(u_bakedAtlas, 0).xy);
  float inner = max(u_bakedParams.w, 2.0);
  float tile = max(u_bakedReflPos.w, inner + 2.0);
  float reflY0 = u_bakedVolCounts.w;
  vec2 oct = oct_encode(dir) * 0.5 + 0.5;
  vec2 uv0 = vec2(m0 * tile + 1.0 + oct.x * inner, reflY0 + 1.0 + oct.y * inner) / size;
  vec2 uv1 = vec2(m1 * tile + 1.0 + oct.x * inner, reflY0 + 1.0 + oct.y * inner) / size;
  vec3 sum = vec3(0.0);
  int count = int(u_bakedParams.x + 0.5);
  for (int k = 0; k < MAX_LIGHTS; k++) {
    if (k >= count) break;
    vec3 w = baked_weight(k);
    if (w.r <= 0.0 && w.g <= 0.0 && w.b <= 0.0) continue;
    vec3 c0 = textureLod(u_bakedAtlas, vec3(uv0, float(k)), 0.0).rgb;
    vec3 c1 = textureLod(u_bakedAtlas, vec3(uv1, float(k)), 0.0).rgb;
    sum += w * mix(c0, c1, frac);
  }
  return sum;
}

vec4 baked_vol_texel(float layer, float idx, vec3 d, float part) {
  vec2 size = vec2(textureSize(u_bakedAtlas, 0).xy);
  float cols = max(u_bakedBoxMax.w, 1.0);
  float volY0 = u_bakedVolCounts.w + max(u_bakedReflPos.w, 4.0);
  float volHalfH = max(u_bakedVolCounts.z, 1.0) * PROBE_TILE;
  vec2 tile = vec2(mod(idx, cols), floor(idx / cols)) * PROBE_TILE;
  tile.y += volY0 + part * volHalfH;
  vec2 px = tile + 1.0 + (oct_encode(d) * 0.5 + 0.5) * PROBE_INNER;
  return textureLod(u_bakedAtlas, vec3(px / size, layer), 0.0);
}

// bake.rs `BakedLight::sample_volume`: movable-object baked irradiance volume.
vec3 baked_volume_irradiance(vec3 x, vec3 n) {
  vec3 biased = x + n * u_bakedVolOrigin.w;
  vec3 counts = u_bakedVolCounts.xyz;
  vec3 c = clamp((biased - u_bakedVolOrigin.xyz) / u_bakedVolSpacing.xyz, vec3(0.0), max(counts - 1.0, vec3(0.0)));
  vec3 base = clamp(floor(c), vec3(0.0), max(counts - 2.0, vec3(0.0)));
  vec3 alpha = clamp(c - base, 0.0, 1.0);
  int lightCount = int(u_bakedParams.x + 0.5);
  vec3 sum = vec3(0.0);
  float total = 0.0;
  for (int corner = 0; corner < 8; corner++) {
    vec3 off = vec3(float(corner & 1), float((corner >> 1) & 1), float((corner >> 2) & 1));
    vec3 g = min(base + off, max(counts - 1.0, vec3(0.0)));
    float idx = g.x + counts.x * (g.y + counts.y * g.z);
    vec3 probe = u_bakedVolOrigin.xyz + g * u_bakedVolSpacing.xyz;
    vec3 tri = mix(1.0 - alpha, alpha, off);
    vec3 toProbe = probe - x;
    float lt = length(toProbe);
    vec3 dirTo = lt > 1e-9 ? toProbe / lt : n;
    float facing = (dot(dirTo, n) + 1.0) * 0.5;
    float w = facing * facing + 0.2;
    vec3 fromProbe = biased - probe;
    float d = length(fromProbe);
    if (d > 1e-9) {
      vec2 m = baked_vol_texel(0.0, idx, fromProbe / d, 1.0).rg;
      if (d > m.x) {
        float variance = abs(m.y - m.x * m.x);
        float gap = d - m.x;
        float cheb = variance / max(variance + gap * gap, 1e-12);
        w *= max(cheb * cheb * cheb, 0.05);
      }
    }
    if (w < 0.2) w = w * w * w / 0.04;
    w = max(w * tri.x * tri.y * tri.z, 0.0);
    if (w <= 0.0) continue;
    vec3 mixed = vec3(0.0);
    for (int l = 0; l < MAX_LIGHTS; l++) {
      if (l >= lightCount) break;
      vec3 lw = baked_weight(l);
      if (lw.r <= 0.0 && lw.g <= 0.0 && lw.b <= 0.0) continue;
      mixed += lw * baked_vol_texel(float(l), idx, n, 0.0).rgb;
    }
    sum += w * mixed;
    total += w;
  }
  return total > 1e-12 ? sum / total : vec3(0.0);
}
// --- end of baked lighting ---

// ibl_pyramid.rs `oct_pyramid_mip_rect`: returns vec3(x0, y0, inner).
vec3 oct_pyramid_mip_rect(float topInner, float mip) {
  if (mip < 0.5) return vec3(0.0, 0.0, topInner);
  float x0 = topInner + 2.0;
  float y0 = 0.0;
  for (int k = 1; k < 8; k++) {
    float fk = float(k);
    float innerK = max(floor(topInner * exp2(-fk)), 4.0);
    if (fk < mip - 0.5) {
      y0 += innerK + 2.0;
    } else {
      return vec3(x0, y0, innerK);
    }
  }
  return vec3(x0, y0, 4.0);
}

// ibl.rs `SkyIbl::sample_prefiltered`: trilinear octahedral sky pyramid lookup.
vec3 sample_sky_ibl_mip(float mip, vec3 dir) {
  vec2 size = vec2(textureSize(u_skyIbl, 0));
  float topInner = max(u_skyIblParams.y, 4.0);
  vec3 rect = oct_pyramid_mip_rect(topInner, mip);
  vec2 oct = oct_encode(normalize(dir)) * 0.5 + 0.5;
  vec2 px = rect.xy + vec2(1.0) + oct * rect.z;
  return textureLod(u_skyIbl, px / size, 0.0).rgb;
}

vec3 sample_sky_ibl(vec3 dir, float rough) {
  float mMax = max(u_skyIblParams.x - 1.0, 0.0);
  float lod = clamp(rough, 0.0, 1.0) * mMax;
  float m0 = floor(lod);
  float m1 = min(m0 + 1.0, mMax);
  return mix(sample_sky_ibl_mip(m0, dir), sample_sky_ibl_mip(m1, dir), lod - m0);
}

vec4 refl_probe_pos(int i) {
  if (i == 0) return u_reflProbePos0;
  if (i == 1) return u_reflProbePos1;
  if (i == 2) return u_reflProbePos2;
  return u_reflProbePos3;
}

vec4 refl_probe_min(int i) {
  if (i == 0) return u_reflProbeMin0;
  if (i == 1) return u_reflProbeMin1;
  if (i == 2) return u_reflProbeMin2;
  return u_reflProbeMin3;
}

vec4 refl_probe_max(int i) {
  if (i == 0) return u_reflProbeMax0;
  if (i == 1) return u_reflProbeMax1;
  if (i == 2) return u_reflProbeMax2;
  return u_reflProbeMax3;
}

vec3 sample_refl_probe_pyramid(int idx, vec3 dir, float rough) {
  vec2 size = vec2(textureSize(u_reflProbes, 0));
  float mMax = max(u_reflProbeParams.y - 1.0, 0.0);
  float topInner = max(u_reflProbeParams.z, 4.0);
  float yOff = float(idx) * max(u_reflProbeParams.w, 6.0);
  float lod = clamp(rough, 0.0, 1.0) * mMax;
  float m0 = floor(lod);
  float m1 = min(m0 + 1.0, mMax);
  vec2 oct = oct_encode(normalize(dir)) * 0.5 + 0.5;
  vec3 r0 = oct_pyramid_mip_rect(topInner, m0);
  vec3 r1 = oct_pyramid_mip_rect(topInner, m1);
  vec2 uv0 = (vec2(r0.x, yOff + r0.y) + vec2(1.0) + oct * r0.z) / size;
  vec2 uv1 = (vec2(r1.x, yOff + r1.y) + vec2(1.0) + oct * r1.z) / size;
  return mix(textureLod(u_reflProbes, uv0, 0.0).rgb, textureLod(u_reflProbes, uv1, 0.0).rgb, lod - m0);
}

// reflection_probes.rs `ReflectionProbes::sample`: returns vec4(radiance.rgb, coverage).
vec4 sample_live_refl_probes(vec3 p, vec3 rDir, float rough) {
  int count = int(u_reflProbeParams.x + 0.5);
  if (count <= 0) return vec4(0.0);
  vec3 rUnit = normalize(rDir);
  vec3 sum = vec3(0.0);
  float wSum = 0.0;
  float maxCov = 0.0;
  for (int i = 0; i < 4; i++) {
    if (i >= count) break;
    vec4 bmin = refl_probe_min(i);
    if (bmin.w < 0.5) continue;
    vec4 bmax = refl_probe_max(i);
    vec4 pos = refl_probe_pos(i);
    vec3 outV = max(max(bmin.xyz - p, p - bmax.xyz), vec3(0.0));
    float outer = 1.0 - smoothstep(0.0, max(pos.w, 1e-3), length(outV));
    if (outer <= 1e-4) continue;
    maxCov = max(maxCov, outer);
    vec3 center = 0.5 * (bmin.xyz + bmax.xyz);
    vec3 halfExt = max(0.5 * (bmax.xyz - bmin.xyz), vec3(1e-4));
    vec3 rel = abs(p - center) / halfExt;
    float innerPrio = max(1.0 - max(rel.x, max(rel.y, rel.z)), 0.0) + 0.05;
    float w = outer * innerPrio;
    vec3 dir = box_parallax_dir(p, rUnit, bmin.xyz, bmax.xyz, pos.xyz);
    sum += sample_refl_probe_pyramid(i, dir, rough) * w;
    wSum += w;
  }
  return wSum > 1e-6 ? vec4(sum / wSum, clamp(maxCov, 0.0, 1.0)) : vec4(0.0);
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

// screen_gi.rs `env_brdf_multiscatter`: energy-conserving rough-metal IBL
// reflectance (Fdez-Aguera 2019).
vec3 env_brdf_multiscatter(vec3 f0, float roughness, float nv) {
  vec3 single = env_brdf(f0, roughness, nv);
  float eSs = env_brdf(vec3(1.0), roughness, nv).x;
  float eMs = max(1.0 - eSs, 0.0);
  vec3 fAvg = f0 + (1.0 - f0) / 21.0;
  vec3 fMs = (eSs * fAvg) / max(vec3(1.0) - fAvg * eMs, vec3(1e-4));
  return clamp(single + fMs * eMs, 0.0, 1.0);
}

// screen_gi.rs `horizon_occlusion` & `specular_occlusion`.
float horizon_occlusion(float rn) {
  float h = clamp(1.0 + 1.3 * rn, 0.0, 1.0);
  return h * h;
}

float specular_occlusion(float nv, float ao, float rough) {
  return clamp(pow(max(nv + ao, 1e-4), exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);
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
  if (u_lightLutParams.w > 0.5) {
    float s = max(u_lightLutParams.x, 2.0);
    float totalH = max(u_lightLutParams.y, s);
    float u = (s + clamp(rough, 0.0, 1.0) * (s - 1.0) + 0.5) / (2.0 * s);
    float v = (sqrt(max(1.0 - clamp(nv, 0.0, 1.0), 0.0)) * (s - 1.0) + 0.5) / totalH;
    return max(textureLod(u_essLut, vec2(u, v), 0.0).r, 1e-4);
  }
  vec2 uv = (vec2(clamp(nv, 0.0, 1.0), clamp(rough, 0.0, 1.0)) * 31.0 + 0.5) / 32.0;
  return max(textureLod(u_essLut, uv, 0.0).r, 1e-4);
}

// ibl.rs `Sh9::pack_uniforms`: cosine-convolved sky irradiance E(n) (lux).
vec3 sky_sh_irradiance(vec3 n) {
  vec4 n4 = vec4(n, 1.0);
  vec3 x1 = vec3(dot(u_skySh0, n4), dot(u_skySh1, n4), dot(u_skySh2, n4));
  vec4 vB = n.xyzz * n.yzzx;
  vec3 x2 = vec3(dot(u_skySh3, vB), dot(u_skySh4, vB), dot(u_skySh5, vB));
  float vC = n.x * n.x - n.y * n.y;
  return max(x1 + x2 + u_skySh6.rgb * vC, vec3(0.0));
}

// photometry.rs `IesProfile::bake_polar_row`: normalized candela multiplier.
float sample_ies_profile(float iesWord, vec3 fromLight, vec3 axis) {
  if (iesWord < 0.5 || u_lightLutParams.w < 0.5 || u_lightLutParams.z < 0.5) return 1.0;
  float rowIdx = clamp(floor(iesWord - 0.5), 0.0, u_lightLutParams.z - 1.0);
  float s = max(u_lightLutParams.x, 2.0);
  float totalH = max(u_lightLutParams.y, s + 1.0);
  float width = 2.0 * s;
  float cosT = clamp(dot(fromLight, normalize(axis)), -1.0, 1.0);
  float thetaFrac = acos(cosT) / PI;
  float u = (thetaFrac * (width - 1.0) + 0.5) / width;
  float v = (s + rowIdx + 0.5) / totalH;
  return max(textureLod(u_essLut, vec2(u, v), 0.0).r, 0.0);
}

// Exact Baum/Stokes edge integral using Heitz 2016 rational approximation
// for acos(x) / sqrt(1 - x^2) (accurate to <1e-4, zero atan/acos).
float ltc_edge(vec3 a, vec3 b) {
  float x = clamp(dot(a, b), -1.0, 1.0);
  float y = abs(x);
  float num = 0.8543985 + (0.4965155 + 0.0145206 * y) * y;
  float den = 3.4175940 + (4.1616724 + y) * y;
  float v = num / den;
  float ts = x > 0.0 ? v : 0.5 * inversesqrt(max(1.0 - x * x, 1e-7)) - v;
  return cross(a, b).z * ts;
}

// ltc.rs `clip_quad_to_horizon` + `polygon_form_factor`: branchless-indexing
// horizon clip (Heitz 2016 16-case configuration) + Baum/Stokes edge sum.
float ltc_quad_form_factor(vec3 q0, vec3 q1, vec3 q2, vec3 q3, bool twoSided) {
  int cfg = 0;
  if (q0.z > 0.0) cfg += 1;
  if (q1.z > 0.0) cfg += 2;
  if (q2.z > 0.0) cfg += 4;
  if (q3.z > 0.0) cfg += 8;
  if (cfg == 0) return 0.0;

  vec3 l0 = q0;
  vec3 l1 = q1;
  vec3 l2 = q2;
  vec3 l3 = q3;
  vec3 l4 = q3;
  int n = 4;

  if (cfg == 1) {
    n = 3;
    l1 = -q1.z * q0 + q0.z * q1;
    l2 = -q3.z * q0 + q0.z * q3;
  } else if (cfg == 2) {
    n = 3;
    l0 = -q0.z * q1 + q1.z * q0;
    l2 = -q2.z * q1 + q1.z * q2;
  } else if (cfg == 3) {
    n = 4;
    l2 = -q2.z * q1 + q1.z * q2;
    l3 = -q3.z * q0 + q0.z * q3;
  } else if (cfg == 4) {
    n = 3;
    l0 = -q3.z * q2 + q2.z * q3;
    l1 = -q1.z * q2 + q2.z * q1;
  } else if (cfg == 5) {
    n = 0;
  } else if (cfg == 6) {
    n = 4;
    l0 = -q0.z * q1 + q1.z * q0;
    l3 = -q3.z * q2 + q2.z * q3;
  } else if (cfg == 7) {
    n = 5;
    l4 = -q3.z * q0 + q0.z * q3;
    l3 = -q3.z * q2 + q2.z * q3;
  } else if (cfg == 8) {
    n = 3;
    l0 = -q0.z * q3 + q3.z * q0;
    l1 = -q2.z * q3 + q3.z * q2;
    l2 = q3;
  } else if (cfg == 9) {
    n = 4;
    l1 = -q1.z * q0 + q0.z * q1;
    l2 = -q2.z * q3 + q3.z * q2;
  } else if (cfg == 10) {
    n = 0;
  } else if (cfg == 11) {
    n = 5;
    l4 = l3;
    l3 = -q2.z * q3 + q3.z * q2;
    l2 = -q2.z * q1 + q1.z * q2;
  } else if (cfg == 12) {
    n = 4;
    l1 = -q1.z * q2 + q2.z * q1;
    l0 = -q0.z * q3 + q3.z * q0;
  } else if (cfg == 13) {
    n = 5;
    l4 = l3;
    l3 = l2;
    l2 = -q1.z * q2 + q2.z * q1;
    l1 = -q1.z * q0 + q0.z * q1;
  } else if (cfg == 14) {
    n = 5;
    l4 = -q0.z * q3 + q3.z * q0;
    l0 = -q0.z * q1 + q1.z * q0;
  }
  if (n < 3) return 0.0;

  l0 = normalize(l0);
  l1 = normalize(l1);
  l2 = normalize(l2);
  float sum = ltc_edge(l0, l1) + ltc_edge(l1, l2);
  if (n == 3) {
    sum += ltc_edge(l2, l0);
  } else if (n == 4) {
    l3 = normalize(l3);
    sum += ltc_edge(l2, l3) + ltc_edge(l3, l0);
  } else {
    l3 = normalize(l3);
    l4 = normalize(l4);
    sum += ltc_edge(l2, l3) + ltc_edge(l3, l4) + ltc_edge(l4, l0);
  }
  // `ltc_edge` (Heitz 2016 rational fit) already includes the 1 / (2 * PI) factor.
  float f = twoSided ? abs(sum) : max(sum, 0.0);
  return clamp(f, 0.0, 1.0);
}

// ltc.rs `ltc_rect_irradiance` & `ltc_ggx`: evaluates both diffuse irradiance
// (E = PI * L * F_diff) and GGX specular radiance for a quad area light using
// a single inlined call site of `ltc_quad_form_factor`.
void eval_ltc_quad(
  vec3 x, vec3 n, vec3 v, vec3 center, vec3 halfR, vec3 halfU,
  float radiance, vec3 color, vec3 f0, float r, float metallic, float transmission,
  bool twoSided, out vec3 outDiffNits, out vec3 outSpecNits
) {
  outDiffNits = vec3(0.0);
  outSpecNits = vec3(0.0);
  float nv = dot(n, v);
  if (nv <= 0.0 || radiance <= 0.0) return;
  vec3 lightN = cross(halfR, halfU);
  if (!twoSided && dot(x - center, lightN) <= 0.0) return;

  vec3 t1Raw = v - n * nv;
  vec3 t1 = dot(t1Raw, t1Raw) > 1e-10
    ? normalize(t1Raw)
    : normalize(cross(n, abs(n.x) < 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0)));
  vec3 t2 = cross(n, t1);

  vec3 p0 = center - halfR - halfU - x;
  vec3 p1 = center - halfR + halfU - x;
  vec3 p2 = center + halfR + halfU - x;
  vec3 p3 = center + halfR - halfU - x;

  vec3 l0 = vec3(dot(p0, t1), dot(p0, t2), dot(p0, n));
  vec3 l1 = vec3(dot(p1, t1), dot(p1, t2), dot(p1, n));
  vec3 l2 = vec3(dot(p2, t1), dot(p2, t2), dot(p2, n));
  vec3 l3 = vec3(dot(p3, t1), dot(p3, t2), dot(p3, n));

  bool hasSpec = u_lightLutParams.w > 0.5;
  vec4 mInv = vec4(1.0, 0.0, 0.0, 1.0);
  vec4 amp = vec4(0.0);
  if (hasSpec) {
    float s = max(u_lightLutParams.x, 2.0);
    float totalH = max(u_lightLutParams.y, s);
    float u = clamp(r, 0.0, 1.0) * (s - 1.0) + 0.5;
    float vv = (sqrt(max(1.0 - clamp(nv, 0.0, 1.0), 0.0)) * (s - 1.0) + 0.5) / totalH;
    mInv = textureLod(u_essLut, vec2(u / (2.0 * s), vv), 0.0);
    amp = textureLod(u_essLut, vec2((s + u) / (2.0 * s), vv), 0.0);
  }
  vec3 fv = schlick_f(f0, nv);
  vec3 diffAlb = (1.0 - fv) * color * (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(u_transmissionDiffuse, 0.0, 1.0));
  vec3 specScale = f0 * (amp.r - amp.g) + amp.g;

  int passes = hasSpec ? 2 : 1;
  for (int pass = 0; pass < 2; pass++) {
    if (pass >= passes) break;
    vec3 q0 = pass == 0 ? l0 : vec3(mInv.x * l0.x + mInv.y * l0.z, l0.y, mInv.z * l0.x + mInv.w * l0.z);
    vec3 q1 = pass == 0 ? l1 : vec3(mInv.x * l1.x + mInv.y * l1.z, l1.y, mInv.z * l1.x + mInv.w * l1.z);
    vec3 q2 = pass == 0 ? l2 : vec3(mInv.x * l2.x + mInv.y * l2.z, l2.y, mInv.z * l2.x + mInv.w * l2.z);
    vec3 q3 = pass == 0 ? l3 : vec3(mInv.x * l3.x + mInv.y * l3.z, l3.y, mInv.z * l3.x + mInv.w * l3.z);
    float ff = ltc_quad_form_factor(q0, q1, q2, q3, pass == 0 ? twoSided : true);
    if (pass == 0) {
      outDiffNits = diffAlb * (radiance * ff);
    } else {
      outSpecNits = specScale * (radiance * ff);
    }
  }
}

// brdf.rs `sphere_light_irradiance` (horizon-clipped sphere form factor).
float sphere_light_form_factor(float cosT, float d, float radius) {
  float h = d / max(radius, 1e-6);
  if (cosT * h >= 1.0) {
    float s = min(radius / d, 1.0);
    return s * s * max(cosT, 0.0);
  }
  if (cosT * h <= -1.0) return 0.0;
  float x = sqrt(max(h * h - 1.0, 0.0));
  float sinT = sqrt(max(1.0 - cosT * cosT, 0.0));
  float y = clamp(-x * cosT / max(sinT, 1e-6), -1.0, 1.0);
  float root = sqrt(max(1.0 - y * y, 0.0));
  float t1 = cosT * acos(y) - x * sinT * root;
  float t2 = atan(sinT * root, max(x, 1e-6));
  return clamp((t1 / (h * h) + t2) / PI, 0.0, 1.0);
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

// Normalised thickness coordinate [0, 1] for 2D thin-film LUTs. When u_film.w
// is negative, reads the Rust-uploaded per-texel thickness map from u_heightMap.r
// (clamped to texel centres along v so poles do not wrap); otherwise uses
// uniform u_film.y plus optional procedural modulation u_film.w.
float effective_film_v(vec2 uv, vec3 n) {
  if (u_film.w < -0.5) {
    vec2 sz = vec2(textureSize(u_heightMap, 0));
    float ty = (clamp(uv.y, 0.0, 1.0) * (sz.y - 1.0) + 0.5) / sz.y;
    return clamp(textureLod(u_heightMap, vec2(uv.x, ty), 0.0).r, 0.0, 1.0);
  }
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

// brdf.rs `specular_aa_variance`: combined Toksvig filtered-normal-length
// variance and Tokuyoshi & Kaplanyan (2019) screen-space normal-derivative
// variance in alpha^2 space. Zero on a flat surface with a constant normal.
float specular_aa_variance(float filteredNormalLen, vec3 dndx, vec3 dndy) {
  float l = clamp(filteredNormalLen, 0.01, 1.0);
  float tok = filteredNormalLen < 1.0 ? min((1.0 - l) / l, TOKSVIG_MAX_VARIANCE) : 0.0;
  float d2 = dot(dndx, dndx) + dot(dndy, dndy);
  float geo = min(2.0 * SPECULAR_AA_VARIANCE * d2, SPECULAR_AA_THRESHOLD);
  return clamp(tok + geo, 0.0, 1.0);
}

// brdf.rs `specular_aa_roughness`: widens perceptual roughness in alpha^2
// space while leaving flat constant normals (var == 0) bit-identical.
float specular_aa_roughness(float roughness, float var) {
  float r = clamp(roughness, MIN_ROUGHNESS, 1.0);
  if (var <= 0.0) return r;
  float a = r * r;
  float a2 = clamp(a * a + var, a * a, 1.0);
  return clamp(sqrt(sqrt(a2)), r, 1.0);
}

// brdf.rs `brdf_in_frame`, split into diffuse and specular+coat+sheen lobes
// so subsurface scattering can blur only the diffuse lighting while keeping
// surface specular highlights crisp (Jimenez et al. 2015).
void brdf_split(
  vec3 n, vec3 t, vec3 b, vec3 v, vec3 l, vec3 color, float r, float a,
  float coatStr, float coatRough, float sheenRough,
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
    float sr = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
    float sv = charlie_d(nh, sr) * neubelt_v(nv, nl);
    float eS = max(sheen_albedo_approx(nv, sr), sheen_albedo_approx(nl, sr));
    float atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    outDiff *= atten;
    outSpec = outSpec * atten + sheen * sv;
  }

  if (coatStr > 0.0) {
    vec2 cc = clearcoat_lobe(nv, nl, nh, vh, coatStr, coatRough);
    outDiff *= (1.0 - cc.y);
    outSpec = outSpec * (1.0 - cc.y) + vec3(cc.x);
  }
}

// brdf.rs `brdf_in_frame`.
vec3 brdf(vec3 n, vec3 t, vec3 b, vec3 v, vec3 l, vec3 color, float r, float a, float coatRough, float sheenRough, float metallic, float ior, float transmission, vec3 ms, float filmV) {
  vec3 diff;
  vec3 spec;
  brdf_split(n, t, b, v, l, color, r, a, u_coat.x, coatRough, sheenRough, metallic, ior, transmission, ms, filmV, diff, spec);
  return diff + spec;
}

// brdf.rs `bands_to_linear_srgb`: converts 8-band radiance to white-balanced linear sRGB.
vec3 bands_to_linear_srgb(vec4 lo, vec4 hi) {
  vec3 rgb =
      lo.x * vec3( 0.043955452, -0.038094801,  0.276105809)
    + lo.y * vec3( 1.036225114, -1.493192752, 19.492449557)
    + lo.z * vec3(-5.619482351,  6.059009443,  2.669898249)
    + lo.w * vec3(-2.186944664, 12.618012292, -1.385445899)
    + hi.x * vec3(10.341054050,  3.975157850, -0.721054116)
    + hi.y * vec3(16.965592889, -0.386682348, -0.303692183)
    + hi.z * vec3( 4.939125633, -0.484207291, -0.041092614)
    + hi.w * vec3( 0.104114169, -0.011340277, -0.000720414);
  return max(rgb, vec3(0.0));
}

// brdf.rs `brdf_bands_in_frame`, split into diffuse and specular+coat+sheen lobes
// across 8 spectral bands (two vec4s: bands 0..3 and 4..7).
void brdf_bands_split(
  vec3 n, vec3 t, vec3 b, vec3 v, vec3 l, vec4 surfLo, vec4 surfHi, float r, float a,
  float coatStr, float coatRough, float sheenRough,
  float metallic, float ior, float transmission,
  out vec4 diffLo, out vec4 diffHi, out vec4 specLo, out vec4 specHi
) {
  diffLo = vec4(0.0);
  diffHi = vec4(0.0);
  specLo = vec4(0.0);
  specHi = vec4(0.0);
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
  vec4 sLo = clamp(surfLo, 0.0, 1.0);
  vec4 sHi = clamp(surfHi, 0.0, 1.0);
  vec4 f0Lo = vec4(df0 * (1.0 - metallic)) + sLo * metallic;
  vec4 f0Hi = vec4(df0 * (1.0 - metallic)) + sHi * metallic;
  float x = clamp(1.0 - vh, 0.0, 1.0);
  float x5 = x * x * x * x * x;
  vec4 fLo = f0Lo + (1.0 - f0Lo) * x5;
  vec4 fHi = f0Hi + (1.0 - f0Hi) * x5;
  float dv;
  if (u_coat.z != 0.0) {
    vec2 ab = aniso_alphas(a, u_coat.z);
    dv = ggx_d_aniso(nh, dot(t, h), dot(b, h), ab.x, ab.y)
      * smith_v_aniso(nv, nl, dot(t, v), dot(b, v), dot(t, l), dot(b, l), ab.x, ab.y);
  } else {
    dv = ggx_d(nh, a) * visibility(nv, nl, a);
  }
  float msFactor = u_uvScale.w > 0.5 ? (1.0 / clamp(sample_ess_lut(nv, r), 0.05, 1.0) - 1.0) : 0.0;
  vec4 msLo = vec4(1.0) + f0Lo * msFactor;
  vec4 msHi = vec4(1.0) + f0Hi * msFactor;
  float diffScale = (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(u_transmissionDiffuse, 0.0, 1.0)) / PI;
  diffLo = (1.0 - fLo) * sLo * diffScale;
  diffHi = (1.0 - fHi) * sHi * diffScale;
  specLo = dv * fLo * msLo;
  specHi = dv * fHi * msHi;

  vec3 sheen = clamp(u_sheen.rgb, 0.0, 1.0);
  float sheenMax = max(sheen.r, max(sheen.g, sheen.b));
  if (sheenMax > 0.0) {
    float sr = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
    float sv = charlie_d(nh, sr) * neubelt_v(nv, nl);
    float eS = max(sheen_albedo_approx(nv, sr), sheen_albedo_approx(nl, sr));
    float atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    float sheenLum = 0.2126 * sheen.r + 0.7152 * sheen.g + 0.0722 * sheen.b;
    diffLo *= atten;
    diffHi *= atten;
    specLo = specLo * atten + vec4(sheenLum * sv);
    specHi = specHi * atten + vec4(sheenLum * sv);
  }

  if (coatStr > 0.0) {
    vec2 cc = clearcoat_lobe(nv, nl, nh, vh, coatStr, coatRough);
    diffLo *= (1.0 - cc.y);
    diffHi *= (1.0 - cc.y);
    specLo = specLo * (1.0 - cc.y) + vec4(cc.x);
    specHi = specHi * (1.0 - cc.y) + vec4(cc.x);
  }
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

// catalog_material.rs `triplanar_weights`: normalised normal-blending weights
// for XY / YZ / XZ world-space projections. Always sums to 1.
vec3 triplanar_weights(vec3 n) {
  vec3 a = abs(n);
  vec3 w = a * a;
  w = w * w;
  float s = w.x + w.y + w.z;
  return s > 1e-12 ? w / s : vec3(0.0, 1.0, 0.0);
}

// Tilts the geometric normal n by a sampled tangent-space normal rawN,
// outputting the pre-normalised filtered normal length in outLen for Toksvig specular AA.
vec3 apply_tangent_normal(vec3 n, vec3 rawN, float rawLen, out float outLen) {
  float strength = clamp(u_uvScale.z, 0.0, 1.0);
  outLen = mix(1.0, clamp(rawLen, 0.0, 1.0), strength);
  vec3 ts = vec3(rawN.xy * u_uvScale.z, rawN.z);
  // Gram-Schmidt: make the interpolated tangent perpendicular to n again.
  vec3 t = v_tangent.xyz - n * dot(n, v_tangent.xyz);
  if (dot(t, t) < 1e-12) return n;
  t = normalize(t);
  vec3 b = cross(n, t) * (v_tangent.w < 0.0 ? -1.0 : 1.0);
  return normalize(t * ts.x + b * ts.y + n * ts.z);
}

// --- Photographic surface sampling: packed maps, fine detail layer,
//     stochastic anti-tiling (isotropic hex-tile + directional plank-aligned),
//     and world-space macro variation ---

const float PLANKS_PER_TILE = 13.0;
const float PLANK_GROOVE_V = 17.0 / 512.0;

struct SurfaceSample {
  vec3 alb;
  float alpha;
  vec4 mr;
  vec3 rawN;
  float normalLen;
  float height;
};

vec2 sd_hash22(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.xx + p3.yz) * p3.zy);
}

float sd_hash12(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

float sd_hash13(vec3 p) {
  p = fract(p * 0.1031);
  p += dot(p, p.zyx + 31.32);
  return fract((p.x + p.y) * p.z);
}

float sd_value_noise2(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  float n00 = sd_hash12(i);
  float n10 = sd_hash12(i + vec2(1.0, 0.0));
  float n01 = sd_hash12(i + vec2(0.0, 1.0));
  float n11 = sd_hash12(i + vec2(1.0, 1.0));
  return mix(mix(n00, n10, u.x), mix(n01, n11, u.x), u.y);
}

float sd_value_noise3(vec3 p) {
  vec3 i = floor(p);
  vec3 f = fract(p);
  vec3 u = f * f * (3.0 - 2.0 * f);
  float n000 = sd_hash13(i + vec3(0.0, 0.0, 0.0));
  float n100 = sd_hash13(i + vec3(1.0, 0.0, 0.0));
  float n010 = sd_hash13(i + vec3(0.0, 1.0, 0.0));
  float n110 = sd_hash13(i + vec3(1.0, 1.0, 0.0));
  float n001 = sd_hash13(i + vec3(0.0, 0.0, 1.0));
  float n101 = sd_hash13(i + vec3(1.0, 0.0, 1.0));
  float n011 = sd_hash13(i + vec3(0.0, 1.0, 1.0));
  float n111 = sd_hash13(i + vec3(1.0, 1.0, 1.0));
  float nx00 = mix(n000, n100, u.x);
  float nx10 = mix(n010, n110, u.x);
  float nx01 = mix(n001, n101, u.x);
  float nx11 = mix(n011, n111, u.x);
  return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

SurfaceSample sample_raw_tap(vec2 uv, vec2 ddx, vec2 ddy, bool packed) {
  SurfaceSample s;
  vec4 albTap = textureGrad(u_albedoMap, uv, ddx, ddy);
  s.alb = albTap.rgb;
  s.alpha = albTap.a;
  s.height = packed ? albTap.a : 1.0;
  if (packed) {
    vec4 surf = textureGrad(u_metalRoughMap, uv, ddx, ddy);
    float nx = (surf.r * 255.0 - 128.0) / 127.0;
    float ny = (surf.g * 255.0 - 128.0) / 127.0;
    float nz = sqrt(max(1.0 - nx * nx - ny * ny, 0.0));
    s.rawN = vec3(nx, ny, nz);
    s.normalLen = 1.0;
    s.mr = vec4(surf.a, surf.b, 1.0, 1.0);
  } else {
    s.mr = textureGrad(u_metalRoughMap, uv, ddx, ddy);
    s.rawN = (textureGrad(u_normalMap, uv, ddx, ddy).xyz * 255.0 - 128.0) / 127.0;
    s.normalLen = clamp(length(s.rawN), 0.0, 1.0);
  }
  return s;
}

SurfaceSample sample_raw_tap_rot(vec2 uv, vec2 ddx, vec2 ddy, vec2 offset, int rotIdx, bool packed) {
  vec2 ruv = uv;
  vec2 rddx = ddx;
  vec2 rddy = ddy;
  if (rotIdx == 1) {
    ruv = vec2(-uv.y, uv.x);
    rddx = vec2(-ddx.y, ddx.x);
    rddy = vec2(-ddy.y, ddy.x);
  } else if (rotIdx == 2) {
    ruv = -uv;
    rddx = -ddx;
    rddy = -ddy;
  } else if (rotIdx == 3) {
    ruv = vec2(uv.y, -uv.x);
    rddx = vec2(ddx.y, -ddx.x);
    rddy = vec2(ddy.y, -ddy.x);
  }
  SurfaceSample s = sample_raw_tap(ruv + offset, rddx, rddy, packed);
  if (rotIdx == 1) {
    s.rawN.xy = vec2(s.rawN.y, -s.rawN.x);
  } else if (rotIdx == 2) {
    s.rawN.xy = -s.rawN.xy;
  } else if (rotIdx == 3) {
    s.rawN.xy = vec2(-s.rawN.y, s.rawN.x);
  }
  return s;
}

SurfaceSample sample_iso_stochastic(vec2 uv, vec2 ddx, vec2 ddy, bool packed) {
  vec2 skewUv = uv * 1.75;
  vec2 sc = vec2(skewUv.x - 0.57735027 * skewUv.y, 1.15470054 * skewUv.y);
  vec2 bi = floor(sc);
  vec2 bf = fract(sc);
  vec2 v1;
  vec2 v2;
  vec2 v3;
  vec3 bw;
  if (bf.x > bf.y) {
    v1 = bi;
    v2 = bi + vec2(1.0, 0.0);
    v3 = bi + vec2(1.0, 1.0);
    bw = vec3(1.0 - bf.x, bf.x - bf.y, bf.y);
  } else {
    v1 = bi;
    v2 = bi + vec2(0.0, 1.0);
    v3 = bi + vec2(1.0, 1.0);
    bw = vec3(1.0 - bf.y, bf.y - bf.x, bf.x);
  }
  vec3 w2 = bw * bw;
  vec3 w4 = w2 * w2;
  vec3 w = w4 * w4;
  w /= max(w.x + w.y + w.z, 1e-6);

  SurfaceSample outS;
  outS.alb = vec3(0.0);
  outS.alpha = 0.0;
  outS.mr = vec4(0.0);
  outS.rawN = vec3(0.0);
  outS.normalLen = 0.0;
  outS.height = 0.0;
  float wSum = 0.0;
  if (w.x > 0.02) {
    int r1 = int(floor(sd_hash12(v1 + vec2(17.3, 4.1)) * 4.0)) & 3;
    SurfaceSample t1 = sample_raw_tap_rot(uv, ddx, ddy, sd_hash22(v1), r1, packed);
    outS.alb += t1.alb * w.x;
    outS.alpha += t1.alpha * w.x;
    outS.mr += t1.mr * w.x;
    outS.rawN += t1.rawN * w.x;
    outS.normalLen += t1.normalLen * w.x;
    outS.height += t1.height * w.x;
    wSum += w.x;
  }
  if (w.y > 0.02) {
    int r2 = int(floor(sd_hash12(v2 + vec2(17.3, 4.1)) * 4.0)) & 3;
    SurfaceSample t2 = sample_raw_tap_rot(uv, ddx, ddy, sd_hash22(v2), r2, packed);
    outS.alb += t2.alb * w.y;
    outS.alpha += t2.alpha * w.y;
    outS.mr += t2.mr * w.y;
    outS.rawN += t2.rawN * w.y;
    outS.normalLen += t2.normalLen * w.y;
    outS.height += t2.height * w.y;
    wSum += w.y;
  }
  if (w.z > 0.02) {
    int r3 = int(floor(sd_hash12(v3 + vec2(17.3, 4.1)) * 4.0)) & 3;
    SurfaceSample t3 = sample_raw_tap_rot(uv, ddx, ddy, sd_hash22(v3), r3, packed);
    outS.alb += t3.alb * w.z;
    outS.alpha += t3.alpha * w.z;
    outS.mr += t3.mr * w.z;
    outS.rawN += t3.rawN * w.z;
    outS.normalLen += t3.normalLen * w.z;
    outS.height += t3.height * w.z;
    wSum += w.z;
  }
  float invW = 1.0 / max(wSum, 1e-6);
  outS.alb *= invW;
  outS.alpha *= invW;
  outS.mr *= invW;
  outS.rawN *= invW;
  outS.normalLen *= invW;
  outS.height *= invW;
  return outS;
}

SurfaceSample sample_plank_seg(
  vec2 uv, vec2 ddx, vec2 ddy, float plankRow, float plankLocalV, float segIdx, bool packed
) {
  float srcRow = floor(sd_hash12(vec2(plankRow, segIdx * 7.13 + 1.9)) * PLANKS_PER_TILE);
  float uOff = sd_hash12(vec2(plankRow * 3.7 + 0.5, segIdx * 13.37 + 2.3));
  float flipU = sd_hash12(vec2(plankRow + 2.1, segIdx * 5.3 + 9.1)) > 0.5 ? -1.0 : 1.0;
  vec2 pUv = vec2(uv.x * flipU + uOff, (srcRow + plankLocalV) / PLANKS_PER_TILE + PLANK_GROOVE_V);
  vec2 pDdx = vec2(ddx.x * flipU, ddx.y);
  vec2 pDdy = vec2(ddy.x * flipU, ddy.y);
  SurfaceSample s = sample_raw_tap(pUv, pDdx, pDdy, packed);
  s.rawN.x *= flipU;
  float tone = 0.90 + 0.20 * sd_hash12(vec2(plankRow * 1.9 + 3.1, segIdx * 19.1 + 4.7));
  float warm = (sd_hash12(vec2(plankRow * 2.3 + 6.7, segIdx * 11.7 + 8.3)) - 0.5) * 0.09;
  s.alb *= vec3(tone * (1.0 + warm), tone, tone * (1.0 - warm));
  return s;
}

SurfaceSample sample_plank_stochastic(vec2 uv, vec2 ddx, vec2 ddy, bool packed) {
  float shiftedV = uv.y - PLANK_GROOVE_V;
  float plankRow = floor(shiftedV * PLANKS_PER_TILE);
  float plankLocalV = fract(shiftedV * PLANKS_PER_TILE);
  float rowStagger = sd_hash12(vec2(plankRow, 5.71));
  float uPos = uv.x / 0.85 + rowStagger;
  float seg0 = floor(uPos);
  float segF = fract(uPos);
  SurfaceSample s0 = sample_plank_seg(uv, ddx, ddy, plankRow, plankLocalV, seg0, packed);
  if (segF > 0.86) {
    float blend = smoothstep(0.86, 1.0, segF);
    SurfaceSample s1 = sample_plank_seg(uv, ddx, ddy, plankRow, plankLocalV, seg0 + 1.0, packed);
    s0.alb = mix(s0.alb, s1.alb, blend);
    s0.alpha = mix(s0.alpha, s1.alpha, blend);
    s0.mr = mix(s0.mr, s1.mr, blend);
    s0.rawN = mix(s0.rawN, s1.rawN, blend);
    s0.normalLen = mix(s0.normalLen, s1.normalLen, blend);
    s0.height = mix(s0.height, s1.height, blend);
  }
  return s0;
}

SurfaceSample sample_surface_plane(
  vec2 uv, vec2 ddx, vec2 ddy,
  bool packed, bool isoStoch, bool plankStoch,
  float detailScale, float detailStr
) {
  SurfaceSample s;
  if (plankStoch) {
    s = sample_plank_stochastic(uv, ddx, ddy, packed);
  } else if (isoStoch) {
    s = sample_iso_stochastic(uv, ddx, ddy, packed);
  } else {
    s = sample_raw_tap(uv, ddx, ddy, packed);
  }
  if (packed && detailStr > 0.0 && detailScale > 0.0) {
    float gradMag = max(length(ddx), length(ddy));
    float distFade = 1.0 - smoothstep(0.008, 0.045, gradMag);
    float dStr = detailStr * distFade;
    if (dStr > 0.002) {
      vec4 det = textureGrad(u_normalMap, uv * detailScale, ddx * detailScale, ddy * detailScale);
      float dnx = (det.r * 255.0 - 128.0) / 127.0;
      float dny = (det.g * 255.0 - 128.0) / 127.0;
      float dnz = sqrt(max(1.0 - dnx * dnx - dny * dny, 0.0));
      vec3 baseN = normalize(vec3(s.rawN.xy, max(s.rawN.z, 1e-4)));
      vec3 tN = vec3(baseN.xy, baseN.z + 1.0);
      vec3 uN = vec3(-dnx * dStr, -dny * dStr, max(dnz, 1e-4));
      s.rawN = normalize(tN * dot(tN, uN) / max(tN.z, 1e-4) - uN);
      s.mr.g = clamp(s.mr.g + (det.b - 0.5) * 0.28 * dStr, 0.04, 1.0);
      s.mr.r = clamp(s.mr.r * mix(1.0, det.a, 0.50 * dStr), 0.0, 1.0);
    }
  }
  return s;
}

// --- Unified surface weather helpers (surface_weather.rs) ---
const float SW_SNOW_CRIT_COS = 0.64278761; // cos(50 deg)
const float SW_SNOW_FLAT_COS = 0.81915204; // cos(35 deg)

float sw_value_noise2(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  float a = sd_hash12(i);
  float b = sd_hash12(i + vec2(1.0, 0.0));
  float c = sd_hash12(i + vec2(0.0, 1.0));
  float d = sd_hash12(i + vec2(1.0, 1.0));
  return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

float sw_puddle_hollow_height(vec2 xz) {
  float n1 = sw_value_noise2(xz * 0.55 + vec2(3.1, 1.7));
  float n2 = sw_value_noise2(xz * 1.45 + vec2(9.4, 5.2));
  return clamp(n1 * 0.68 + n2 * 0.32, 0.0, 1.0);
}

vec3 sw_puddle_ripple_normal(vec2 xz, float timeS, float rainStr) {
  if (rainStr <= 0.0) return vec3(0.0, 1.0, 0.0);
  vec2 g = xz * 2.4;
  vec2 ig = floor(g);
  vec2 dh = vec2(0.0);
  for (int dz = -1; dz <= 1; dz++) {
    for (int dx = -1; dx <= 1; dx++) {
      vec2 cell = ig + vec2(float(dx), float(dz));
      float h1 = sd_hash12(cell + vec2(13.7, 7.3));
      float h2 = sd_hash12(cell + vec2(29.1, 41.9));
      float h3 = sd_hash12(cell + vec2(53.3, 19.7));
      vec2 center = cell + vec2(0.2 + 0.6 * h1, 0.2 + 0.6 * h2);
      vec2 off = g - center;
      float dist = length(off);
      float age = fract(timeS * (0.75 + 0.55 * h3) + h3);
      float radius = age * 0.55;
      float delta = dist - radius;
      float env = exp(-delta * delta * 95.0) * (1.0 - age) * (1.0 - age);
      float waveGrad = (42.0 * cos(delta * 42.0) - 190.0 * delta * sin(delta * 42.0)) * env * 0.0045 * rainStr;
      if (dist > 1e-4) {
        dh += waveGrad * (off / dist);
      }
    }
  }
  return normalize(vec3(-dh.x, 1.0, -dh.y));
}

vec3 sw_wet_albedo(vec3 dry, float wet, float porosity, float metallic) {
  float wp = clamp(wet, 0.0, 1.0) * clamp(porosity, 0.0, 1.0) * (1.0 - clamp(metallic, 0.0, 1.0));
  if (wp <= 0.0) return dry;
  float scale = 1.0 - 0.65 * wp;
  vec3 sat = mix(vec3(1.0), clamp(dry * 0.4 + 0.6, 0.0, 1.0), 0.35 * wp);
  return clamp(dry * scale * sat, 0.0, 1.0);
}

float sw_snow_slope_retention(vec3 nGeom) {
  if (nGeom.y <= SW_SNOW_CRIT_COS) return 0.0;
  if (nGeom.y >= SW_SNOW_FLAT_COS) return 1.0;
  return clamp((nGeom.y - SW_SNOW_CRIT_COS) / (SW_SNOW_FLAT_COS - SW_SNOW_CRIT_COS), 0.0, 1.0);
}

// --- Layered terrain material evaluation (8 scanned/procedural materials in a
//     4x2 packed atlas, driven by toroidal clipmap splat + far-colour bands) ---

int terrain_mod_pos(int a, int m) {
  int r = a % m;
  return r < 0 ? r + m : r;
}

vec3 terrain_srgb_to_linear(vec3 c) {
  c = clamp(c, 0.0, 1.0);
  return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
}

vec4 terrain_fetch_band(int band, int gx, int gz, int base_x, int base_z, int tile, int level) {
  int tx = terrain_mod_pos(base_x + gx, tile);
  int tz = terrain_mod_pos(base_z + gz, tile);
  return texelFetch(u_heightMap, ivec2(level * tile + tx, band * tile + tz), 0);
}

vec4 terrain_bilerp_band(int band, vec2 gc, int base_x, int base_z, int tile, int level) {
  int gx0 = int(floor(gc.x));
  int gz0 = int(floor(gc.y));
  vec2 f = gc - vec2(float(gx0), float(gz0));
  vec4 c00 = terrain_fetch_band(band, gx0, gz0, base_x, base_z, tile, level);
  vec4 c10 = terrain_fetch_band(band, gx0 + 1, gz0, base_x, base_z, tile, level);
  vec4 c01 = terrain_fetch_band(band, gx0, gz0 + 1, base_x, base_z, tile, level);
  vec4 c11 = terrain_fetch_band(band, gx0 + 1, gz0 + 1, base_x, base_z, tile, level);
  return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

float terrain_layer_height(int layer, vec2 uv, vec2 tileDim) {
  vec2 inset = 0.5 / max(tileDim, vec2(16.0));
  vec2 local = inset + fract(uv) * (1.0 - 2.0 * inset);
  vec2 auv = (vec2(float(layer & 3), float(layer >> 2)) + local) * vec2(0.25, 0.5);
  return textureLod(u_albedoMap, auv, 0.0).a;
}

vec2 terrain_pom_uv(vec2 uv, int l0, float w0, int l1, float w1, vec3 n, vec3 v, float depth, vec2 tileDim) {
  vec3 t = vec3(1.0, 0.0, 0.0) - n * n.x;
  if (dot(t, t) < 1e-8) return uv;
  t = normalize(t);
  vec3 b = normalize(cross(n, t));
  vec3 vts = vec3(dot(v, t), dot(v, b), max(dot(v, n), 0.35));
  vec2 maxOff = (vts.xy / vts.z) * depth;
  const int TERRAIN_POM_STEPS = 4;
  vec2 dUv = maxOff / float(TERRAIN_POM_STEPS);
  float dLayer = 1.0 / float(TERRAIN_POM_STEPS);
  float curLayer = 0.0;
  vec2 curUv = uv;
  float wPair = max(w0 + w1, 1e-4);
  float hStart = (terrain_layer_height(l0, curUv, tileDim) * w0
    + (w1 > 0.02 ? terrain_layer_height(l1, curUv, tileDim) * w1 : 0.0)) / wPair;
  float curDepth = 1.0 - hStart;
  for (int i = 0; i < TERRAIN_POM_STEPS; i++) {
    if (curLayer >= curDepth) break;
    curUv -= dUv;
    float h = (terrain_layer_height(l0, curUv, tileDim) * w0
      + (w1 > 0.02 ? terrain_layer_height(l1, curUv, tileDim) * w1 : 0.0)) / wPair;
    curDepth = 1.0 - h;
    curLayer += dLayer;
  }
  vec2 prevUv = curUv + dUv;
  float hPrev = (terrain_layer_height(l0, prevUv, tileDim) * w0
    + (w1 > 0.02 ? terrain_layer_height(l1, prevUv, tileDim) * w1 : 0.0)) / wPair;
  float afterDepth = curDepth - curLayer;
  float beforeDepth = (1.0 - hPrev) - (curLayer - dLayer);
  float denom = afterDepth - beforeDepth;
  float wt = abs(denom) > 1e-5 ? clamp(afterDepth / denom, 0.0, 1.0) : 0.0;
  return mix(curUv, prevUv, wt);
}

struct TerrainTap {
  vec3 alb;
  float height;
  vec3 worldN;
  float rough;
  float ao;
};

TerrainTap terrain_sample_plane(
  int layer, vec2 uv, vec2 ddx, vec2 ddy, vec2 tileDim, vec3 baseN, float nStr, int axis
) {
  vec2 ddxC = clamp(ddx * vec2(0.25, 0.5), vec2(-0.015, -0.030), vec2(0.015, 0.030));
  vec2 ddyC = clamp(ddy * vec2(0.25, 0.5), vec2(-0.015, -0.030), vec2(0.015, 0.030));
  vec2 gTile = vec2(max(abs(ddxC.x), abs(ddyC.x)) * 4.0, max(abs(ddxC.y), abs(ddyC.y)) * 2.0);
  vec2 inset = clamp(max(gTile * 0.75, 0.5 / max(tileDim, vec2(16.0))), vec2(0.002), vec2(0.08));
  vec2 local = inset + fract(uv) * (1.0 - 2.0 * inset);
  vec2 auv = (vec2(float(layer & 3), float(layer >> 2)) + local) * vec2(0.25, 0.5);
  vec4 ah = textureGrad(u_albedoMap, auv, ddxC, ddyC);
  vec4 nra = textureGrad(u_metalRoughMap, auv, ddxC, ddyC);
  vec2 tn = ((nra.rg * 255.0 - 128.0) / 127.0) * nStr;
  vec3 wn;
  if (axis == 1) {
    wn = normalize(vec3(baseN.x + tn.x, baseN.y, baseN.z + tn.y));
  } else if (axis == 0) {
    float sx = baseN.x >= 0.0 ? 1.0 : -1.0;
    wn = normalize(vec3(baseN.x, baseN.y + tn.y, baseN.z + tn.x * sx));
  } else {
    float sz = baseN.z >= 0.0 ? 1.0 : -1.0;
    wn = normalize(vec3(baseN.x + tn.x * sz, baseN.y + tn.y, baseN.z));
  }
  TerrainTap tap;
  tap.alb = ah.rgb;
  tap.height = ah.a;
  tap.worldN = wn;
  tap.rough = nra.b;
  tap.ao = nra.a;
  return tap;
}

TerrainTap terrain_sample_layer(
  int layer,
  vec2 uvX, vec2 ddxX, vec2 ddyX,
  vec2 uvY, vec2 ddxY, vec2 ddyY,
  vec2 uvZ, vec2 ddxZ, vec2 ddyZ,
  vec3 tw, vec2 tileDim, vec3 baseN, float nStr
) {
  if (tw.y > 0.96) {
    return terrain_sample_plane(layer, uvY, ddxY, ddyY, tileDim, baseN, nStr, 1);
  }
  TerrainTap acc;
  acc.alb = vec3(0.0);
  acc.height = 0.0;
  acc.worldN = vec3(0.0);
  acc.rough = 0.0;
  acc.ao = 0.0;
  float wSum = 0.0;
  if (tw.x > 0.04) {
    TerrainTap tx = terrain_sample_plane(layer, uvX, ddxX, ddyX, tileDim, baseN, nStr, 0);
    acc.alb += tx.alb * tw.x;
    acc.height += tx.height * tw.x;
    acc.worldN += tx.worldN * tw.x;
    acc.rough += tx.rough * tw.x;
    acc.ao += tx.ao * tw.x;
    wSum += tw.x;
  }
  if (tw.y > 0.04) {
    TerrainTap ty = terrain_sample_plane(layer, uvY, ddxY, ddyY, tileDim, baseN, nStr, 1);
    acc.alb += ty.alb * tw.y;
    acc.height += ty.height * tw.y;
    acc.worldN += ty.worldN * tw.y;
    acc.rough += ty.rough * tw.y;
    acc.ao += ty.ao * tw.y;
    wSum += tw.y;
  }
  if (tw.z > 0.04) {
    TerrainTap tz = terrain_sample_plane(layer, uvZ, ddxZ, ddyZ, tileDim, baseN, nStr, 2);
    acc.alb += tz.alb * tw.z;
    acc.height += tz.height * tw.z;
    acc.worldN += tz.worldN * tw.z;
    acc.rough += tz.rough * tw.z;
    acc.ao += tz.ao * tw.z;
    wSum += tw.z;
  }
  float invW = 1.0 / max(wSum, 1e-5);
  acc.alb *= invW;
  acc.height *= invW;
  acc.worldN = dot(acc.worldN, acc.worldN) > 1e-10 ? normalize(acc.worldN) : baseN;
  acc.rough *= invW;
  acc.ao *= invW;
  return acc;
}

// Exact single-texel fetch from 2D shadow array slot s (R32F, NEAREST).
float fetch_shadow_2d(int s, ivec2 tc) {
  return texelFetch(u_shadowMaps, ivec3(tc, s), 0).r;
}

// Nearest distance sample from point-light cube shadow slot s.
float sample_shadow_cube(int s, vec3 d) {
  if (s == 0) return textureLod(u_shadowCube0, d, 0.0).r;
  if (s == 1) return textureLod(u_shadowCube1, d, 0.0).r;
  if (s == 2) return textureLod(u_shadowCube2, d, 0.0).r;
  return textureLod(u_shadowCube3, d, 0.0).r;
}

// Single-texel distance lookup inside a 2D map (or cascade quadrant).
float stored_2d(int s, mat4 mat, ivec2 origin, int dim, vec3 q) {
  vec4 c = mat * vec4(q, 1.0);
  if (c.w <= 0.0) return NOTHING;
  vec2 uv = c.xy / c.w * 0.5 + 0.5;
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return NOTHING;
  ivec2 tc = clamp(ivec2(floor(uv * float(dim))), ivec2(0), ivec2(dim - 1)) + origin;
  return fetch_shadow_2d(s, tc);
}

// shadow.rs `compare_bilinear`: 2x2 texelFetch comparison with bilinear
// weights on the 0/1 results (never averages raw distances).
float compare_bilinear_2d(int s, vec2 uv, ivec2 origin, int dim, float refDist) {
  if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return 1.0;
  vec2 p = uv * float(dim) - 0.5;
  ivec2 i0 = ivec2(floor(p));
  vec2 f = p - vec2(i0);
  ivec2 hi = ivec2(dim - 1);
  ivec2 c0 = clamp(i0, ivec2(0), hi) + origin;
  ivec2 c1 = clamp(i0 + ivec2(1), ivec2(0), hi) + origin;
  float b00 = fetch_shadow_2d(s, ivec2(c0.x, c0.y)) < refDist ? 0.0 : 1.0;
  float b10 = fetch_shadow_2d(s, ivec2(c1.x, c0.y)) < refDist ? 0.0 : 1.0;
  float b01 = fetch_shadow_2d(s, ivec2(c0.x, c1.y)) < refDist ? 0.0 : 1.0;
  float b11 = fetch_shadow_2d(s, ivec2(c1.x, c1.y)) < refDist ? 0.0 : 1.0;
  return mix(mix(b00, b10, f.x), mix(b01, b11, f.x), f.y);
}

// Face-local 2x2 bilinear shadow comparison on a point-light cube map, using
// the OpenGL cube-face (sc, tc) table verified by `cube_faces_match_gpu_sampling`.
float compare_bilinear_cube(int s, vec3 d, float res, float refDist) {
  vec3 ad = abs(d);
  vec3 fn;
  vec3 du;
  vec3 dv;
  float u;
  float v;
  if (ad.x >= ad.y && ad.x >= ad.z) {
    float ma = max(ad.x, 1e-6);
    if (d.x >= 0.0) {
      fn = vec3(1.0, 0.0, 0.0); du = vec3(0.0, 0.0, -1.0); dv = vec3(0.0, -1.0, 0.0);
      u = -d.z / ma; v = -d.y / ma;
    } else {
      fn = vec3(-1.0, 0.0, 0.0); du = vec3(0.0, 0.0, 1.0); dv = vec3(0.0, -1.0, 0.0);
      u = d.z / ma; v = -d.y / ma;
    }
  } else if (ad.y >= ad.x && ad.y >= ad.z) {
    float ma = max(ad.y, 1e-6);
    if (d.y >= 0.0) {
      fn = vec3(0.0, 1.0, 0.0); du = vec3(1.0, 0.0, 0.0); dv = vec3(0.0, 0.0, 1.0);
      u = d.x / ma; v = d.z / ma;
    } else {
      fn = vec3(0.0, -1.0, 0.0); du = vec3(1.0, 0.0, 0.0); dv = vec3(0.0, 0.0, -1.0);
      u = d.x / ma; v = -d.z / ma;
    }
  } else {
    float ma = max(ad.z, 1e-6);
    if (d.z >= 0.0) {
      fn = vec3(0.0, 0.0, 1.0); du = vec3(1.0, 0.0, 0.0); dv = vec3(0.0, -1.0, 0.0);
      u = d.x / ma; v = -d.y / ma;
    } else {
      fn = vec3(0.0, 0.0, -1.0); du = vec3(-1.0, 0.0, 0.0); dv = vec3(0.0, -1.0, 0.0);
      u = -d.x / ma; v = -d.y / ma;
    }
  }
  vec2 p = (vec2(u, v) * 0.5 + 0.5) * res - 0.5;
  vec2 i0 = floor(p);
  vec2 f = p - i0;
  float invRes = 2.0 / max(res, 1.0);
  vec2 ndc0 = (i0 + 0.5) * invRes - 1.0;
  vec2 ndc1 = ndc0 + invRes;
  float b00 = sample_shadow_cube(s, fn + du * ndc0.x + dv * ndc0.y) < refDist ? 0.0 : 1.0;
  float b10 = sample_shadow_cube(s, fn + du * ndc1.x + dv * ndc0.y) < refDist ? 0.0 : 1.0;
  float b01 = sample_shadow_cube(s, fn + du * ndc0.x + dv * ndc1.y) < refDist ? 0.0 : 1.0;
  float b11 = sample_shadow_cube(s, fn + du * ndc1.x + dv * ndc1.y) < refDist ? 0.0 : 1.0;
  return mix(mix(b00, b10, f.x), mix(b01, b11, f.x), f.y);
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

// Evaluates PCSS + 12-tap bilinear-weighted PCF on one shadow map or cascade.
float shadow_factor_slice(
  int s, int kind, mat4 mat, ivec2 origin, int dim, float texel, float size,
  vec3 x, vec3 n, vec3 l, vec3 lp, mat2 rot
) {
  bool sun = kind == 0;
  float nl = clamp(dot(n, l), 0.0, 1.0);
  float sinTheta = sqrt(max(1.0 - nl * nl, 0.0));
  float nOff = texel * (NORMAL_BIAS_BASE + NORMAL_BIAS_SLOPE * sinTheta);
  vec3 p = x + n * nOff;
  float dr = sun ? -dot(p, lp) : length(p - lp);
  float dr2 = dr * dr;
  float pDist = dot(p - lp, -n);
  float bias = texel * (BIAS_CONSTANT + BIAS_SLOPE * slope_of(nl));
  float follow = 1.0 / max(nl, 1.0 / sqrt(1.0 + MAX_SLOPE * MAX_SLOPE));
  vec3 ray = -l;
  vec3 ta = normalize(cross(ray, abs(ray.y) < 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
  vec3 tb = cross(ray, ta);

  float minRadius = MIN_FILTER_TEXELS * texel;
  float limit = MAX_FILTER_TEXELS * texel;
  float search = clamp(sun ? size * 4.0 : size * 3.0, minRadius, limit);
  float maxSearchDelta = MAX_SLOPE * search;
  float pDistPos = max(pDist, 1e-4);
  float sum = 0.0;
  float found = 0.0;
  for (int i = 0; i < PCF_TAPS; i++) {
    vec2 o = rot * POISSON_12[i] * search;
    vec3 off = ta * o.x + tb * o.y;
    float d = kind == 2 ? sample_shadow_cube(s, (p + off) - lp) : stored_2d(s, mat, origin, dim, p + off);
    float offN = dot(off, n);
    float expected = sun
      ? (dr + offN * follow)
      : clamp(pDistPos * sqrt(dr2 + dot(o, o)) / max(pDistPos - offN, 0.05 * dr), max(dr - maxSearchDelta, NEAR), dr + maxSearchDelta);
    if (d < expected - bias) {
      sum += d;
      found += 1.0;
    }
  }
  if (found == 0.0) return 1.0;
  float radius = clamp(penumbra_width(size, dr, sum / found, sun), minRadius, limit);
  float maxPcfDelta = MAX_SLOPE * radius;
  float lit = 0.0;
  for (int i = 0; i < PCF_TAPS; i++) {
    vec2 o = rot * POISSON_12[i] * radius;
    vec3 off = ta * o.x + tb * o.y;
    float offN = dot(off, n);
    float expected = sun
      ? (dr + offN * follow)
      : clamp(pDistPos * sqrt(dr2 + dot(o, o)) / max(pDistPos - offN, 0.05 * dr), max(dr - maxPcfDelta, NEAR), dr + maxPcfDelta);
    float refDist = expected - bias;
    if (kind == 2) {
      lit += compare_bilinear_cube(s, (p + off) - lp, float(dim), refDist);
    } else {
      vec4 c = mat * vec4(p + off, 1.0);
      lit += c.w <= 0.0 ? 1.0 : compare_bilinear_2d(s, c.xy / c.w * 0.5 + 0.5, origin, dim, refDist);
    }
  }
  return lit / float(PCF_TAPS);
}

// How much of light lp (kind from the slot) reaches world point x with
// normal n, from 0 (shadowed) to 1 (lit), through shadow slot s.
// Uses per-frame temporal interleaved-gradient-noise disc rotation, bilinear-
// weighted 2x2 comparisons, a 1.5-texel minimum filter floor, and view-depth
// cascade selection with a 10% blend band for directional sun/moon maps.
float shadow_factor(int s, vec3 x, vec3 n, vec3 l, vec3 lp) {
  vec4 prm = u_shadowParams[s];
  int kind = int(prm.z + 0.5);
  bool sun = kind == 0;
  if (sun) lp = normalize(lp);
  vec2 ignCoord = gl_FragCoord.xy + 5.588238 * mod(u_shadowFrame, 16.0);
  float ang = 6.2831853 * fract(52.9829189 * fract(dot(ignCoord, vec2(0.06711056, 0.00583715))));
  mat2 rot = mat2(cos(ang), sin(ang), -sin(ang), cos(ang));

  bool cascaded = sun && u_shadowCascadeSplits.w > 0.5 && int(u_shadowCascadeSplits.w - 0.5) == s;
  int q = cascaded ? int(u_shadowCascadeTexels.w + 0.5) : int(prm.w + 0.5);
  int baseCascade = 0;
  float blendW = 0.0;
  if (cascaded) {
    float viewDepth = dot(x - u_eye.xyz, u_shadowCascadeDir.xyz);
    float s0 = u_shadowCascadeSplits.x;
    float s1 = u_shadowCascadeSplits.y;
    float cNear = u_shadowCascadeDir.w;
    baseCascade = viewDepth <= s0 ? 0 : (viewDepth <= s1 ? 1 : 2);
    if (baseCascade == 0) {
      float band = max(0.1 * (s0 - cNear), 0.05);
      blendW = smoothstep(s0 - band, s0, viewDepth);
    } else if (baseCascade == 1) {
      float band = max(0.1 * (s1 - s0), 0.05);
      blendW = smoothstep(s1 - band, s1, viewDepth);
    }
  }

  float vis = 1.0;
  for (int pass = 0; pass < 2; pass++) {
    if (pass == 1 && blendW <= 0.0) break;
    int ci = cascaded ? (pass == 0 ? baseCascade : baseCascade + 1) : 0;
    mat4 cm = (!cascaded || ci == 0) ? u_shadowMat[s] : (ci == 1 ? u_shadowCascadeMat1 : u_shadowCascadeMat2);
    ivec2 co = (!cascaded || ci == 0) ? ivec2(0, 0) : (ci == 1 ? ivec2(q, 0) : ivec2(0, q));
    float ct = cascaded
      ? (ci == 0 ? u_shadowCascadeTexels.x : (ci == 1 ? u_shadowCascadeTexels.y : u_shadowCascadeTexels.z))
      : (sun ? prm.x : prm.x * length(lp - x));
    float vPass = shadow_factor_slice(s, kind, cm, co, q, ct, prm.y, x, n, l, lp, rot);
    vis = pass == 0 ? vPass : mix(vis, vPass, blendW);
  }
  return vis;
}

float bayer4x4(vec2 coord) {
  int x = int(coord.x) & 3;
  int y = int(coord.y) & 3;
  const float tbl[16] = float[16](
     0.0,  8.0,  2.0, 10.0,
    12.0,  4.0, 14.0,  6.0,
     3.0, 11.0,  1.0,  9.0,
    15.0,  7.0, 13.0,  5.0
  );
  return (tbl[(y << 2) | x] + 0.5) / 16.0;
}

void main() {
  // Precompute UV & triplanar derivatives in uniform control flow for textureGrad.
  vec2 baseUv = v_uv * u_uvScale.xy + u_triplanar.xy;
  vec2 ddx_uv = dFdx(baseUv);
  vec2 ddy_uv = dFdy(baseUv);
  float ts = u_triplanar.z > 0.0 ? u_triplanar.z : 1.0;
  vec2 uvX = v_world.zy * ts + u_triplanar.xy;
  vec2 uvY = v_world.xz * ts + u_triplanar.xy;
  vec2 uvZ = v_world.xy * ts + u_triplanar.xy;
  vec2 ddx_x = dFdx(uvX); vec2 ddy_x = dFdy(uvX);
  vec2 ddx_y = dFdx(uvY); vec2 ddy_y = dFdy(uvY);
  vec2 ddx_z = dFdx(uvZ); vec2 ddy_z = dFdy(uvZ);

  int sdFlags = int(u_surfaceDetail.w + 0.5);
  bool sdPacked = (sdFlags & 1) != 0;
  bool sdIsoStoch = (sdFlags & 2) != 0;
  bool sdPlankStoch = (sdFlags & 4) != 0;
  bool sdTerrain = (sdFlags & 8) != 0;
  float sdDetailScale = u_surfaceDetail.x;
  float sdDetailStr = u_surfaceDetail.y;

  vec3 n = normalize(v_normal);
  vec3 v = normalize(u_eye.xyz - v_world);
  // Two-sided foliage cards flip by gl_FrontFacing before normal mapping;
  // other thin surfaces flip whenever seen from behind.
  if (u_foliage.z > 0.5) {
    if (!gl_FrontFacing) n = -n;
  } else if (dot(n, v) < 0.0) {
    n = -n;
  }
  vec3 nGeom = n;
  vec3 texAlb;
  float texAlpha = 1.0;
  vec4 mr;
  float normalLen = 1.0;
  float surfHeight = 1.0;
  float terrainSnow = 0.0;
  if (sdTerrain) {
    vec3 geomN = n;
    vec3 terrainWorld = v_world + vec3(u_triplanar.x, 0.0, u_triplanar.y);
    float camDist = length(u_eye.xyz - v_world);
    int tBaseX = int(round(u_terrainAtlas.x));
    int tBaseZ = int(round(u_terrainAtlas.y));
    int tTile = max(int(round(u_terrainAtlas.z)), 1);
    int tLevel = int(round(u_terrainAtlas.w));
    float farMix = smoothstep(95.0, 340.0, camDist);
    int gxn = int(round(v_uv2.x));
    int gzn = int(round(v_uv2.y));
    vec4 band0 = terrain_fetch_band(0, gxn, gzn, tBaseX, tBaseZ, tTile, tLevel);
    if (band0.a < 0.98 && band0.b > 0.004) {
      band0 = terrain_bilerp_band(0, v_uv2, tBaseX, tBaseZ, tTile, tLevel);
    }
    vec4 splatA;
    vec4 splatB;
    if (farMix < 0.995) {
      splatA = terrain_bilerp_band(1, v_uv2, tBaseX, tBaseZ, tTile, tLevel);
      splatB = terrain_bilerp_band(2, v_uv2, tBaseX, tBaseZ, tTile, tLevel);
    } else {
      splatA = terrain_fetch_band(1, gxn, gzn, tBaseX, tBaseZ, tTile, tLevel);
      splatB = terrain_fetch_band(2, gxn, gzn, tBaseX, tBaseZ, tTile, tLevel);
    }
    terrainSnow = clamp(splatB.y, 0.0, 1.0);
    float wetW = clamp(splatB.z, 0.0, 1.0);
    vec3 farAlb = vec3(0.18);
    float farRough = 0.85;
    if (farMix > 0.005) {
      vec4 farRaw = terrain_bilerp_band(3, v_uv2, tBaseX, tBaseZ, tTile, tLevel);
      farAlb = terrain_srgb_to_linear(farRaw.rgb);
      farRough = clamp(farRaw.a, 0.16, 0.96);
    }

    vec3 surfAlb = farAlb;
    vec3 surfN = geomN;
    float surfRough = farRough;
    float surfAo = 1.0;

    if (farMix < 0.995) {
      float weights[8];
      weights[0] = splatA.r; weights[1] = splatA.g; weights[2] = splatA.b; weights[3] = splatA.a;
      weights[4] = splatB.r; weights[5] = splatB.g; weights[6] = splatB.b; weights[7] = splatB.a;
      int i0 = 0; float w0 = -1.0;
      int i1 = 1; float w1 = -1.0;
      int i2 = 2; float w2 = -1.0;
      for (int li = 0; li < 8; li++) {
        float wl = weights[li];
        if (wl > w0) {
          i2 = i1; w2 = w1;
          i1 = i0; w1 = w0;
          i0 = li; w0 = wl;
        } else if (wl > w1) {
          i2 = i1; w2 = w1;
          i1 = li; w1 = wl;
        } else if (wl > w2) {
          i2 = li; w2 = wl;
        }
      }
      w0 = max(w0, 0.0); w1 = max(w1, 0.0); w2 = max(w2, 0.0);
      float topSum = w0 + w1 + w2;
      if (topSum > 1e-4) {
        w0 /= topSum; w1 /= topSum; w2 /= topSum;
      } else {
        i0 = 0; w0 = 1.0; w1 = 0.0; w2 = 0.0;
      }

      vec2 tileDim = vec2(textureSize(u_albedoMap, 0)) * vec2(0.25, 0.5);
      vec2 tUvX = terrainWorld.zy * ts;
      vec2 tUvY = terrainWorld.xz * ts;
      vec2 tUvZ = terrainWorld.xy * ts;
      float pomDepth = u_parallax * (1.0 - smoothstep(14.0, 38.0, camDist)) * smoothstep(0.55, 0.85, geomN.y);
      if (pomDepth > 0.0005) {
        tUvY = terrain_pom_uv(tUvY, i0, w0, i1, w1, geomN, v, pomDepth, tileDim);
      }
      vec3 tw = triplanar_weights(geomN);
      float nStr = clamp(u_uvScale.z, 0.0, 1.5);
      TerrainTap tap0 = terrain_sample_layer(i0, tUvX, ddx_x, ddy_x, tUvY, ddx_y, ddy_y, tUvZ, ddx_z, ddy_z, tw, tileDim, geomN, nStr);
      float b0 = 1.0;
      float b1 = 0.0;
      float b2 = 0.0;
      TerrainTap tap1 = tap0;
      TerrainTap tap2 = tap0;
      if (w1 > 0.02) {
        tap1 = terrain_sample_layer(i1, tUvX, ddx_x, ddy_x, tUvY, ddx_y, ddy_y, tUvZ, ddx_z, ddy_z, tw, tileDim, geomN, nStr);
        if (w2 > 0.08) {
          tap2 = terrain_sample_layer(i2, tUvX, ddx_x, ddy_x, tUvY, ddx_y, ddy_y, tUvZ, ddx_z, ddy_z, tw, tileDim, geomN, nStr);
        }
        // Height-based layer blending so stones & rock poke cleanly through grass and soil.
        float blendDepth = 0.22;
        float s0 = tap0.height * 0.48 + w0;
        float s1 = tap1.height * 0.48 + w1;
        float s2 = w2 > 0.08 ? (tap2.height * 0.48 + w2) : -1.0;
        float sMax = max(s0, max(s1, s2));
        b0 = max(s0 - (sMax - blendDepth), 0.0);
        b1 = max(s1 - (sMax - blendDepth), 0.0);
        b2 = w2 > 0.08 ? max(s2 - (sMax - blendDepth), 0.0) : 0.0;
        float bSum = max(b0 + b1 + b2, 1e-5);
        b0 /= bSum; b1 /= bSum; b2 /= bSum;
      }
      vec3 detAlb = tap0.alb * b0 + tap1.alb * b1 + tap2.alb * b2;
      vec3 detN = normalize(tap0.worldN * b0 + tap1.worldN * b1 + tap2.worldN * b2);
      float detRough = tap0.rough * b0 + tap1.rough * b1 + tap2.rough * b2;
      float detAo = tap0.ao * b0 + tap1.ao * b1 + tap2.ao * b2;

      // High-frequency near detail normals, roughness and micro-AO (fades cleanly by ~75 m).
      float detFade = (1.0 - smoothstep(20.0, 75.0, camDist)) * sdDetailStr;
      if (detFade > 0.005 && sdDetailScale > 0.0) {
        vec4 det;
        if (tw.y > 0.96) {
          det = textureGrad(u_normalMap, tUvY * sdDetailScale, ddx_y * sdDetailScale, ddy_y * sdDetailScale);
        } else {
          det = textureGrad(u_normalMap, tUvY * sdDetailScale, ddx_y * sdDetailScale, ddy_y * sdDetailScale) * tw.y
              + textureGrad(u_normalMap, tUvX * sdDetailScale, ddx_x * sdDetailScale, ddy_x * sdDetailScale) * tw.x
              + textureGrad(u_normalMap, tUvZ * sdDetailScale, ddx_z * sdDetailScale, ddy_z * sdDetailScale) * tw.z;
        }
        vec2 dn = ((det.rg * 255.0 - 128.0) / 127.0) * detFade;
        vec3 dOff = tw.y > 0.96
          ? vec3(dn.x, 0.0, dn.y)
          : vec3(dn.x * (tw.y + tw.z), dn.y * (tw.x + tw.z), dn.y * tw.y + dn.x * tw.x);
        detN = normalize(detN + dOff);
        detRough = clamp(detRough + (det.b - 0.5) * 0.28 * detFade, 0.08, 0.98);
        detAo = clamp(detAo * mix(1.0, det.a, 0.55 * detFade), 0.35, 1.0);
      }
      surfAlb = mix(detAlb, farAlb, farMix);
      surfN = normalize(mix(detN, geomN, farMix));
      surfRough = mix(detRough, farRough, farMix);
      surfAo = mix(detAo, 1.0, farMix);
    }

    // World-space geological strata & rock fissures on steep cliff walls so
    // vertical faces read as authentic layered rock at any scale without stretching.
    float rockCliff = max(splatA.b, smoothstep(0.55, 0.85, 1.0 - clamp(geomN.y, 0.0, 1.0)));
    if (rockCliff > 0.06) {
      float warp = sd_value_noise2(terrainWorld.xz * 0.032 + vec2(2.1, 5.7)) * 6.5;
      float bed = sin((terrainWorld.y + warp) * 0.48) * 0.55 + sin((terrainWorld.y + warp * 1.4) * 1.35) * 0.30
                + (sd_value_noise2(vec2(terrainWorld.x * 0.04 + terrainWorld.z * 0.04, (terrainWorld.y + warp) * 0.35)) * 2.0 - 1.0) * 0.35;
      float crag = sd_value_noise3(terrainWorld * 0.14 + vec3(8.3, 3.1, 1.9)) * 2.0 - 1.0;
      float strataShade = 1.0 + rockCliff * (0.24 * bed + 0.18 * crag);
      surfAlb = clamp(surfAlb * strataShade, vec3(0.0), vec3(1.0));
      surfN = normalize(surfN + vec3(0.0, 0.32 * bed * rockCliff, 0.0) + vec3(crag, 0.0, -crag) * (0.18 * rockCliff));
      surfRough = clamp(surfRough + 0.08 * rockCliff * (0.5 - 0.5 * bed), 0.40, 0.98);
    }

    // Multi-octave world-space macro colour, roughness & far-slope relief
    // (16 m / 64 m / 256 m) eliminates tiling across 1 m to 20 km views.
    if (u_surfaceDetail.z > 0.0) {
      float m16 = sd_value_noise2(terrainWorld.xz * 0.0625 + vec2(1.7, 4.1));
      float m64 = sd_value_noise2(terrainWorld.xz * 0.015625 + vec2(9.2, 3.8));
      float m256 = sd_value_noise2(terrainWorld.xz * 0.00390625 + vec2(5.3, 7.9));
      float macro = (m16 * 0.35 + m64 * 0.40 + m256 * 0.25) * 2.0 - 1.0;
      float mWarm = sd_value_noise2(terrainWorld.xz * 0.03125 + vec2(7.1, 6.3)) * 2.0 - 1.0;
      float mv = u_surfaceDetail.z * (1.0 - 0.55 * terrainSnow);
      vec3 tintVar = vec3(
        1.0 + mv * (macro * 1.05 + mWarm * 0.28),
        1.0 + mv * (macro * 0.98),
        1.0 + mv * (macro * 1.05 - mWarm * 0.30)
      );
      surfAlb = clamp(surfAlb * tintVar, vec3(0.0), vec3(1.0));
      surfRough = clamp(surfRough * (1.0 - mv * macro * 0.42), 0.10, 0.98);
      if (farMix > 0.05) {
        float m16x = sd_value_noise2((terrainWorld.xz + vec2(4.0, 0.0)) * 0.0625 + vec2(1.7, 4.1));
        float m16z = sd_value_noise2((terrainWorld.xz + vec2(0.0, 4.0)) * 0.0625 + vec2(1.7, 4.1));
        vec2 farGrad = vec2(m16x - m16, m16z - m16) * (0.85 * farMix);
        surfN = normalize(surfN + vec3(farGrad.x, 0.0, farGrad.y));
      }
    }

    // Wet valley soil darkening & organic rainwater puddle sheen (world-space puddles
    // keep wet valleys glinting realistically without tile-edge contour artifacts).
    if (wetW > 0.02) {
      float puddleN = sd_value_noise2(terrainWorld.xz * 0.125 + vec2(3.7, 8.1));
      float puddle = smoothstep(0.52, 0.78, puddleN) * wetW * smoothstep(0.82, 0.98, geomN.y);
      surfAlb *= 1.0 - (0.14 * wetW + 0.16 * puddle) * (1.0 - terrainSnow);
      surfRough = mix(surfRough, mix(0.32, 0.12, puddle), wetW * 0.72);
      surfN = normalize(mix(surfN, vec3(0.0, 1.0, 0.0), puddle * 0.65));
    }

    // GroundLayers simulation-field overlays encoded in Band 0 (layer_code 251..=254)
    // while leaving standard landscape (255) and eroded bedrock (0..=5) untouched.
    float overlayCode = floor(band0.a * 255.0 + 0.5);
    if (overlayCode >= 250.5 && overlayCode <= 254.5) {
      vec4 ovBand = terrain_bilerp_band(0, v_uv2, tBaseX, tBaseZ, tTile, tLevel);
      float ovW = clamp(ovBand.b, 0.0, 1.0);
      if (overlayCode > 253.5) {
        // 254: Wildfire char and mottled ash preserving triplanar rock/soil relief.
        float ashN = sd_value_noise2(terrainWorld.xz * 0.55 + vec2(4.3, 1.9));
        float sootN = sd_value_noise2(terrainWorld.xz * 1.85 + vec2(9.1, 6.4));
        vec3 charcoal = mix(vec3(0.016, 0.015, 0.014), vec3(0.055, 0.052, 0.048), ashN * 0.65 + sootN * 0.35);
        float ashPatch = smoothstep(0.58, 0.88, ashN) * ovW;
        vec3 charCol = mix(charcoal, vec3(0.145, 0.140, 0.134), ashPatch * 0.62);
        surfAlb = mix(surfAlb, charCol, ovW);
        surfRough = mix(surfRough, 0.94, ovW * 0.85);
      } else if (overlayCode > 252.5) {
        // 253: Ablation blue glacial ice with subtle crevasse ogive banding.
        float crevN = sd_value_noise2(terrainWorld.xz * 0.42 + vec2(2.7, 7.3));
        float ogive = 0.5 + 0.5 * sin(terrainWorld.x * 1.15 + crevN * 3.5);
        vec3 blueIce = mix(vec3(0.085, 0.28, 0.52), vec3(0.24, 0.50, 0.72), 0.55 * crevN + 0.45 * ogive);
        surfAlb = mix(surfAlb, blueIce, ovW);
        surfRough = mix(surfRough, mix(0.20, 0.36, crevN), ovW * 0.85);
        surfN = normalize(surfN + vec3((ogive - 0.5) * 0.14 * ovW, 0.0, (crevN - 0.5) * 0.14 * ovW));
      } else if (overlayCode > 251.5) {
        // 252: Cooled dark volcanic basalt & vesicular scoria.
        float poreN = sd_value_noise2(terrainWorld.xz * 0.95 + vec2(6.2, 3.1));
        vec3 basalt = mix(vec3(0.022, 0.022, 0.025), vec3(0.058, 0.055, 0.052), poreN);
        surfAlb = mix(surfAlb, basalt, ovW);
        surfRough = mix(surfRough, mix(0.72, 0.92, poreN), ovW * 0.80);
      } else {
        // 251: General far-band albedo & roughness tint keeping full triplanar normal/detail relief.
        vec4 tintRaw = terrain_bilerp_band(3, v_uv2, tBaseX, tBaseZ, tTile, tLevel);
        vec3 tintAlb = terrain_srgb_to_linear(tintRaw.rgb);
        float tintRough = clamp(tintRaw.a, 0.14, 0.96);
        surfAlb = mix(surfAlb, tintAlb, ovW);
        surfRough = mix(surfRough, tintRough, ovW * 0.75);
      }
    } else if (band0.a < 0.98 && band0.b > 0.004) {
      // Eroded river/lake water overlay from Band 0 when terrain erosion encodes water.
      float wCode = band0.b * 255.0;
      if (wCode >= 127.5) {
        float depthT = clamp((wCode - 128.0) / 127.0, 0.0, 1.0);
        vec3 lakeCol = mix(vec3(0.05, 0.26, 0.34), vec3(0.015, 0.09, 0.20), depthT);
        surfAlb = mix(surfAlb, lakeCol, 0.92);
        surfRough = mix(surfRough, 0.12, 0.92);
        surfN = normalize(mix(surfN, vec3(0.0, 1.0, 0.0), 0.85));
      } else {
        float rivT = smoothstep(0.04, 0.65, wCode / 127.0);
        vec3 rivCol = mix(vec3(0.05, 0.20, 0.28), vec3(0.09, 0.30, 0.40), rivT);
        surfAlb = mix(surfAlb, rivCol, rivT * 0.85);
        surfRough = mix(surfRough, 0.16, rivT * 0.85);
      }
    }

    texAlb = surfAlb;
    mr = vec4(surfAo, surfRough, 0.0, 1.0);
    n = surfN;
    normalLen = 1.0;
  } else if (u_triplanar.w > 0.5) {
    vec3 tw = triplanar_weights(n);
    texAlb = vec3(0.0);
    texAlpha = 0.0;
    mr = vec4(0.0);
    surfHeight = 0.0;
    vec3 triN = vec3(0.0);
    float strength = clamp(u_uvScale.z, 0.0, 1.0);
    float triLen = 0.0;
    if (tw.x > 0.005) {
      SurfaceSample sx = sample_surface_plane(uvX, ddx_x, ddy_x, sdPacked, sdIsoStoch, sdPlankStoch, sdDetailScale, sdDetailStr);
      texAlb += sx.alb * tw.x;
      texAlpha += sx.alpha * tw.x;
      mr += sx.mr * tw.x;
      surfHeight += sx.height * tw.x;
      triLen += mix(1.0, clamp(sx.normalLen, 0.0, 1.0), strength) * tw.x;
      vec3 nx = vec3(sx.rawN.xy * u_uvScale.z, sx.rawN.z);
      triN += normalize(vec3(n.x, n.y + nx.y, n.z + nx.x)) * tw.x;
    }
    if (tw.y > 0.005) {
      SurfaceSample sy = sample_surface_plane(uvY, ddx_y, ddy_y, sdPacked, sdIsoStoch, sdPlankStoch, sdDetailScale, sdDetailStr);
      texAlb += sy.alb * tw.y;
      texAlpha += sy.alpha * tw.y;
      mr += sy.mr * tw.y;
      surfHeight += sy.height * tw.y;
      triLen += mix(1.0, clamp(sy.normalLen, 0.0, 1.0), strength) * tw.y;
      vec3 ny = vec3(sy.rawN.xy * u_uvScale.z, sy.rawN.z);
      triN += normalize(vec3(n.x + ny.x, n.y, n.z + ny.y)) * tw.y;
    }
    if (tw.z > 0.005) {
      SurfaceSample sz = sample_surface_plane(uvZ, ddx_z, ddy_z, sdPacked, sdIsoStoch, sdPlankStoch, sdDetailScale, sdDetailStr);
      texAlb += sz.alb * tw.z;
      texAlpha += sz.alpha * tw.z;
      mr += sz.mr * tw.z;
      surfHeight += sz.height * tw.z;
      triLen += mix(1.0, clamp(sz.normalLen, 0.0, 1.0), strength) * tw.z;
      vec3 nz = vec3(sz.rawN.xy * u_uvScale.z, sz.rawN.z);
      triN += normalize(vec3(n.x + nz.x, n.y + nz.y, n.z)) * tw.z;
    }
    normalLen = triLen > 0.0 ? triLen : 1.0;
    if (dot(triN, triN) > 1e-12) {
      float triNLen = length(triN);
      normalLen *= clamp(triNLen, 0.0, 1.0);
      n = triN / triNLen;
    }
  } else {
    vec2 uv = parallax_uv(baseUv, n, v);
    SurfaceSample sp = sample_surface_plane(uv, ddx_uv, ddy_uv, sdPacked, sdIsoStoch, sdPlankStoch, sdDetailScale, sdDetailStr);
    n = apply_tangent_normal(n, sp.rawN, sp.normalLen, normalLen);
    texAlb = sp.alb;
    texAlpha = sp.alpha;
    mr = sp.mr;
    surfHeight = sp.height;
  }
  if (u_foliage.x > 0.0 && texAlpha < u_foliage.x) discard;
  // Specular anti-aliasing (Toksvig + Tokuyoshi & Kaplanyan 2019) applied to
  // GGX, clearcoat and sheen lobes; zero on flat constant normals.
  float aaVar = specular_aa_variance(normalLen, dFdx(n), dFdy(n));
  // 4x4 Bayer ordered-dither LOD cross-fade (placed after derivative ops).
  float lodFade = (v_tint.a < 0.999) ? v_tint.a : u_lodFade.x;
  if (lodFade != 0.0 && lodFade < 0.999) {
    float thr = bayer4x4(gl_FragCoord.xy);
    if (lodFade > 0.0) {
      if (thr >= lodFade) discard;
    } else {
      if (thr < -lodFade) discard;
    }
  }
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

  vec3 color = u_color.rgb * v_tint.rgb * texAlb;
  float ao = (u_snow.x > 0.0 && u_snow.w > 0.5) ? 1.0 : mr.r;
  float baseRough = u_surface.x * mr.g;
  if (!sdTerrain && u_surfaceDetail.z > 0.0) {
    float m1 = sd_value_noise3(v_world * 0.45 + vec3(1.3, 2.7, 4.1));
    float m2 = sd_value_noise3(v_world * 1.35 + vec3(9.2, 5.4, 3.8));
    float macro = (m1 * 0.65 + m2 * 0.35) * 2.0 - 1.0;
    float mWarm = sd_value_noise3(v_world * 0.35 + vec3(7.1, 1.9, 6.3)) * 2.0 - 1.0;
    float mv = u_surfaceDetail.z;
    vec3 tintVar = vec3(
      1.0 + mv * (macro * 0.85 + mWarm * 0.22),
      1.0 + mv * (macro * 0.80),
      1.0 + mv * (macro * 0.85 - mWarm * 0.25)
    );
    color = clamp(color * tintVar, vec3(0.0), vec3(1.0));
    baseRough = clamp(baseRough * (1.0 - mv * macro * 0.45), MIN_ROUGHNESS, 1.0);
  }
  float r = specular_aa_roughness(baseRough, aaVar);
  float a = r * r;
  float coatStr = clamp(u_coat.x, 0.0, 1.0);
  float coatRough = specular_aa_roughness(u_coat.y, aaVar);
  float sheenRough = specular_aa_roughness(u_sheen.w, aaVar);
  float metallic = clamp(u_surface.y * mr.b, 0.0, 1.0);
  float transmission = clamp(u_surface.z, 0.0, 1.0);
  float ior = u_surface.w > 0.0 ? u_surface.w : 1.5;

  // Lived-in per-vertex wear (crates/simbiguity-render/src/wear.rs):
  // R = dust cover, G = worn through (edges/scuffs), B = handling smudge, A = tint shift.
  if (u_wearBare.w > 0.5 && v_wear.r + v_wear.g + v_wear.b + v_wear.a > 0.001) {
    float hSample = clamp(surfHeight, 0.0, 1.0);
    float wDust = clamp(v_wear.r * mix(0.92, 1.08, 1.0 - hSample), 0.0, 1.0);
    float wWorn = clamp(v_wear.g * mix(0.85, 1.15, hSample), 0.0, 1.0);
    float wSmudge = clamp(v_wear.b, 0.0, 1.0);
    float wTint = clamp(v_wear.a, 0.0, 1.0);

    if (wTint > 0.0) {
      color = mix(color, u_wearTint.rgb, 0.72 * wTint);
      if (u_wearTint.w > 0.5) {
        r = mix(r, 0.78, 0.65 * wTint);
        metallic *= (1.0 - 0.70 * wTint);
      }
    }
    if (wWorn > 0.0) {
      color = mix(color, u_wearBare.rgb, 0.65 * wWorn);
      r = mix(r, max(r, 0.82), 0.60 * wWorn);
      coatStr *= (1.0 - 0.90 * wWorn);
    }
    if (wSmudge > 0.0) {
      r = mix(r, 0.44, 0.70 * wSmudge);
      coatRough = clamp(coatRough + 0.25 * wSmudge, MIN_ROUGHNESS, 1.0);
    }
    if (wDust > 0.0) {
      color = mix(color, vec3(0.56, 0.53, 0.47), 0.78 * wDust);
      r = mix(r, 0.96, 0.85 * wDust);
      metallic *= (1.0 - 0.85 * wDust);
      coatStr *= (1.0 - 0.90 * wDust);
    }
    a = r * r;
  }

  // Unified surface weather layer (surface_weather.rs): dust/grime by exposure
  // & AO, porosity-dependent wetness, standing puddles in height-map hollows
  // with rain ripple normals, and snow settling strictly on upward slopes.
  float snowCov = 0.0;
  float snowGlintStr = u_snow.z;
  float swActive = u_weatherSurface.x + u_weatherSurface.z + u_weatherSurface.w + u_weatherSnow.x;
  if (swActive > 0.0) {
    int waFlags = int(u_weatherAnim.w + 0.5);
    bool hasHMap = (waFlags & 1) != 0;
    bool hasPackedH = (waFlags & 2) != 0;
    bool fullPuddle = (waFlags & 4) != 0;
    float wet = clamp(u_weatherSurface.x, 0.0, 1.0);
    float porosity = clamp(u_weatherSurface.y, 0.0, 1.0);
    float puddleLvl = clamp(u_weatherSurface.z, 0.0, 1.0);
    float dustLvl = clamp(u_weatherSurface.w, 0.0, 1.0);
    float swExp = clamp(u_weatherSnow.w, 0.0, 1.0);

    // 1. Dust and crevice grime by exposure and ambient occlusion.
    if (dustLvl > 0.0) {
      float crevice = clamp(1.0 - ao, 0.0, 1.0);
      float wash = 1.0 - 0.85 * wet * swExp;
      float ledge = clamp(nGeom.y, 0.0, 1.0) * 0.55;
      float dustMask = clamp(dustLvl * (ledge * wash + crevice * 0.75), 0.0, 0.72);
      float grimeMask = clamp(dustLvl * crevice * 0.85, 0.0, 0.65);
      color = mix(color, vec3(0.36, 0.33, 0.28), dustMask);
      color = mix(color, vec3(0.10, 0.095, 0.085), grimeMask);
      float dg = max(dustMask, grimeMask);
      r = mix(r, 0.94, dg);
      metallic *= (1.0 - dg);
    }

    // 2. Standing water puddles in height-map hollows (upward faces only).
    float macroH = sw_puddle_hollow_height(v_world.xz);
    float hollowH = macroH;
    if (hasHMap) {
      float hm = textureLod(u_heightMap, baseUv, 0.0).r;
      hollowH = mix(macroH, hm, 0.55);
    } else if (hasPackedH) {
      hollowH = mix(macroH, surfHeight, 0.55);
    }
    float upMask = smoothstep(0.82, 0.96, nGeom.y);
    float puddleMask = 0.0;
    if (puddleLvl > 0.0 && upMask > 0.0) {
      if (fullPuddle || puddleLvl >= 0.999) {
        puddleMask = upMask * puddleLvl;
      } else {
        float depth = puddleLvl - hollowH;
        puddleMask = upMask * smoothstep(-0.04, 0.08, depth);
        float rim = upMask * smoothstep(-0.16, 0.02, depth);
        wet = max(wet, rim);
      }
    }
    wet = max(wet, puddleMask);

    // 3. Porosity-dependent wetness darkening + thin dielectric water sheen.
    if (wet > 0.0) {
      color = sw_wet_albedo(color, wet, porosity, metallic);
      r = mix(r, min(r, 0.10), wet * 0.85);
      float filmCoat = 0.55 * wet * (1.0 - metallic) * (1.0 - puddleMask);
      if (filmCoat > coatStr) {
        coatStr = filmCoat;
        coatRough = min(coatRough, 0.08);
      }
    }

    // 4. Mirror-smooth standing puddle water + expanding rain ripple normals.
    if (puddleMask > 0.0) {
      color *= (1.0 - 0.32 * puddleMask);
      r = mix(r, 0.015, puddleMask);
      metallic *= (1.0 - puddleMask);
      ior = mix(ior, 1.333, puddleMask);
      coatStr *= (1.0 - puddleMask);
      vec3 rippleN = sw_puddle_ripple_normal(v_world.xz, u_weatherAnim.y, u_weatherAnim.x * swExp);
      n = normalize(mix(n, rippleN, puddleMask));
    }
    a = r * r;

    // 5. Snow cover strictly on upward-facing surfaces (never walls/overhangs).
    if (u_weatherSnow.x > 0.0) {
      float snowUp = sw_snow_slope_retention(nGeom);
      float wSnowCov = clamp(u_weatherSnow.x * snowUp, 0.0, 1.0);
      if (wSnowCov > 0.0) {
        float sAlb = clamp(u_weatherSnow.y, 0.50, 0.95);
        vec3 snowColor = vec3(sAlb * 0.96, sAlb * 0.99, min(sAlb * 1.03, 0.97));
        float snowRough = mix(0.68, 0.84, clamp((sAlb - 0.50) / 0.35, 0.0, 1.0));
        color = mix(color, snowColor, wSnowCov);
        r = mix(r, snowRough, wSnowCov);
        a = r * r;
        metallic *= (1.0 - wSnowCov);
        transmission *= (1.0 - wSnowCov);
        ior = mix(ior, 1.309, wSnowCov);
        coatStr *= (1.0 - wSnowCov);
        snowCov = max(snowCov, wSnowCov);
        snowGlintStr = max(snowGlintStr, u_weatherSnow.z);
      }
    }
  }

  // Coverage-blended snow layer (masks uploaded from Rust in u_metalRoughMap.r
  // when u_snow.w > 0.5, or uniform coverage u_snow.x otherwise).
  if (u_snow.x > 0.0) {
    float mask = u_snow.w > 0.5 ? mr.r : 1.0;
    float legSnow = clamp(u_snow.x * mask, 0.0, 1.0);
    if (legSnow > 0.0) {
      float sAlb = clamp(u_snow.y, 0.45, 0.95);
      vec3 snowColor = vec3(sAlb * 0.96, sAlb * 0.99, min(sAlb * 1.03, 0.97));
      float snowRough = mix(0.68, 0.84, clamp((sAlb - 0.50) / 0.35, 0.0, 1.0));
      color = mix(color, snowColor, legSnow);
      r = mix(r, snowRough, legSnow);
      a = r * r;
      metallic = mix(metallic, 0.0, legSnow);
      transmission = mix(transmission, 0.0, legSnow);
      ior = mix(ior, 1.309, legSnow);
      snowCov = max(snowCov, legSnow);
    }
  }
  if (sdTerrain && terrainSnow > 0.01) {
    snowCov = max(snowCov, terrainSnow);
    snowGlintStr = max(snowGlintStr, 0.45);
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
  bool baked = u_bakedParams.x > 0.5;
  bool bakedUseLm = !sdTerrain && baked && u_bakedParams.y > 0.5 && v_uv2.x >= 0.0;
  bool probed = !baked && probe_covers(v_world);
  bool useSkyIbl = !baked && u_skySh6.w > 0.5 && (!probed || u_skyIblParams.w > 0.5);
  bool hasLiveRefl = !baked && u_reflProbeParams.x > 0.5;
  vec3 irradiance = baked
    ? (bakedUseLm
        ? baked_lightmap_irradiance(v_uv2)
        : (u_bakedBoxMin.w > 0.5 ? baked_volume_irradiance(v_world, n) : vec3(u_ambient)))
    : (probed && u_skyIblParams.w < 0.5
        ? probe_irradiance(v_world, n)
        : (useSkyIbl ? sky_sh_irradiance(n) : vec3(u_ambient)));
  vec3 spec;
  float coatFc = 0.0;
  vec3 diffF = fv;
  if (baked || probed || useSkyIbl || hasLiveRefl) {
    vec3 baseSpec;
    if (u_film.x > 0.5) {
      baseSpec = u_uvScale.w > 0.5
        ? env_brdf_multiscatter(fv, r, nv)
        : clamp(fv * env_brdf(vec3(1.0), r, nv), 0.0, 1.0);
    } else if (u_uvScale.w > 0.5) {
      baseSpec = env_brdf_multiscatter(f0, r, nv);
    } else {
      baseSpec = env_brdf(f0, r, nv);
    }
    diffF = baseSpec;
    if (coatStr > 0.0) {
      float c = clamp(coatStr, 0.0, 1.0);
      float coatSpec = env_brdf(vec3(DIELECTRIC_F0), coatRough, nv).x * c;
      coatFc = schlick_f(vec3(DIELECTRIC_F0), nv).x * c;
      spec = clamp(baseSpec * (1.0 - coatFc) + vec3(coatSpec), 0.0, 1.0);
    } else {
      spec = baseSpec;
    }
  } else {
    spec = fv;
  }
  float tdInd = clamp(u_transmissionDiffuse, 0.0, 1.0);
  vec3 diffuseIndirect = (1.0 - diffF) * color * (1.0 - metallic) * (1.0 - transmission) * (1.0 - tdInd) * irradiance * ao / PI;
  if (tdInd > 0.0) {
    vec3 backIrradiance = (probed && u_skyIblParams.w < 0.5)
      ? probe_irradiance(v_world, -n)
      : (useSkyIbl ? sky_sh_irradiance(-n) : vec3(u_ambient));
    vec3 transTintInd = u_foliage.y > 0.0 ? vec3(1.10, 1.04, 0.78) : vec3(1.0);
    diffuseIndirect += clamp(color * transTintInd, vec3(0.0), vec3(1.0)) * (1.0 - metallic) * (1.0 - transmission) * tdInd * backIrradiance * ao / PI;
  }
  if (snowCov > 0.0) {
    // Cool sky-scattered subsurface fill in snow shadows.
    diffuseIndirect += vec3(0.07, 0.13, 0.22) * color * snowCov * irradiance * ao / PI;
  }
  // Sheen and clearcoat indirect layers (brdf.rs `ambient` / bake.rs `charlie_directional_albedo`).
  vec3 sheenColor = clamp(u_sheen.rgb, 0.0, 1.0);
  float sheenMax = max(sheenColor.r, max(sheenColor.g, sheenColor.b));
  if (sheenMax > 0.0) {
    float sr = clamp(sheenRough, MIN_ROUGHNESS, 1.0);
    float eS = baked ? charlie_directional_albedo(nv, sr) : sheen_albedo_approx(nv, sr);
    float atten = clamp(1.0 - sheenMax * eS, 0.0, 1.0);
    diffuseIndirect = diffuseIndirect * atten + sheenColor * eS * irradiance / PI;
    spec *= atten;
  }
  if (!baked && !probed && !useSkyIbl && !hasLiveRefl && coatStr > 0.0) {
    coatFc = schlick_f(vec3(DIELECTRIC_F0), nv).x * clamp(coatStr, 0.0, 1.0);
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
  vec3 specEnv = irradiance / PI;
  if (!split) {
    vec3 reflDir = reflect(-v, n);
    if (baked) {
      specEnv = mix(baked_reflection(v_world, reflDir, r), irradiance / PI, r * r * (1.0 - metallic));
    } else {
      vec3 distantEnv = (useSkyIbl && u_skyIblParams.x > 0.5)
        ? sample_sky_ibl(reflDir, r)
        : (irradiance / PI);
      if (hasLiveRefl) {
        vec4 rp = sample_live_refl_probes(v_world, reflDir, r);
        float rpWeight = rp.a * (1.0 - r * r * (1.0 - metallic));
        specEnv = mix(distantEnv, rp.rgb, rpWeight);
      } else {
        specEnv = distantEnv;
      }
    }
  }
  float specHoriz = split ? 1.0 : horizon_occlusion(dot(reflect(-v, n), nGeom));
  float specOcc = specular_occlusion(nv, ao, r);
  vec3 foliageSpec = (u_foliage.x > 0.0 || u_foliage.y > 0.0) ? (spec * (0.08 + 0.18 * nv)) : spec;
  vec3 specIndirect = foliageSpec * specOcc * specHoriz * specEnv;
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

  bool isSpectralSurface = (u_spectralLo.x + u_spectralLo.y + u_spectralLo.z + u_spectralLo.w
                          + u_spectralHi.x + u_spectralHi.y + u_spectralHi.z + u_spectralHi.w) > 0.0;
  vec4 bandDiffLo = vec4(0.0);
  vec4 bandDiffHi = vec4(0.0);
  vec4 bandSpecLo = vec4(0.0);
  vec4 bandSpecHi = vec4(0.0);

  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= u_lightCount) break;
    vec4 p = u_lights[i * 4];
    vec4 c = u_lights[i * 4 + 1];
    vec4 s = u_lights[i * 4 + 2];
    vec4 k = u_lights[i * 4 + 3];
    int lightKind = int(p.w + 0.5);
    int slot = int(k.z + 0.5) - 1;
    vec3 tint = c.rgb;
    vec4 lBandLo = isSpectralSurface ? u_lightBands[i * 2] : vec4(0.0);
    vec4 lBandHi = isSpectralSurface ? u_lightBands[i * 2 + 1] : vec4(0.0);
    bool useSpectralLight = isSpectralSurface
      && ((lBandLo.x + lBandLo.y + lBandLo.z + lBandLo.w + lBandHi.x + lBandHi.y + lBandHi.z + lBandHi.w) > 0.0);
    float specScale = 1.0;

    vec3 toLight = p.xyz - v_world;
    float d2 = max(dot(toLight, toLight), 1e-8);
    float d = sqrt(d2);
    vec3 lCenter = lightKind == 0 ? normalize(p.xyz) : (toLight / d);

    // Single shared shadow_factor call site per light so the shader compiler
    // never duplicates the 32-tap PCSS routine across light-shape branches.
    bool hasBackTrans = !isSss && u_transmissionDiffuse > 0.0;
    bool wantShadow = slot >= 0 && (lightKind >= 4 || dot(n, lCenter) > 0.0 || hasBackTrans);
    vec3 shadowN = dot(n, lCenter) >= 0.0 ? n : -n;
    float shadowVis = wantShadow ? shadow_factor(slot, v_world, shadowN, lCenter, p.xyz) : 1.0;

    // Area lights: 5 = tube (ribbon LTC), 6 = rectangle (quad LTC).
    if (lightKind == 5 || lightKind == 6) {
      float atten = range_window(d, s.w) * shadowVis;
      if (atten <= 0.0) continue;
      vec3 halfR;
      vec3 halfU;
      bool twoSided = (lightKind == 5);
      if (lightKind == 5) {
        vec3 dir = normalize(s.xyz);
        vec3 sideRaw = cross(dir, v_world - p.xyz);
        vec3 side = dot(sideRaw, sideRaw) > 1e-10
          ? normalize(sideRaw)
          : normalize(cross(dir, abs(dir.x) < 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0)));
        halfR = dir * max(k.x, 1e-4);
        halfU = side * max(k.y, 1e-4);
      } else {
        float halfW = max(length(s.xyz), 1e-4);
        vec3 rDir = s.xyz / halfW;
        vec3 b1 = normalize(cross(rDir, abs(rDir.y) < 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
        vec3 b2 = cross(rDir, b1);
        vec3 uDir = b1 * cos(k.x) + b2 * sin(k.x);
        halfR = rDir * halfW;
        halfU = uDir * max(k.y, 1e-4);
      }
      if (k.w > 0.5) {
        vec3 iesAxis = lightKind == 6 ? normalize(cross(halfR, halfU)) : normalize(s.xyz);
        atten *= sample_ies_profile(k.w, -lCenter, iesAxis);
      }
      if (useSpectralLight) {
        vec3 dUnit;
        vec3 sBasis;
        eval_ltc_quad(v_world, n, v, p.xyz, halfR, halfU, c.w * atten, vec3(1.0), vec3(0.0, 1.0, 0.0), r, metallic, transmission, twoSided, dUnit, sBasis);
        vec4 sLo = clamp(u_spectralLo, 0.0, 1.0);
        vec4 sHi = clamp(u_spectralHi, 0.0, 1.0);
        vec4 f0Lo = vec4(df0 * (1.0 - metallic)) + sLo * metallic;
        vec4 f0Hi = vec4(df0 * (1.0 - metallic)) + sHi * metallic;
        bandDiffLo += (dUnit.x * sLo) * lBandLo;
        bandDiffHi += (dUnit.x * sHi) * lBandHi;
        bandSpecLo += (f0Lo * sBasis.y + (1.0 - f0Lo) * sBasis.x) * lBandLo;
        bandSpecHi += (f0Hi * sBasis.y + (1.0 - f0Hi) * sBasis.x) * lBandHi;
      } else {
        vec3 dLobe;
        vec3 sLobe;
        eval_ltc_quad(v_world, n, v, p.xyz, halfR, halfU, c.w * atten, color, f0, r, metallic, transmission, twoSided, dLobe, sLobe);
        if (isSss) {
          sssDiffNits += dLobe * tint;
          nits += sLobe * tint;
        } else {
          nits += (dLobe + sLobe) * tint;
        }
      }
      continue;
    }

    vec3 l = lCenter;
    float aEff = a;
    float eDiff;
    float eSpec;
    float eBack;
    if (lightKind == 4) {
      // Spherical area light: horizon-clipped diffuse + Karis 2013
      // representative-point GGX specular with energy normalisation.
      float radius = max(k.x, 1e-4);
      float iesMul = k.w > 0.5 ? sample_ies_profile(k.w, -lCenter, s.xyz) : 1.0;
      float rw = range_window(d, s.w) * iesMul;
      float ff = sphere_light_form_factor(dot(n, lCenter), d, radius);
      eBack = (c.w / d2) * rw;
      eDiff = (c.w / (radius * radius)) * ff * rw * shadowVis;
      vec3 refl = reflect(-v, n);
      vec3 centerToRay = dot(toLight, refl) * refl - toLight;
      float ctrLen = length(centerToRay);
      vec3 closest = toLight + (ctrLen > 1e-6 ? centerToRay * clamp(radius / ctrLen, 0.0, 1.0) : vec3(0.0));
      l = normalize(closest);
      aEff = clamp(a + radius / (2.0 * d), a, 1.0);
      float normRatio = a / aEff;
      eSpec = eBack * shadowVis * max(dot(n, l), 0.0) * (normRatio * normRatio);
    } else {
      if (lightKind == 0) {
        eBack = c.w;
        if (u_cloudShadow.w > 0.5) {
          vec2 cuv = (v_world.xz - u_cloudShadow.xy) * u_cloudShadow.z + 0.5;
          if (all(greaterThanEqual(cuv, vec2(0.0))) && all(lessThanEqual(cuv, vec2(1.0)))) {
            eBack *= textureLod(u_projMap, cuv, 0.0).r;
          }
        }
        if (u_causticMap[3].x > 0.5) {
          float cu = dot(v_world, u_causticMap[0].xyz) + u_causticMap[0].w;
          float cv = dot(v_world, u_causticMap[1].xyz) + u_causticMap[1].w;
          if (cu >= 0.0 && cu <= 1.0 && cv >= 0.0 && cv <= 1.0) {
            vec3 cRatio = u_causticMap[3].x > 1.5
              ? textureLod(u_reflProbes, vec2(cu, cv), 0.0).rgb
              : textureLod(u_projMap, vec2(cu, cv), 0.0).rgb;
            tint *= cRatio;
            specScale *= max(dot(cRatio, vec3(0.2126, 0.7152, 0.0722)), 0.0);
          }
        }
      } else {
        eBack = c.w / d2 * range_window(d, s.w);
        if (lightKind == 3) {
          vec3 projCol = projected(p.xyz, s.xyz, k.x, k.y, k.w, v_world);
          tint *= projCol;
          specScale *= max(dot(projCol, vec3(0.2126, 0.7152, 0.0722)), 0.0);
        } else if (lightKind == 2) {
          eBack *= spot_cone(dot(-l, s.xyz), k.x, k.y);
        }
        if (lightKind <= 2 && k.w > 0.5) {
          vec3 iesAxis = length(s.xyz) > 0.5 ? s.xyz : vec3(0.0, -1.0, 0.0);
          eBack *= sample_ies_profile(k.w, -l, iesAxis);
        }
      }
      eDiff = eBack * max(dot(n, l), 0.0) * shadowVis;
      eSpec = eDiff;
    }

    if (useSpectralLight) {
      vec4 bdLo;
      vec4 bdHi;
      vec4 bsLo;
      vec4 bsHi;
      brdf_bands_split(n, t, b, v, l, u_spectralLo, u_spectralHi, r, aEff, coatStr, coatRough, sheenRough, metallic, ior, transmission, bdLo, bdHi, bsLo, bsHi);
      if (lightKind == 4) {
        vec4 sLo = clamp(u_spectralLo, 0.0, 1.0);
        vec4 sHi = clamp(u_spectralHi, 0.0, 1.0);
        vec4 f0Lo = vec4(df0 * (1.0 - metallic)) + sLo * metallic;
        vec4 f0Hi = vec4(df0 * (1.0 - metallic)) + sHi * metallic;
        float x = clamp(1.0 - nv, 0.0, 1.0);
        float x5 = x * x * x * x * x;
        float dScale = (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(u_transmissionDiffuse, 0.0, 1.0)) / PI;
        bdLo = (1.0 - (f0Lo + (1.0 - f0Lo) * x5)) * sLo * dScale;
        bdHi = (1.0 - (f0Hi + (1.0 - f0Hi) * x5)) * sHi * dScale;
      }
      bandDiffLo += bdLo * (eDiff * specScale) * lBandLo;
      bandDiffHi += bdHi * (eDiff * specScale) * lBandHi;
      bandSpecLo += bsLo * (eSpec * specScale) * lBandLo;
      bandSpecHi += bsHi * (eSpec * specScale) * lBandHi;
    } else {
      vec3 dLobe;
      vec3 sLobe;
      brdf_split(n, t, b, v, l, color, r, aEff, coatStr, coatRough, sheenRough, metallic, ior, transmission, ms, filmV, dLobe, sLobe);
      if (lightKind == 4) {
        dLobe = (1.0 - fv) * color * (1.0 - metallic) * (1.0 - transmission) * (1.0 - clamp(u_transmissionDiffuse, 0.0, 1.0)) / PI;
      }
      if (isSss) {
        sssDiffNits += dLobe * eDiff * tint;
        nits += sLobe * eSpec * tint;
        // Thin-object back-lit transmission (Barre-Brisebois & Bouchard 2011).
        vec3 backH = normalize(l + n * 0.35);
        float viewBack = pow(clamp(dot(v, -backH), 0.0, 1.0), 3.0);
        float wrapBack = clamp(dot(-n, l) * 0.5 + 0.5, 0.0, 1.0);
        float transTerm = 0.55 * viewBack + 0.35 * wrapBack;
        sssDiffNits += color * (1.0 - metallic) * thinT * transTerm * eBack * tint / PI;
      } else {
        nits += (dLobe * eDiff + sLobe * eSpec) * tint;
        if (u_transmissionDiffuse > 0.0) {
          float td = clamp(u_transmissionDiffuse, 0.0, 1.0);
          vec3 transTint = u_foliage.y > 0.0 ? vec3(1.22, 1.08, 0.42) : vec3(1.0);
          vec3 albedoT = clamp(color * transTint, vec3(0.0), vec3(1.0)) * (1.0 - metallic) * td;
          vec3 backDiff = diffuse_transmission(albedoT, dot(n, l));
          if (u_foliage.y > 0.0) {
            vec3 backH = normalize(l + n * 0.28);
            float fwd = pow(clamp(dot(v, -backH), 0.0, 1.0), 3.0);
            float backWrap = clamp((dot(-n, l) + 0.40) / 1.40, 0.0, 1.0);
            backDiff += albedoT * (u_foliage.y * (1.35 * fwd + 0.30 * backWrap) / PI);
          }
          nits += backDiff * eBack * shadowVis * tint;
        }
      }
    }
    if (snowCov > 0.0) {
      float nlRaw = dot(n, l);
      float wrap = max(clamp((nlRaw + 0.35) / 1.35, 0.0, 1.0) - max(nlRaw, 0.0), 0.0);
      nits += vec3(0.14, 0.22, 0.32) * color * snowCov * wrap * eBack * shadowVis * tint / PI;
      float glint = snow_glint(v_world, n, v, l, snowCov * snowGlintStr);
      if (glint > 0.0) {
        nits += vec3(1.0, 1.02, 1.08) * glint * 18.0 * eSpec * tint;
      }
    }
  }

  if (isSpectralSurface) {
    if (isSss) {
      sssDiffNits += bands_to_linear_srgb(bandDiffLo, bandDiffHi);
      nits += bands_to_linear_srgb(bandSpecLo, bandSpecHi);
    } else {
      nits += bands_to_linear_srgb(bandDiffLo + bandSpecLo, bandDiffHi + bandSpecHi);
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
    o_surface = split ? vec4(foliageSpec, r) : vec4(0.0);
    o_indirect = split ? vec4(diffuseIndirect * u_exposure, 1.0) : vec4(0.0);
  }
}
