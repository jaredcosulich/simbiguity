// In-memory GLSL fault injectors for all P0 features in `site/js/shaders/pbr.frag`.
// Proves every P0 parity check catches a broken shader copy without editing disk files.

import { buildShaderVariants, replaceRequired } from "./mutation-utils.js";

const replacePbr = (src, target, replacement, label) =>
  replaceRequired(src, target, replacement, label, "pbr.frag");

export const PBR_MUTATIONS = Object.freeze({
  ggxD: (src) =>
    replacePbr(src, "return a2 / (PI * d * d);", "return a2 / (PI * d);", "ggx_d"),
  visibility: (src) =>
    replacePbr(src, "return 0.5 / (gv + gl);", "return 0.25 / (gv + gl);", "visibility"),
  schlick: (src) =>
    replacePbr(src, "return f0 + (1.0 - f0) * x5;", "return f0;", "schlick_f"),
  clearcoat: (src) =>
    replacePbr(src, "return vec2(d * v * f, f);", "return vec2(0.0, f);", "clearcoat_lobe"),
  sheen: (src) =>
    replacePbr(
      src,
      "return (2.0 + invA) * pow(sin2h, invA * 0.5) / (2.0 * PI);",
      "return 0.0;",
      "charlie_d",
    ),
  anisotropy: (src) =>
    replacePbr(
      src,
      "return d > 0.0 ? (a2 * a2 * a2) / (PI * d * d) : 0.0;",
      "return ggx_d(nh, at);",
      "ggx_d_aniso",
    ),
  multiscatter: (src) =>
    replacePbr(
      src,
      "return 1.0 + f0 * (1.0 / e - 1.0);",
      "return vec3(1.0);",
      "multiscatter_scale",
    ),
  fresnelLut: (src) =>
    replacePbr(
      src,
      "return sample_fresnel_lut(cosTheta, filmV);",
      "return schlick_f(f0, cosTheta);",
      "sample_fresnel_lut",
    ),
  sphereFormFactor: (src) =>
    replacePbr(
      src,
      "return clamp((t1 / (h * h) + t2) / PI, 0.0, 1.0);",
      "return 0.0;",
      "sphere_light_form_factor",
    ),
  diffuseTransmission: (src) =>
    replacePbr(
      src,
      "return clamp(albedoT, 0.0, 1.0) * (back / PI);",
      "return vec3(0.0);",
      "diffuse_transmission",
    ),
  ltcEdge: (src) =>
    replacePbr(src, "return cross(a, b).z * ts;", "return cross(a, b).z * 0.1;", "ltc_edge"),
  probeOct: (src) =>
    replacePbr(
      src,
      "if (d.z < 0.0) p = (1.0 - abs(p.yx)) * vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);",
      "if (d.z < 0.0) p = -p;",
      "oct_encode",
    ),
  skySh: (src) =>
    replacePbr(
      src,
      "return max(x1 + x2 + u_skySh6.rgb * vC, vec3(0.0));",
      "return max(x1, vec3(0.0));",
      "sky_sh_irradiance",
    ),
  iesProfile: (src) =>
    replacePbr(
      src,
      "return max(textureLod(u_essLut, vec2(u, v), 0.0).r, 0.0);",
      "return 1.0;",
      "sample_ies_profile",
    ),
  projector: (src) =>
    replacePbr(
      src,
      "vec2 uv = 0.5 + 0.5 * vec2(dot(q, right) / (z * tw), dot(q, up) / (z * th));",
      "vec2 uv = vec2(0.5);",
      "projected",
    ),
  envBrdf: (src) =>
    replacePbr(src, "return clamp(f0 * ab.x + ab.y, 0.0, 1.0);", "return f0;", "env_brdf"),
  thinSss: (src) =>
    replacePbr(
      src,
      "thinT = 0.25 * exp(-thick / sssD) + 0.75 * exp(-thick / (3.0 * sssD));",
      "thinT = vec3(0.5);",
      "thinT",
    ),
  triplanar: (src) =>
    replacePbr(
      src,
      "  w = w * w;\n  float s = w.x + w.y + w.z;",
      "  w = a;\n  float s = w.x + w.y + w.z;",
      "triplanar_weights",
    ),
  specularAa: (src) =>
    replacePbr(
      src,
      "return clamp(tok + geo, 0.0, 1.0);",
      "return 0.0;",
      "specular_aa_variance",
    ),
  bakedLightmap: (src) =>
    replacePbr(
      src,
      "sum += w * textureLod(u_bakedAtlas, vec3(atlasUv, float(k)), 0.0).rgb;",
      "sum += w * 0.25 * textureLod(u_bakedAtlas, vec3(atlasUv, float(k)), 0.0).rgb;",
      "baked_lightmap_irradiance",
    ),
  bakedReflection: (src) =>
    replacePbr(
      src,
      "sum += w * mix(c0, c1, frac);",
      "sum += w * 0.25 * mix(c0, c1, frac);",
      "baked_reflection",
    ),
  bakedVolume: (src) =>
    replacePbr(
      src,
      "mixed += lw * baked_vol_texel(float(l), idx, n, 0.0).rgb;",
      "mixed += lw * 0.25 * baked_vol_texel(float(l), idx, n, 0.0).rgb;",
      "baked_volume_irradiance",
    ),
});

/** Builds `{ baseline, ...mutations }` shader sources in memory from unmodified `pbr.frag`. */
export function buildPbrParityVariants(baseFragSrc, names = Object.keys(PBR_MUTATIONS)) {
  return buildShaderVariants(baseFragSrc, PBR_MUTATIONS, names, "PBR");
}
