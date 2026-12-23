// Headless WebGL2 (SwiftShader) parity harness for `site/js/shaders/pbr.frag`,
// `air.frag`, and `motes.frag` against ground-truth `f64` reference grids
// emitted directly from Rust (`xtask shader-parity-ref`).
//
// Zero shadow-filter math is duplicated in JS: all reference grids and cascade
// matrices come directly from `crates/simbiguity-render/src/shadow_filter.rs`
// and `crates/simbiguity-render/src/shadow_cascades.rs` via `xtask`.

import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { launchAndRenderCascadeSelection } from "./cascade-runner.js";
import { launchAndRenderShadowVariants } from "./webgl2-runner.js";

export {
  SWIFTSHADER_ARGS,
  isCiOrRequired,
  loadPlaywright,
  findChromeBinary,
  buildCdpChromeArgs,
  resolveWebGL2Backend,
  evaluateWithPlaywright,
  evaluateWithCdp,
  runInWebGL2Browser,
} from "./webgl2-harness.js";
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
  buildShadowSceneGeometry,
  buildShadowMaps,
  renderShadowVariantsInPage,
  launchAndRenderShadowVariants,
} from "./webgl2-runner.js";
export {
  summarizeCascadeProbes,
  renderCascadeSelectionInPage,
  launchAndRenderCascadeSelection,
} from "./cascade-runner.js";

/** Runs `cargo run -q -p xtask -- shader-parity-ref ...` and parses its JSON output. */
function runXtaskParityRef(repoRoot, subArgs) {
  const stdout = execFileSync(
    "cargo",
    ["run", "-q", "-p", "xtask", "--", "shader-parity-ref", ...subArgs],
    {
      cwd: repoRoot,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    },
  );
  return JSON.parse(stdout);
}

/**
 * Loads exact `f64` shadow-filter reference grids directly from
 * `crates/simbiguity-render/src/shadow_filter.rs` via `xtask`.
 */
export function loadRustShadowFilterRef(
  repoRoot,
  { size = 64, edgeAngleDeg = 30, frames = [0, 7, 16], softRadius = 5.0, sunLightSize = 0.00465 } = {},
) {
  return runXtaskParityRef(repoRoot, [
    "shadow-filter",
    "--size",
    String(size),
    "--angle",
    String(edgeAngleDeg),
    "--frames",
    frames.join(","),
    "--soft-radius",
    String(softRadius),
    "--sun-light-size",
    String(sunLightSize),
  ]);
}

/**
 * Loads 3-cascade sun shadow matrices and quadrant probes directly from
 * `crates/simbiguity-render/src/shadow_cascades.rs` via `xtask`.
 */
export function loadRustShadowCascadesRef(repoRoot, { atlasSize = 128 } = {}) {
  return runXtaskParityRef(repoRoot, ["shadow-cascades", "--atlas-size", String(atlasSize)]);
}

/** Normalizes one GPU shadow radiance pixel by its unshadowed reference pixel. */
function readNormalizedPixel(pixels, unshadowedPixels, idx) {
  const denom = unshadowedPixels[idx];
  if (!Number.isFinite(denom) || denom === 0) {
    throw new RangeError(`Non-zero finite unshadowed pixel required at index ${idx}`);
  }
  return pixels[idx] / denom;
}

/**
 * Compares GPU-readback shadow visibility against a Rust-emitted reference grid
 * on the interior `[margin, size - margin)^2` to avoid the 1-tap border clamp step.
 */
export function measureInteriorParity(
  gpuPixels,
  unshadowedPixels,
  referenceGrid,
  { size, margin = 8, skipGpuOne = false },
) {
  if (size <= 0 || margin * 2 >= size) {
    return { maxErr: 0.0, meanErr: 0.0, count: 0 };
  }
  let maxErr = 0.0;
  let sumErr = 0.0;
  let count = 0;
  for (let py = margin; py < size - margin; py++) {
    for (let px = margin; px < size - margin; px++) {
      const idx = py * size + px;
      const visGpu = readNormalizedPixel(gpuPixels, unshadowedPixels, idx);
      if (skipGpuOne && visGpu >= 0.9999) continue;
      const visCpu = referenceGrid[idx];
      if (!Number.isFinite(visCpu)) {
        throw new RangeError(`Finite Rust reference value required at index ${idx}`);
      }
      const err = Math.abs(visGpu - visCpu);
      if (err > maxErr) maxErr = err;
      sumErr += err;
      count++;
    }
  }
  return { maxErr, meanErr: count > 0 ? sumErr / count : 0.0, count };
}

