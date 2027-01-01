// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner for all P0 `composite.frag`
// shader-vs-Rust parity checks (AgX filmic tonemap, sRGB encode, CIE 191 mesopic +
// Purkinje shift, night acuity blur, bloom tent composite, cos^4 + optical vignette,
// 32^3 3D colour-grading LUT, and deterministic PCG ISO grain).

import fs from "node:fs";
import path from "node:path";
import { runInWebGL2Browser } from "./webgl2-harness.js";
import { buildCompositeParityVariants } from "./composite-mutations.js";
import {
  gridRgbError,
  loadRustParityRef,
  summarizeNamedGrids,
} from "./parity-common.js";
import {
  buildCompositeParityTextures,
  createCompositeGlHelpers,
  runCompositeParitySuite,
} from "./composite-page-helpers.js";

export { gridRgbError };

/** Measured P0 `composite.frag` parity tolerance (honest residuals are <= 2.5e-5). */
export const COMPOSITE_PARITY_TOLERANCE = 1e-3;

/** Maps each `composite.frag` mutation name to the stage(s) it targets. */
export const COMPOSITE_MUTATION_TARGETS = Object.freeze({
  filmicCurve: ["tonemap"],
  agxMatrices: ["tonemap"],
  srgbEncode: ["tonemap"],
  mesopicPerceive: ["visionPerceive"],
  mesopicVPrime: ["visionPerceive"],
  mesopicFormula: ["visionPerceive"],
  scotopicWeights: ["visionPerceive"],
  blurRadius: ["visionBlur"],
  blurBloomWeight: ["visionBlurMixed"],
  bloomTent: ["bloomComposite"],
  vignette: ["vignette"],
  gradingLut: ["grading"],
  grain: ["grain"],
});

/** Loads exact `f64` Rust P0 composite reference payloads via `xtask shader-parity-ref composite`. */
export function loadRustCompositeRef(repoRoot) {
  return loadRustParityRef(repoRoot, "composite");
}

/**
 * Serialized browser-side WebGL2 renderer for `fullscreen.vert` + `composite.frag`.
 * Renders every P0 post-processing stage into an `RGBA32F` FBO and reads exact floats.
 */
export function renderCompositeParityInPage({
  fullscreenVertSrc,
  variants,
  rustRef,
  mutationTargets = {},
}) {
  const canvas = document.createElement("canvas");
  canvas.width = 16;
  canvas.height = 16;
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) throw new Error("WebGL2 context unavailable");
  if (!gl.getExtension("EXT_color_buffer_float")) {
    throw new Error("EXT_color_buffer_float unavailable");
  }
  const hasFloatLinear = Boolean(gl.getExtension("OES_texture_float_linear"));
  const helpers = createCompositeGlHelpers(gl, hasFloatLinear);
  const textures = buildCompositeParityTextures(gl, helpers, rustRef);

  const out = {};
  for (const [name, fsSrc] of Object.entries(variants)) {
    const prog = helpers.linkProgram(fullscreenVertSrc, fsSrc);
    const targets = name === "baseline" ? null : mutationTargets[name] || null;
    out[name] = runCompositeParitySuite(helpers.drawPass, prog, textures, rustRef, targets);
    gl.deleteProgram(prog);
  }
  return out;
}

