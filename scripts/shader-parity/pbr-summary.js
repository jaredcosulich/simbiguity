// Pure Node-side summary metrics and tolerances for P0 `pbr.frag` WebGL2
// shader-vs-Rust parity readbacks.

import { groupByKey, rgbError, scanNamedRgbCases } from "./parity-common.js";

/** Measured P0 `pbr.frag` parity tolerances (set just above honest f32/LUT residuals). */
export const PBR_PARITY_TOLERANCES = Object.freeze({
  maxRel: 2e-3,
  maxAbsFallback: 5e-3,
});

/** End-to-end WebGL2 `pbr.frag` vs analytical f64 Rust `brdf_in_frame` tolerance (0 ± 1%). */
export const PBR_BRDF_EXACT_TOLERANCE = 0.01;

/** Summarizes every P0 PBR category's worst abs/rel error for one rendered variant. */
export function summarizePbrVariant(rendered, rustRef) {
  const brdfGroups = groupByKey(rustRef.brdfCases, "group");
  const brdfByGroup = {};
  for (const [g, list] of Object.entries(brdfGroups)) {
    brdfByGroup[g] = scanNamedRgbCases(list, rendered.brdf);
  }

  return {
    brdf: scanNamedRgbCases(rustRef.brdfCases, rendered.brdf),
    brdfByGroup,
    ambient: scanNamedRgbCases(rustRef.ambientCases, rendered.ambient),
    sphereLight: scanNamedRgbCases(rustRef.sphereLightCases, rendered.sphereLight),
    spotRange: scanNamedRgbCases(rustRef.spotRangeCases, rendered.spotRange),
    ltc: scanNamedRgbCases(rustRef.ltcCases, rendered.ltc),
    probes: scanNamedRgbCases(rustRef.probes.cases, rendered.probes, "expectedIrradiance"),
    ibl: scanNamedRgbCases(rustRef.ibl.cases, rendered.ibl, "expectedIrradiance"),
    iblClearcoat: rendered.iblClearcoat
      ? {
          ...rgbError(rendered.iblClearcoat, rustRef.ibl.clearcoatIndirect.expected),
          gpu: rendered.iblClearcoat,
          expected: rustRef.ibl.clearcoatIndirect.expected,
        }
      : { maxAbs: 0, maxRel: 0, gpu: null, expected: rustRef.ibl.clearcoatIndirect.expected },
    ies: scanNamedRgbCases(rustRef.iesCases, rendered.ies),
    projector: scanNamedRgbCases(rustRef.projector.cases, rendered.projector),
    screenGi: scanNamedRgbCases(rustRef.screenGiCases, rendered.screenGi, "expectedSpec"),
    subsurface: scanNamedRgbCases(rustRef.subsurfaceCases, rendered.subsurface, "expectedSurface"),
    triplanar: scanNamedRgbCases(rustRef.triplanarCases, rendered.triplanar, "expectedWeights"),
    specularAa: scanNamedRgbCases(rustRef.specularAaCases || [], rendered.specularAa || {}),
    baked: rustRef.baked
      ? scanNamedRgbCases(rustRef.baked.cases, rendered.baked || {})
      : { maxAbs: 0, maxRel: 0, worstCase: null, perCase: {} },
  };
}

/**
 * Summarizes end-to-end WebGL2 `pbr.frag` pixel error against exact analytical
 * `f64` Rust `brdf_in_frame(..., None)` (including GPU 8-bit `E_ss` LUT
 * quantization and f32 arithmetic) across all base and layered-surface cases.
 */
export function summarizeBrdfExactParity(rendered, rustRef) {
  const exactCases = (rustRef.brdfCases || []).filter((c) => Array.isArray(c.expectedExact));
  const groups = groupByKey(exactCases, "group");
  const byGroup = {};
  for (const [g, list] of Object.entries(groups)) {
    byGroup[g] = scanNamedRgbCases(list, rendered.brdf || {}, "expectedExact");
  }
  return {
    ...scanNamedRgbCases(exactCases, rendered.brdf || {}, "expectedExact"),
    count: exactCases.length,
    byGroup,
  };
}
