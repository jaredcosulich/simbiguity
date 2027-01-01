// In-memory GLSL fault injectors for all P0 features in `site/js/shaders/composite.frag`.
// Proves every composite parity check catches a broken shader copy without editing disk files.

import { buildShaderVariants, replaceRequired } from "./mutation-utils.js";

const replaceComposite = (src, target, replacement, label) =>
  replaceRequired(src, target, replacement, label, "composite.frag");

export const COMPOSITE_MUTATIONS = Object.freeze({
  filmicCurve: (src) =>
    replaceComposite(
      src,
      "return xc / (xc + PIVOT_POW);",
      "return xc / (xc + 1.0);",
      "filmic_curve",
    ),
  agxMatrices: (src) =>
    replaceComposite(
      src,
      "return clamp(AGX_OUTSET * filmic_curve(AGX_INSET * rgb) / rowSums, 0.0, 1.0);",
      "return clamp(filmic_curve(rgb), 0.0, 1.0);",
      "tonemap",
    ),
  srgbEncode: (src) =>
    replaceComposite(
      src,
      "return mix(12.92 * c, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));",
      "return c;",
      "srgb_encode",
    ),
  mesopicPerceive: (src) =>
    replaceComposite(
      src,
      "return mes.x * colour + (1.0 - mes.x) * NIGHT_GREY * mes.y;",
      "return rgb;",
      "perceive",
    ),
  mesopicVPrime: (src) =>
    replaceComposite(
      src,
      "const float V_PRIME_555 = 0.402;",
      "const float V_PRIME_555 = 1.0;",
      "mesopic_v_prime",
    ),
  mesopicFormula: (src) =>
    replaceComposite(
      src,
      "m = l <= 0.0 ? 0.0 : clamp(0.7670 + 0.3334 * log(l) / log(10.0), 0.0, 1.0);",
      "m = l <= 0.0 ? 0.0 : 0.5;",
      "mesopic_formula",
    ),
  scotopicWeights: (src) =>
    replaceComposite(
      src,
      "const vec3 SCOTOPIC = vec3(-0.1507, 1.3572, 0.9001);",
      "const vec3 SCOTOPIC = vec3(0.2126, 0.7152, 0.0722);",
      "scotopic_weights",
    ),
  blurRadius: (src) =>
    replaceComposite(
      src,
      "return max(ppd / (2.0 * max(r, 0.5)) - 1.0, 0.0);",
      "return 0.0;",
      "blur_radius",
    ),
  blurBloomWeight: (src) =>
    replaceComposite(
      src,
      "cd += (around * 0.25 - scene) * (1.0 - u_pass.x) * u_vision.x * 0.8;",
      "cd += (around * 0.25 - scene) * u_vision.x * 0.8;",
      "blur_bloom_weight",
    ),
  bloomTent: (src) =>
    replaceComposite(src, "return s / 16.0;", "return texture(u_src1, uv).rgb;", "tent"),
  vignette: (src) =>
    replaceComposite(src, "light *= natural * optical;", "light *= 1.0;", "vignette"),
  gradingLut: (src) =>
    replaceComposite(
      src,
      "rgb = mix(rgb, graded, u_cameraGrade.x);",
      "rgb = rgb;",
      "grading_lut",
    ),
  grain: (src) =>
    replaceComposite(
      src,
      "return clamp(rgb + amp * n, 0.0, 1.0);",
      "return rgb;",
      "apply_grain",
    ),
});

/** Builds `{ baseline, ...mutations }` shader sources in memory from unmodified `composite.frag`. */
export function buildCompositeParityVariants(
  baseFragSrc,
  names = Object.keys(COMPOSITE_MUTATIONS),
) {
  return buildShaderVariants(baseFragSrc, COMPOSITE_MUTATIONS, names, "composite");
}