/** Summarizes all P0 composite parity metrics for one rendered shader variant. */
export function summarizeCompositeVariant(rendered, rustRef) {
  const zero = { maxAbs: 0, maxRel: 0, count: 0 };
  const vigSummary = summarizeNamedGrids(rustRef.vignetteCases, rendered.vignette);
  const gradeSummary = summarizeNamedGrids(rustRef.grading.cases, rendered.grading);
  const grainSummary = summarizeNamedGrids(
    rustRef.grain.frames,
    rendered.grain,
    (gf) => String(gf.frame),
  );

  return {
    tonemap: rendered.tonemap ? gridRgbError(rendered.tonemap, rustRef.tonemap.expected) : zero,
    visionPerceive: rendered.visionPerceive
      ? gridRgbError(rendered.visionPerceive, rustRef.visionPerceive.expected)
      : zero,
    visionBlur: rendered.visionBlur
      ? gridRgbError(rendered.visionBlur, rustRef.visionBlur.expected)
      : zero,
    visionBlurMixed:
      rendered.visionBlurMixed && rustRef.visionBlurMixed
        ? gridRgbError(rendered.visionBlurMixed, rustRef.visionBlurMixed.expected)
        : zero,
    bloomComposite: rendered.bloomComposite
      ? gridRgbError(rendered.bloomComposite, rustRef.bloomComposite.expected)
      : zero,
    vignette: { maxAbs: vigSummary.maxAbs, maxRel: vigSummary.maxRel, cases: vigSummary.entries },
    grading: { maxAbs: gradeSummary.maxAbs, maxRel: gradeSummary.maxRel, cases: gradeSummary.entries },
    grain: { maxAbs: grainSummary.maxAbs, maxRel: grainSummary.maxRel, frames: grainSummary.entries },
    rcas: rendered.rcas ? gridRgbError(rendered.rcas, rustRef.rcas.expected) : zero,
  };
}

/** Summarizes night-vision physical invariants from GPU `visionPerceive` pixels. */
export function summarizeVisionPerceiveInvariants(gpuPixels, rustRef) {
  const idx = rustRef?.visionPerceive?.indices;
  if (!Array.isArray(gpuPixels) || !idx) return null;
  const lum = (rgb) => 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
  const gpuRed = gpuPixels[idx.purkinjeRed];
  const gpuBlue = gpuPixels[idx.purkinjeBlue];
  const expRed = rustRef.visionPerceive.expected[idx.purkinjeRed];
  const expBlue = rustRef.visionPerceive.expected[idx.purkinjeBlue];
  const gpuPurkinjeRatio = lum(gpuBlue) / Math.max(lum(gpuRed), 1e-12);
  const rustPurkinjeRatio = lum(expBlue) / Math.max(lum(expRed), 1e-12);
  return {
    gpuPurkinjeRatio,
    rustPurkinjeRatio,
    pureRedGpu: gpuPixels[idx.pureRed],
    allNegGpu: gpuPixels[idx.allNeg],
    photopicGpu: gpuPixels[idx.photopic],
    photopicInput: rustRef.visionPerceive.inputs[idx.photopic],
  };
}

/**
 * Launches headless Chromium (SwiftShader WebGL2) and evaluates unmodified `composite.frag`
 * plus all in-memory P0 broken-shader mutations against Rust ground truth.
 */
export async function runCompositeParityInBrowser({
  repoRoot,
  variants,
  rustRef,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const ref = rustRef ?? loadRustCompositeRef(repoRoot);
  const fullscreenVertSrc = fs.readFileSync(
    path.join(repoRoot, "site/js/shaders/fullscreen.vert"),
    "utf8",
  );
  const baseFrag = fs.readFileSync(path.join(repoRoot, "site/js/shaders/composite.frag"), "utf8");
  const shaderVariants = variants ?? buildCompositeParityVariants(baseFrag);

  const run = await runInWebGL2Browser(
    renderCompositeParityInPage,
    {
      fullscreenVertSrc,
      variants: shaderVariants,
      rustRef: ref,
      mutationTargets: COMPOSITE_MUTATION_TARGETS,
    },
    {
      repoRoot,
      backend,
      chromePath,
      requireBrowser,
      timeoutMs: 180_000,
      helpers: [createCompositeGlHelpers, buildCompositeParityTextures, runCompositeParitySuite],
    },
  );
  if (!run.available) return run;
  const results = {};
  for (const [name, data] of Object.entries(run.value)) {
    results[name] = summarizeCompositeVariant(data, ref);
  }
  const visionInvariants = summarizeVisionPerceiveInvariants(
    run.value.baseline?.visionPerceive,
    ref,
  );
  return { available: true, backend: run.backend, rustRef: ref, results, visionInvariants };
}
