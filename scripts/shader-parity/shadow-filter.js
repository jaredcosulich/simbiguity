// Prototype headless WebGL2 (SwiftShader) parity harness for the 12-tap
// bilinear-weighted PCF shadow filter in `site/js/shaders/pbr.frag` vs its
// Rust CPU mirror in `crates/simbiguity-render/src/shadow_filter.rs`.
//
// Marked as a prototype from the `investigate-checking-the-glsl-shadow-filter-
// against-its-rust-mirror` investigation: the follow-up plan replaces the
// inline JS CPU copy with direct reference values emitted by Rust (`xtask`).

import fs from "node:fs";
import path from "node:path";
import { measureInteriorParity } from "./reference.js";
import { launchAndRenderShadowVariants } from "./webgl2-runner.js";

export {
  MIN_FILTER_TEXELS,
  MAX_FILTER_TEXELS,
  PCF_TAPS,
  FAR,
  JITTER_PERIOD,
  POISSON_DISK_12,
  filterRadiusTexels,
  shadowRotationAngle,
  compareTexel,
  compareBilinear,
  filterLitFraction,
  tiltedEdgeMap,
  measureInteriorParity,
} from "./reference.js";
export {
  mutateNearest,
  mutateAverageDepth,
  mutateBrokenFloor,
  mutateFlippedRotation,
  mutateFrozenFrame,
  mutateShiftedPoissonTap,
  SHADER_MUTATIONS,
  buildParityVariants,
} from "./mutations.js";
export {
  loadPlaywright,
  buildShadowSceneGeometry,
  buildShadowMaps,
  renderShadowVariantsInPage,
  launchAndRenderShadowVariants,
} from "./webgl2-runner.js";

/** Summarizes per-variant GPU readback arrays into interior parity error metrics. */
export function summarizeVariantParity(rendered, { edgeMap, allDarkMap, mapSize, margin = 8 }) {
  const results = {};
  for (const [name, data] of Object.entries(rendered)) {
    results[name] = {
      softFrame0: measureInteriorParity(data.soft0, data.unlit, {
        map: edgeMap,
        size: mapSize,
        radiusTexels: 5.0,
        frame: 0,
        margin,
      }),
      softFrame7: measureInteriorParity(data.soft7, data.unlit, {
        map: edgeMap,
        size: mapSize,
        radiusTexels: 5.0,
        frame: 7,
        margin,
      }),
      sunFloorActive: measureInteriorParity(data.sunHard, data.unlit, {
        map: edgeMap,
        size: mapSize,
        radiusTexels: 0.00465 * 1.5,
        frame: 0,
        margin,
        skipGpuOne: true,
      }),
      allDark: measureInteriorParity(data.allDark, data.unlit, {
        map: allDarkMap,
        size: mapSize,
        radiusTexels: 5.0,
        frame: 0,
        margin,
      }),
    };
  }
  return results;
}

/**
 * Launches headless Chromium (ANGLE + SwiftShader WebGL2) and evaluates one or
 * more `pbr.frag` shader variants against a fixed 64×64 tilted-edge shadow map.
 */
export async function runShadowParityInBrowser({
  repoRoot,
  variants,
  mapSize = 64,
  edgeAngleDeg = 30,
}) {
  const meshVertSrc = fs.readFileSync(path.join(repoRoot, "site/js/shaders/mesh.vert"), "utf8");
  const run = await launchAndRenderShadowVariants({
    repoRoot,
    meshVertSrc,
    variants,
    mapSize,
    edgeAngleDeg,
  });
  if (!run.available) return run;
  const results = summarizeVariantParity(run.rendered, {
    edgeMap: run.maps.edgeMap,
    allDarkMap: run.maps.allDarkMap,
    mapSize,
  });
  return { available: true, results };
}