/** Computes max abs visibility difference between two GPU passes over the interior. */
export function measureInteriorPassDiff(passA, passB, unshadowedPixels, { size, margin = 8 }) {
  if (size <= 0 || margin * 2 >= size) return 0.0;
  let maxDiff = 0.0;
  for (let py = margin; py < size - margin; py++) {
    for (let px = margin; px < size - margin; px++) {
      const idx = py * size + px;
      const diff = Math.abs(
        readNormalizedPixel(passA, unshadowedPixels, idx) -
          readNormalizedPixel(passB, unshadowedPixels, idx),
      );
      if (diff > maxDiff) maxDiff = diff;
    }
  }
  return maxDiff;
}

/** Summarizes per-variant GPU readback arrays into interior parity error metrics against Rust grids. */
export function summarizeVariantParity(rendered, rustRef, { margin = 8 } = {}) {
  const size = rustRef.size;
  const results = {};
  for (const [name, data] of Object.entries(rendered)) {
    results[name] = {
      softFrame0: measureInteriorParity(data.soft0, data.unlit, rustRef.grids.soft["0"], {
        size,
        margin,
      }),
      softFrame7: measureInteriorParity(data.soft7, data.unlit, rustRef.grids.soft["7"], {
        size,
        margin,
      }),
      softFrame16: measureInteriorParity(data.soft16, data.unlit, rustRef.grids.soft["16"], {
        size,
        margin,
      }),
      frame16VsFrame0MaxDiff: measureInteriorPassDiff(data.soft16, data.soft0, data.unlit, {
        size,
        margin,
      }),
      sunFloorActive: measureInteriorParity(data.sunHard, data.unlit, rustRef.grids.sunHard, {
        size,
        margin,
        skipGpuOne: true,
      }),
      allDark: measureInteriorParity(data.allDark, data.unlit, rustRef.grids.allDark, {
        size,
        margin,
      }),
    };
  }
  return results;
}

/**
 * Launches headless Chromium (ANGLE + SwiftShader WebGL2) and evaluates one or
 * more `pbr.frag` shader variants against Rust-emitted ground-truth grids.
 */
export async function runShadowParityInBrowser({
  repoRoot,
  variants,
  rustRef,
  mapSize = 64,
  edgeAngleDeg = 30,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const ref = rustRef ?? loadRustShadowFilterRef(repoRoot, { size: mapSize, edgeAngleDeg });
  const meshVertSrc = fs.readFileSync(path.join(repoRoot, "site/js/shaders/mesh.vert"), "utf8");
  const run = await launchAndRenderShadowVariants({
    repoRoot,
    meshVertSrc,
    variants,
    rustRef: ref,
    backend,
    chromePath,
    requireBrowser,
  });
  if (!run.available) return run;
  const results = summarizeVariantParity(run.rendered, ref);
  return { available: true, backend: run.backend, rustRef: ref, results };
}

/**
 * Launches headless Chromium (ANGLE + SwiftShader WebGL2) and verifies
 * `air.frag` and `motes.frag` compile and match `shadow_cascades.rs` quadrant selection.
 */
export async function runCascadeParityInBrowser({
  repoRoot,
  cascadeRef,
  atlasSize = 128,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const ref = cascadeRef ?? loadRustShadowCascadesRef(repoRoot, { atlasSize });
  const fullscreenVertSrc = fs.readFileSync(
    path.join(repoRoot, "site/js/shaders/fullscreen.vert"),
    "utf8",
  );
  const airFragSrc = fs.readFileSync(path.join(repoRoot, "site/js/shaders/air_inject.frag"), "utf8");
  const instancedVertSrc = fs.readFileSync(
    path.join(repoRoot, "site/js/shaders/instanced.vert"),
    "utf8",
  );
  const motesFragSrc = fs.readFileSync(path.join(repoRoot, "site/js/shaders/motes.frag"), "utf8");
  const run = await launchAndRenderCascadeSelection({
    repoRoot,
    fullscreenVertSrc,
    airFragSrc,
    instancedVertSrc,
    motesFragSrc,
    cascadeRef: ref,
    backend,
    chromePath,
    requireBrowser,
  });
  if (!run.available) return run;
  return { available: true, backend: run.backend, cascadeRef: ref, results: run.results };
}
