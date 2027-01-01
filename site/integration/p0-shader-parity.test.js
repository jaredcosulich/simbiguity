import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import { isCiOrRequired, runInWebGL2Browser } from "../../scripts/shader-parity/webgl2-harness.js";
import { buildShaderVariants, replaceRequired } from "../../scripts/shader-parity/mutation-utils.js";
import {
  gridRgbError,
  groupByKey,
  loadRustParityRef,
  rgbError,
  scanNamedRgbCases,
  summarizeNamedGrids,
} from "../../scripts/shader-parity/parity-common.js";
import { PBR_MUTATIONS, buildPbrParityVariants } from "../../scripts/shader-parity/pbr-mutations.js";
import {
  COMPOSITE_MUTATIONS,
  buildCompositeParityVariants,
} from "../../scripts/shader-parity/composite-mutations.js";
import {
  PBR_BRDF_EXACT_TOLERANCE,
  PBR_MUTATION_TARGETS,
  PBR_PARITY_TOLERANCES,
  loadRustPbrRef,
  renderPbrParityInPage,
  runPbrParityInBrowser,
  summarizeBrdfExactParity,
  summarizePbrVariant,
} from "../../scripts/shader-parity/pbr-runner.js";
import {
  COMPOSITE_MUTATION_TARGETS,
  COMPOSITE_PARITY_TOLERANCE,
  loadRustCompositeRef,
  renderCompositeParityInPage,
  runCompositeParityInBrowser,
  summarizeCompositeVariant,
  summarizeVisionPerceiveInvariants,
} from "../../scripts/shader-parity/composite-runner.js";
import {
  buildCompositeParityTextures,
  createCompositeGlHelpers,
  runCompositeParitySuite,
} from "../../scripts/shader-parity/composite-page-helpers.js";
import {
  buildTwinkleBisectVariants,
  loadMoonlitTwinklePayload,
  readSiteShaders,
  renderTwinkleVariantsInPage,
  runMoonlitTwinkleInBrowser,
  summarizeLuminanceFrames,
} from "../../scripts/shader-parity/twinkle-runner.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const PBR_FRAG_PATH = path.join(REPO_ROOT, "site/js/shaders/pbr.frag");
const COMPOSITE_FRAG_PATH = path.join(REPO_ROOT, "site/js/shaders/composite.frag");
const BRDF_RS_PATH = path.join(REPO_ROOT, "crates/simbiguity-render/src/brdf.rs");
const REALISM_FLOOR_PATH = path.join(REPO_ROOT, "site/realism-floor.txt");

/** Pre-ratchet baseline realism FLIP floors (must never be raised). */
const BASELINE_REALISM_FLOORS = Object.freeze({
  "flagship-room": 0.10,
  walk: 0.15,
  house: 0.56,
  materials: 0.18,
  shadows: 0.10,
  indirect: 0.18,
  camera: 0.15,
  "circuit-3d": 0.08,
  physics: 0.10,
});

let cachedPbrRun = null;
let cachedCompositeRun = null;
let cachedTwinkleRun = null;

/** Lazily runs the full P0 `pbr.frag` + 19-mutation WebGL2 parity sweep once per process. */
function getSharedPbrRun() {
  if (!cachedPbrRun) {
    cachedPbrRun = runPbrParityInBrowser({
      repoRoot: REPO_ROOT,
      requireBrowser: isCiOrRequired(),
    });
  }
  return cachedPbrRun;
}

/** Lazily runs the 32-frame moonlit still-frame WebGL2 twinkle & noise capture once per process. */
function getSharedTwinkleRun() {
  if (!cachedTwinkleRun) {
    cachedTwinkleRun = runMoonlitTwinkleInBrowser({
      repoRoot: REPO_ROOT,
      requireBrowser: isCiOrRequired(),
    });
  }
  return cachedTwinkleRun;
}

/** Lazily runs the full P0 `composite.frag` + 13-mutation WebGL2 parity sweep once per process. */
function getSharedCompositeRun() {
  if (!cachedCompositeRun) {
    cachedCompositeRun = runCompositeParityInBrowser({
      repoRoot: REPO_ROOT,
      requireBrowser: isCiOrRequired(),
    });
  }
  return cachedCompositeRun;
}

/** Checks whether one PBR category error summary satisfies the measured P0 tolerance. */
function withinPbrTolerance(metric) {
  return (
    metric.maxRel <= PBR_PARITY_TOLERANCES.maxRel ||
    metric.maxAbs <= PBR_PARITY_TOLERANCES.maxAbsFallback
  );
}

/** Checks whether a broken PBR mutation produced a clear error exceeding tolerance. */
function exceedsPbrTolerance(metric) {
  return (
    metric.maxRel > PBR_PARITY_TOLERANCES.maxRel &&
    metric.maxAbs > PBR_PARITY_TOLERANCES.maxAbsFallback
  );
}

describe("P0 shader-parity shared helpers and fault injectors", () => {
  // Verifies shared replacement and variant-building helpers apply edits and reject missing anchors or unknown names.
  it("builds shader variants and rejects missing anchors or unknown mutation names", () => {
    assert.equal(replaceRequired("float x = 1.0;", "1.0", "2.0", "x", "demo.frag"), "float x = 2.0;");
    assert.throws(
      () => replaceRequired("float x = 1.0;", "missing", "2.0", "x", "demo.frag"),
      /x anchor not found in demo\.frag/,
    );

    const map = { double: (s) => s + s };
    const built = buildShaderVariants("a", map, ["double"], "demo");
    assert.deepEqual(built, { baseline: "a", double: "aa" });
    assert.throws(() => buildShaderVariants("a", map, ["nope"], "demo"), RangeError);
  });

  // Verifies RGB error, pixel-grid error, named-case scanner, named-grid summarizer, and groupByKey math.
  it("computes RGB error metrics and summarizes named cases and grids accurately", () => {
    const zero = rgbError([0.5, 0.25, 0.1], [0.5, 0.25, 0.1]);
    assert.equal(zero.maxAbs, 0);
    assert.equal(zero.maxRel, 0);

    const err = rgbError([1.05, 0.0, 0.0], [1.0, 0.0, 0.0]);
    assert.ok(Math.abs(err.maxAbs - 0.05) < 1e-12);
    assert.ok(Math.abs(err.maxRel - 0.05) < 1e-12);

    const grid = gridRgbError(
      [
        [0.1, 0.2, 0.3],
        [0.5, 0.5, 0.5],
      ],
      [
        [0.1, 0.2, 0.3],
        [0.6, 0.5, 0.5],
      ],
    );
    assert.equal(grid.count, 2);
    assert.ok(Math.abs(grid.maxAbs - 0.1) < 1e-12);

    const scanned = scanNamedRgbCases(
      [
        { name: "ok", expected: [1, 1, 1] },
        { name: "bad", expected: [1, 1, 1] },
        { name: "skipped", expected: [1, 1, 1] },
      ],
      { ok: [1, 1, 1], bad: [1.2, 1, 1] },
    );
    assert.equal(scanned.worstCase, "bad");
    assert.ok(Math.abs(scanned.maxAbs - 0.2) < 1e-12);
    assert.equal(scanned.perCase.skipped, undefined);

    const grids = summarizeNamedGrids(
      [
        { name: "g1", expected: [[0.5, 0.5, 0.5]] },
        { name: "g2", expected: [[0.5, 0.5, 0.5]] },
      ],
      { g1: [[0.5, 0.5, 0.5]], g2: [[0.8, 0.5, 0.5]] },
    );
    assert.ok(Math.abs(grids.maxAbs - 0.3) < 1e-12);
    assert.equal(grids.entries.g1.maxAbs, 0);

    const grouped = groupByKey(
      [
        { g: "a", id: 1 },
        { g: "b", id: 2 },
        { g: "a", id: 3 },
      ],
      "g",
    );
    assert.deepEqual(
      grouped.a.map((x) => x.id),
      [1, 3],
    );
    assert.deepEqual(
      grouped.b.map((x) => x.id),
      [2],
    );
  });

  // Verifies all 22 pbr.frag and 13 composite.frag in-memory mutations apply cleanly and fail on empty source.
  it("applies every P0 pbr and composite mutation in memory and rejects missing anchors", () => {
    const pbrSrc = fs.readFileSync(PBR_FRAG_PATH, "utf8");
    const pbrVariants = buildPbrParityVariants(pbrSrc);
    assert.equal(pbrVariants.baseline, pbrSrc);
    assert.equal(Object.keys(PBR_MUTATIONS).length, 22);
    assert.deepEqual(Object.keys(PBR_MUTATION_TARGETS), Object.keys(PBR_MUTATIONS));
    for (const [name, fn] of Object.entries(PBR_MUTATIONS)) {
      assert.notEqual(pbrVariants[name], pbrSrc, `PBR mutation ${name} must alter pbr.frag`);
      assert.throws(() => fn("// empty shader"), Error);
    }
    assert.throws(() => buildPbrParityVariants(pbrSrc, ["unknown"]), RangeError);

    const compSrc = fs.readFileSync(COMPOSITE_FRAG_PATH, "utf8");
    const compVariants = buildCompositeParityVariants(compSrc);
    assert.equal(compVariants.baseline, compSrc);
    assert.equal(Object.keys(COMPOSITE_MUTATIONS).length, 13);
    assert.deepEqual(Object.keys(COMPOSITE_MUTATION_TARGETS), Object.keys(COMPOSITE_MUTATIONS));
    for (const [name, fn] of Object.entries(COMPOSITE_MUTATIONS)) {
      assert.notEqual(compVariants[name], compSrc, `composite mutation ${name} must alter composite.frag`);
      assert.throws(() => fn("// empty shader"), Error);
    }
    assert.throws(() => buildCompositeParityVariants(compSrc, ["unknown"]), RangeError);
  });

  // Verifies Rust reference loaders and variant summarizers match zero error on synthetic exact readbacks.
  it("loads Rust P0 references and summarizes exact synthetic readbacks with zero error", () => {
    const pbrRef = loadRustPbrRef(REPO_ROOT);
    assert.equal(pbrRef.target, "pbr");
    assert.ok(pbrRef.brdfCases.length >= 20);
    assert.equal(pbrRef.ltcCases.length, 6);
    assert.equal(pbrRef.probes.cases.length, 4);

    const synthPbr = {
      brdf: Object.fromEntries(pbrRef.brdfCases.map((c) => [c.name, c.expected])),
      ambient: Object.fromEntries(pbrRef.ambientCases.map((c) => [c.name, c.expected])),
      sphereLight: Object.fromEntries(pbrRef.sphereLightCases.map((c) => [c.name, c.expected])),
      spotRange: Object.fromEntries(pbrRef.spotRangeCases.map((c) => [c.name, c.expected])),
      ltc: Object.fromEntries(pbrRef.ltcCases.map((c) => [c.name, c.expected])),
      probes: Object.fromEntries(pbrRef.probes.cases.map((c) => [c.name, c.expectedIrradiance])),
      ibl: Object.fromEntries(pbrRef.ibl.cases.map((c) => [c.name, c.expectedIrradiance])),
      iblClearcoat: pbrRef.ibl.clearcoatIndirect.expected,
      ies: Object.fromEntries(pbrRef.iesCases.map((c) => [c.name, c.expected])),
      projector: Object.fromEntries(pbrRef.projector.cases.map((c) => [c.name, c.expected])),
      screenGi: Object.fromEntries(pbrRef.screenGiCases.map((c) => [c.name, c.expectedSpec])),
      subsurface: Object.fromEntries(pbrRef.subsurfaceCases.map((c) => [c.name, c.expectedSurface])),
      triplanar: Object.fromEntries(pbrRef.triplanarCases.map((c) => [c.name, c.expectedWeights])),
      specularAa: Object.fromEntries(pbrRef.specularAaCases.map((c) => [c.name, c.expected])),
      baked: Object.fromEntries(pbrRef.baked.cases.map((c) => [c.name, c.expected])),
    };
    const pbrSummary = summarizePbrVariant(synthPbr, pbrRef);
    assert.equal(pbrSummary.brdf.maxAbs, 0);
    assert.equal(pbrSummary.ltc.maxAbs, 0);
    assert.equal(pbrSummary.iblClearcoat.maxAbs, 0);
    assert.equal(pbrSummary.specularAa.maxAbs, 0);
    assert.equal(pbrSummary.baked.maxAbs, 0);

    const exactSynth = {
      brdf: Object.fromEntries(
        pbrRef.brdfCases
          .filter((c) => Array.isArray(c.expectedExact))
          .map((c) => [c.name, c.expectedExact]),
      ),
    };
    const exactSummary = summarizeBrdfExactParity(exactSynth, pbrRef);
    assert.ok(exactSummary.count >= 25);
    assert.equal(exactSummary.maxAbs, 0);
    assert.equal(exactSummary.maxRel, 0);
    assert.equal(exactSummary.byGroup.fresnel_lut, undefined);
    assert.equal(exactSummary.byGroup.diffuse_transmission, undefined);
    for (const grp of ["base", "clearcoat", "sheen", "anisotropy", "multiscatter", "layered"]) {
      assert.ok(exactSummary.byGroup[grp], `expected exact BRDF group ${grp}`);
    }
    const perturbed = {
      brdf: {
        ...exactSynth.brdf,
        brushed_steel_mid: exactSynth.brdf.brushed_steel_mid.map((v) => v * 1.02),
      },
    };
    const perturbedSummary = summarizeBrdfExactParity(perturbed, pbrRef);
    assert.equal(perturbedSummary.worstCase, "brushed_steel_mid");
    assert.ok(perturbedSummary.maxRel > PBR_BRDF_EXACT_TOLERANCE);
    const emptyExact = summarizeBrdfExactParity({ brdf: {} }, { brdfCases: [] });
    assert.equal(emptyExact.count, 0);
    assert.equal(emptyExact.maxRel, 0);
    assert.equal(emptyExact.worstCase, null);

    const compRef = loadRustCompositeRef(REPO_ROOT);
    assert.equal(compRef.target, "composite");
    assert.deepEqual(loadRustParityRef(REPO_ROOT, "composite").sources, compRef.sources);

    const synthComp = {
      tonemap: compRef.tonemap.expected,
      visionPerceive: compRef.visionPerceive.expected,
      visionBlur: compRef.visionBlur.expected,
      visionBlurMixed: compRef.visionBlurMixed.expected,
      bloomComposite: compRef.bloomComposite.expected,
      vignette: Object.fromEntries(compRef.vignetteCases.map((vc) => [vc.name, vc.expected])),
      grading: Object.fromEntries(compRef.grading.cases.map((gc) => [gc.name, gc.expected])),
      grain: Object.fromEntries(compRef.grain.frames.map((gf) => [String(gf.frame), gf.expected])),
      rcas: compRef.rcas.expected,
    };
    const compSummary = summarizeCompositeVariant(synthComp, compRef);
    assert.equal(compSummary.tonemap.maxAbs, 0);
    assert.equal(compSummary.visionPerceive.maxAbs, 0);
    assert.equal(compSummary.visionBlur.maxAbs, 0);
    assert.equal(compSummary.visionBlurMixed.maxAbs, 0);
    assert.equal(compSummary.vignette.maxAbs, 0);
    assert.equal(compSummary.grading.maxAbs, 0);
    assert.equal(compSummary.grain.maxAbs, 0);

    const inv = summarizeVisionPerceiveInvariants(compRef.visionPerceive.expected, compRef);
    assert.ok(inv && inv.gpuPurkinjeRatio >= 3.0);
    assert.ok(Math.abs(inv.gpuPurkinjeRatio - inv.rustPurkinjeRatio) < 1e-12);
    assert.deepEqual(inv.allNegGpu, [0, 0, 0]);
    assert.equal(summarizeVisionPerceiveInvariants(null, compRef), null);
    assert.equal(summarizeVisionPerceiveInvariants([], {}), null);
  });

  // Verifies extracted composite WebGL2 page helpers reject bad shader compiles and filter stage suites by target list.
  it("validates composite WebGL2 page helpers and suite target filtering", () => {
    const fakeGl = {
      VERTEX_SHADER: 1,
      FRAGMENT_SHADER: 2,
      COMPILE_STATUS: 3,
      LINK_STATUS: 4,
      TEXTURE_2D: 5,
      TEXTURE_3D: 6,
      RGBA16F: 7,
      RGBA32F: 8,
      RGBA8: 9,
      RGBA: 10,
      FLOAT: 11,
      UNSIGNED_BYTE: 12,
      NEAREST: 13,
      LINEAR: 14,
      CLAMP_TO_EDGE: 15,
      TEXTURE_MIN_FILTER: 16,
      TEXTURE_MAG_FILTER: 17,
      TEXTURE_WRAP_S: 18,
      TEXTURE_WRAP_T: 19,
      TEXTURE_WRAP_R: 20,
      createShader: () => ({}),
      shaderSource: () => {},
      compileShader: () => {},
      getShaderParameter: () => false,
      getShaderInfoLog: () => "syntax error",
      createFramebuffer: () => ({}),
      createVertexArray: () => ({}),
      bindVertexArray: () => {},
      createTexture: () => ({ id: Math.random() }),
      bindTexture: () => {},
      texImage2D: () => {},
      texImage3D: () => {},
      texParameteri: () => {},
    };
    const helpers = createCompositeGlHelpers(fakeGl, false);
    assert.throws(() => helpers.compileShader(1, "bad"), /shader compile failed: syntax error/);

    const compRef = loadRustCompositeRef(REPO_ROOT);
    const textures = buildCompositeParityTextures(fakeGl, helpers, compRef);
    assert.ok(textures.blurMixedSceneTex && textures.blurMixedU1Tex && textures.visionTex);

    const calls = [];
    const mockDraw = (_prog, w, h, opts) => {
      calls.push({ w, h, pass: opts.pass, vision: opts.vision });
      return [[0, 0, 0]];
    };
    const partial = runCompositeParitySuite(mockDraw, {}, textures, compRef, ["visionBlurMixed"]);
    assert.equal(calls.length, 1);
    assert.equal(partial.tonemap, null);
    assert.equal(partial.visionBlur, null);
    assert.deepEqual(partial.visionBlurMixed, [[0, 0, 0]]);
  });

  // Verifies browser-side page renderers fail fast when WebGL2 or EXT_color_buffer_float is missing.
  it("rejects unavailable WebGL2 context or float extension in P0 page renderers", () => {
    const prevDoc = globalThis.document;
    try {
      globalThis.document = {
        createElement: () => ({ width: 0, height: 0, getContext: () => null }),
      };
      assert.throws(
        () => renderPbrParityInPage({ meshVertSrc: "", variants: {}, rustRef: {} }),
        /WebGL2 context unavailable/,
      );
      assert.throws(
        () => renderCompositeParityInPage({ fullscreenVertSrc: "", variants: {}, rustRef: {} }),
        /WebGL2 context unavailable/,
      );

      globalThis.document = {
        createElement: () => ({
          width: 0,
          height: 0,
          getContext: () => ({ getExtension: () => null }),
        }),
      };
      assert.throws(
        () => renderPbrParityInPage({ meshVertSrc: "", variants: {}, rustRef: {} }),
        /EXT_color_buffer_float unavailable/,
      );
      assert.throws(
        () => renderCompositeParityInPage({ fullscreenVertSrc: "", variants: {}, rustRef: {} }),
        /EXT_color_buffer_float unavailable/,
      );
    } finally {
      if (prevDoc === undefined) delete globalThis.document;
      else globalThis.document = prevDoc;
    }
  });
});

describe("P0 WebGL2 shader parity execution and acceptance values", () => {
  // Verifies unmodified pbr.frag matches every P0 Rust model within measured tolerances.
  it("verifies pbr frag matches all P0 Rust models within tolerance", async (t) => {
    const run = await getSharedPbrRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(run.reason);
      return;
    }

    const b = run.results.baseline;
    const categories = [
      "brdf",
      "ambient",
      "sphereLight",
      "spotRange",
      "ltc",
      "probes",
      "ibl",
      "iblClearcoat",
      "ies",
      "projector",
      "screenGi",
      "subsurface",
      "triplanar",
      "specularAa",
      "baked",
    ];
    for (const cat of categories) {
      assert.ok(
        withinPbrTolerance(b[cat]),
        `pbr.frag baseline ${cat} exceeded tolerance: maxAbs=${b[cat].maxAbs}, maxRel=${b[cat].maxRel} (worst=${b[cat].worstCase})`,
      );
    }
  });

  // Acceptance test: headless WebGL2 pbr.frag matches analytical f64 Rust brdf_in_frame within 0 +/- 1% across base and layered surfaces.
  it("shader_matches_rust_brdf", async (t) => {
    const run = await getSharedPbrRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(run.reason);
      return;
    }

    const exact = run.brdfExact;
    assert.ok(
      exact && exact.count >= 25,
      `expected at least 25 exact analytical BRDF parity cases, got ${exact?.count}`,
    );
    const requiredGroups = [
      "base",
      "clearcoat",
      "sheen",
      "anisotropy",
      "multiscatter",
      "layered",
    ];
    for (const grp of requiredGroups) {
      assert.ok(exact.byGroup[grp], `missing analytical BRDF group ${grp}`);
      assert.ok(
        Math.abs(exact.byGroup[grp].maxRel - 0) <= PBR_BRDF_EXACT_TOLERANCE,
        `pbr.frag exact BRDF group ${grp} expected 0 +/- 1%, got maxRel=${exact.byGroup[grp].maxRel} (worst=${exact.byGroup[grp].worstCase})`,
      );
    }
    for (const name of [
      "brushed_steel_head_on",
      "brushed_steel_mid",
      "brushed_steel_grazing",
      "layered_all",
    ]) {
      assert.ok(exact.perCase[name], `missing layered BRDF case ${name}`);
    }
    assert.ok(
      Math.abs(exact.maxRel - 0) <= PBR_BRDF_EXACT_TOLERANCE,
      `pbr.frag vs analytical Rust brdf_in_frame expected 0 +/- 1%, got maxRel=${exact.maxRel}, maxAbs=${exact.maxAbs} (worst=${exact.worstCase})`,
    );
  });

  // Verifies unmodified composite.frag matches tonemap, vision, bloom, vignette, LUT, and grain within 1e-3.
  it("verifies composite frag matches all P0 Rust models within tolerance", async (t) => {
    const run = await getSharedCompositeRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(run.reason);
      return;
    }

    const b = run.results.baseline;
    for (const stage of [
      "tonemap",
      "visionPerceive",
      "visionBlur",
      "visionBlurMixed",
      "bloomComposite",
      "vignette",
      "grading",
      "grain",
      "rcas",
    ]) {
      assert.ok(
        b[stage].maxAbs <= COMPOSITE_PARITY_TOLERANCE,
        `composite.frag baseline ${stage} maxAbs ${b[stage].maxAbs} exceeded ${COMPOSITE_PARITY_TOLERANCE}`,
      );
    }
  });

  // Verifies composite.frag night-vision perceive, CIE 191 mesopic blend, Purkinje blue-over-red shift, mixed bloom acuity blur, and all 6 targeted fault injectors against Rust vision.rs.
  it("composite_vision_perceive_mesopic_and_blur_parity", async (t) => {
    const run = await getSharedCompositeRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(run.reason);
      return;
    }

    const b = run.results.baseline;
    assert.ok(
      b.visionPerceive.maxAbs <= COMPOSITE_PARITY_TOLERANCE,
      `visionPerceive maxAbs=${b.visionPerceive.maxAbs} exceeded ${COMPOSITE_PARITY_TOLERANCE}`,
    );
    assert.ok(
      b.visionBlur.maxAbs <= COMPOSITE_PARITY_TOLERANCE,
      `visionBlur maxAbs=${b.visionBlur.maxAbs} exceeded ${COMPOSITE_PARITY_TOLERANCE}`,
    );
    assert.ok(
      b.visionBlurMixed.maxAbs <= COMPOSITE_PARITY_TOLERANCE,
      `visionBlurMixed maxAbs=${b.visionBlurMixed.maxAbs} exceeded ${COMPOSITE_PARITY_TOLERANCE}`,
    );

    const inv = run.visionInvariants;
    assert.ok(inv, "expected GPU visionInvariants summary from visionPerceive");
    assert.ok(
      inv.gpuPurkinjeRatio >= 3.0,
      `expected GPU Purkinje blue/red ratio >= 3.0, got ${inv.gpuPurkinjeRatio}`,
    );
    assert.ok(
      Math.abs(inv.gpuPurkinjeRatio - inv.rustPurkinjeRatio) / inv.rustPurkinjeRatio <= 0.01,
      `GPU Purkinje ratio ${inv.gpuPurkinjeRatio} diverged from Rust ${inv.rustPurkinjeRatio}`,
    );
    assert.ok(
      inv.pureRedGpu.every((c) => Number.isFinite(c) && c >= 0),
      `pureRed GPU output must clamp negative scotopic cleanly: ${JSON.stringify(inv.pureRedGpu)}`,
    );
    assert.ok(
      inv.allNegGpu.every((c) => Number.isFinite(c) && c >= 0 && c <= 1e-6),
      `allNeg GPU output must clamp to zero: ${JSON.stringify(inv.allNegGpu)}`,
    );
    const photopicErr = rgbError(inv.photopicGpu, inv.photopicInput);
    assert.ok(
      photopicErr.maxAbs <= COMPOSITE_PARITY_TOLERANCE,
      `photopic GPU pass-through mismatch: maxAbs=${photopicErr.maxAbs}`,
    );

    const visionFaults = [
      ["mesopicPerceive", (r) => r.visionPerceive],
      ["mesopicVPrime", (r) => r.visionPerceive],
      ["mesopicFormula", (r) => r.visionPerceive],
      ["scotopicWeights", (r) => r.visionPerceive],
      ["blurRadius", (r) => r.visionBlur],
      ["blurBloomWeight", (r) => r.visionBlurMixed],
    ];
    for (const [name, pick] of visionFaults) {
      const m = pick(run.results[name]);
      assert.ok(
        m.maxAbs > COMPOSITE_PARITY_TOLERANCE,
        `night-vision fault injector ${name} was not caught: maxAbs=${m.maxAbs}`,
      );
    }
  });

  // Acceptance test: every P0 shader and Rust model pair from the report has an execution parity test.
  it("p0_shaders_without_parity_test", async () => {
    const pbrRef = loadRustPbrRef(REPO_ROOT);
    const compRef = loadRustCompositeRef(REPO_ROOT);
    const coveredSources = new Set([...pbrRef.sources, ...compRef.sources]);

    const requiredP0Sources = [
      "crates/simbiguity-render/src/brdf.rs",
      "crates/simbiguity-render/src/brdf_layers.rs",
      "crates/simbiguity-render/src/brdf_fresnel.rs",
      "crates/simbiguity-render/src/ltc.rs",
      "crates/simbiguity-render/src/probes/octahedral.rs",
      "crates/simbiguity-render/src/probes/lookup.rs",
      "crates/simbiguity-render/src/ibl.rs",
      "crates/simbiguity-render/src/photometry.rs",
      "crates/simbiguity-render/src/projector.rs",
      "crates/simbiguity-render/src/screen_gi.rs",
      "crates/simbiguity-render/src/subsurface.rs",
      "crates/simbiguity-render/src/catalog_material.rs",
      "crates/simbiguity-render/src/tonemap.rs",
      "crates/simbiguity-render/src/vision.rs",
      "crates/simbiguity-render/src/bloom.rs",
      "crates/simbiguity-render/src/physical_camera.rs",
    ];
    const missing = requiredP0Sources.filter((src) => !coveredSources.has(src));
    assert.equal(missing.length, 0, `P0 Rust models without parity test: ${missing.join(", ")}`);
  });

  // Acceptance test: all 27 deliberately broken P0 shader copies fail their parity checks.
  it("broken_shader_copies_caught", async (t) => {
    const pbrRun = await getSharedPbrRun();
    const compRun = await getSharedCompositeRun();
    if (!pbrRun.available || !compRun.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(pbrRun.reason || compRun.reason);
      return;
    }

    const pbrCategoryCheck = {
      ggxD: (r) => r.brdfByGroup.base,
      visibility: (r) => r.brdfByGroup.base,
      schlick: (r) => r.brdfByGroup.base,
      clearcoat: (r) => r.brdfByGroup.clearcoat,
      sheen: (r) => r.brdfByGroup.sheen,
      anisotropy: (r) => r.brdfByGroup.anisotropy,
      multiscatter: (r) => r.brdfByGroup.multiscatter,
      fresnelLut: (r) => r.brdfByGroup.fresnel_lut,
      sphereFormFactor: (r) => r.sphereLight,
      diffuseTransmission: (r) => r.brdfByGroup.diffuse_transmission,
      ltcEdge: (r) => r.ltc,
      probeOct: (r) => r.probes,
      skySh: (r) => r.ibl,
      iesProfile: (r) => r.ies,
      projector: (r) => r.projector,
      envBrdf: (r) => r.screenGi,
      thinSss: (r) => r.subsurface,
      triplanar: (r) => r.triplanar,
      specularAa: (r) => r.specularAa,
      bakedLightmap: (r) => r.baked,
      bakedReflection: (r) => r.baked,
      bakedVolume: (r) => r.baked,
    };

    let pbrCaught = 0;
    for (const [name, pick] of Object.entries(pbrCategoryCheck)) {
      const metric = pick(pbrRun.results[name]);
      assert.ok(
        exceedsPbrTolerance(metric),
        `broken pbr.frag mutation ${name} was not caught: maxAbs=${metric.maxAbs}, maxRel=${metric.maxRel}`,
      );
      pbrCaught++;
    }
    assert.equal(pbrCaught, Object.keys(PBR_MUTATIONS).length);

    const compStageCheck = {
      filmicCurve: (r) => r.tonemap,
      agxMatrices: (r) => r.tonemap,
      srgbEncode: (r) => r.tonemap,
      mesopicPerceive: (r) => r.visionPerceive,
      mesopicVPrime: (r) => r.visionPerceive,
      mesopicFormula: (r) => r.visionPerceive,
      scotopicWeights: (r) => r.visionPerceive,
      blurRadius: (r) => r.visionBlur,
      blurBloomWeight: (r) => r.visionBlurMixed,
      bloomTent: (r) => r.bloomComposite,
      vignette: (r) => r.vignette,
      gradingLut: (r) => r.grading,
      grain: (r) => r.grain,
    };

    let compCaught = 0;
    for (const [name, pick] of Object.entries(compStageCheck)) {
      const metric = pick(compRun.results[name]);
      assert.ok(
        metric.maxAbs > COMPOSITE_PARITY_TOLERANCE,
        `broken composite.frag mutation ${name} was not caught: maxAbs=${metric.maxAbs}`,
      );
      compCaught++;
    }
    assert.equal(compCaught, Object.keys(COMPOSITE_MUTATIONS).length);

    const brokenShaderCopiesCaught = pbrCaught === 22 && compCaught === 13 ? 1 : 0;
    assert.equal(brokenShaderCopiesCaught, 1);
  });

  // Verifies twinkle-runner pure helpers summarize luminance frames, build bisect shader variants, and load payloads.
  it("summarizes luminance frames and builds moonlit twinkle bisect variants", () => {
    const empty = summarizeLuminanceFrames([], { width: 5, height: 5, warmup: 2 });
    assert.equal(empty.twinkleFraction, 0);
    assert.equal(empty.temporalNoiseP99, 0);

    const flat = new Float32Array(25).fill(0.1);
    const spike = new Float32Array(25).fill(0.1);
    spike[12] = 0.9;
    const steady = summarizeLuminanceFrames([spike, spike, spike, spike], {
      width: 5,
      height: 5,
      warmup: 1,
    });
    assert.equal(steady.twinklePixels, 0);
    assert.equal(steady.temporalNoiseMax, 0);

    const flick = summarizeLuminanceFrames([flat, spike, flat, spike, flat], {
      width: 5,
      height: 5,
      warmup: 1,
    });
    assert.equal(flick.twinklePixels, 1);
    assert.equal(flick.innerPixels, 9);
    assert.ok(Math.abs(flick.twinkleFraction - 1 / 9) < 1e-12);
    assert.ok(Math.abs(flick.temporalNoiseMax - 0.4) < 1e-6);

    const shaders = readSiteShaders(REPO_ROOT);
    assert.ok(shaders["pbr.frag"] && shaders["taa.frag"] && shaders["composite.frag"]);
    const variants = buildTwinkleBisectVariants(shaders);
    assert.equal(variants.length, 7);
    assert.equal(variants[0].name, "baseline");
    for (const v of variants.slice(1)) {
      const [file, src] = Object.entries(v.overrides)[0];
      assert.notEqual(src, shaders[file], `bisect variant ${v.name} must alter ${file}`);
    }

    const smallPayload = loadMoonlitTwinklePayload(REPO_ROOT, { width: 16, height: 12, frames: 2 });
    assert.equal(smallPayload.target, "moonlit-twinkle");
    assert.equal(smallPayload.frameCommands.length, 2);
    assert.equal(typeof renderTwinkleVariantsInPage, "function");
  });

  // Acceptance test: headless WebGL2 pbr.frag specular AA matches Rust model within 1e-3 and catches broken mutation.
  it("specular_aa_parity", async (t) => {
    const pbrRun = await getSharedPbrRun();
    if (!pbrRun.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(pbrRun.reason);
      return;
    }

    const base = pbrRun.results.baseline.specularAa;
    assert.ok(
      Math.abs(base.maxRel - 0) <= 1e-3,
      `pbr.frag specularAa parity expected 0 +/- 1e-3, got maxRel=${base.maxRel}, maxAbs=${base.maxAbs} (worst=${base.worstCase})`,
    );
    const broken = pbrRun.results.specularAa.specularAa;
    assert.ok(
      broken.maxRel > 1e-2,
      `broken specularAa mutation must fail parity check: maxRel=${broken.maxRel}`,
    );
  });

  // Acceptance test: 32 still frames of normal-mapped surfaces under moonlight have twinkle fraction at most 0.0001.
  it("moonlit_still_frame_twinkle_fraction", async (t) => {
    const run = await getSharedTwinkleRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 moonlit twinkle tests");
      t.skip(run.reason);
      return;
    }

    const m = run.results.baseline;
    assert.ok(
      m.twinkleFraction <= 0.0001,
      `moonlit twinkle_fraction ${m.twinkleFraction} (${m.twinklePixels}/${m.innerPixels}) exceeded 0.0001`,
    );
  });

  // Acceptance test: 32 still frames of normal-mapped surfaces under moonlight have post-warmup p99 temporal noise at most 0.01.
  it("moonlit_still_frame_temporal_noise_p99", async (t) => {
    const run = await getSharedTwinkleRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 moonlit twinkle tests");
      t.skip(run.reason);
      return;
    }

    const m = run.results.baseline;
    assert.ok(
      m.temporalNoiseP99 <= 0.01,
      `moonlit temporal_noise_p99 ${m.temporalNoiseP99} (max=${m.temporalNoiseMax}) exceeded 0.01`,
    );
  });

  // Acceptance test: zero shader vs Rust mismatches remain above tolerance across all P0 categories.
  it("mismatches_left_unfixed", async (t) => {
    const pbrRun = await getSharedPbrRun();
    const compRun = await getSharedCompositeRun();
    if (!pbrRun.available || !compRun.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(pbrRun.reason || compRun.reason);
      return;
    }

    const mismatches = [];
    const pb = pbrRun.results.baseline;
    for (const [cat, metric] of Object.entries(pb)) {
      if (cat === "brdfByGroup") continue;
      if (!withinPbrTolerance(metric)) {
        mismatches.push(`pbr.${cat}(maxAbs=${metric.maxAbs},maxRel=${metric.maxRel})`);
      }
    }
    const cb = compRun.results.baseline;
    for (const [stage, metric] of Object.entries(cb)) {
      if (metric.maxAbs > COMPOSITE_PARITY_TOLERANCE) {
        mismatches.push(`composite.${stage}(maxAbs=${metric.maxAbs})`);
      }
    }
    assert.equal(mismatches.length, 0, `unfixed P0 mismatches: ${mismatches.join(", ")}`);
  });

  // Acceptance test: zero grep-only shader parity checks remain in Rust tests.
  it("grep_only_shader_checks", () => {
    const brdfSrc = fs.readFileSync(BRDF_RS_PATH, "utf8");
    const grepChecks = [];
    if (brdfSrc.includes("fn shader_matches_rust_brdf")) {
      grepChecks.push("brdf.rs::shader_matches_rust_brdf");
    }
    if (/read_to_string[\s\S]{0,160}pbr\.frag/.test(brdfSrc)) {
      grepChecks.push("brdf.rs reads pbr.frag text");
    }
    if (/read_to_string[\s\S]{0,160}composite\.frag/.test(brdfSrc)) {
      grepChecks.push("brdf.rs reads composite.frag text");
    }
    assert.equal(grepChecks.length, 0, `grep-only shader checks found: ${grepChecks.join(", ")}`);
  });

  // Acceptance test: zero realism floors in site/realism-floor.txt were raised above baseline.
  it("realism_floors_raised", () => {
    const text = fs.readFileSync(REALISM_FLOOR_PATH, "utf8");
    const raised = [];
    for (const line of text.split(/\r?\n/)) {
      const m = line.trim().match(/^(\S+)\s+flip\s+([0-9.]+)$/);
      if (!m) continue;
      const [, demo, rawVal] = m;
      const val = Number(rawVal);
      if (demo in BASELINE_REALISM_FLOORS && val > BASELINE_REALISM_FLOORS[demo]) {
        raised.push(`${demo}: ${BASELINE_REALISM_FLOORS[demo]} -> ${val}`);
      }
    }
    assert.equal(raised.length, 0, `realism floors raised: ${raised.join(", ")}`);
  });

  // Verifies pbr.frag spectral env_brdf path (u_film.x > 0.5) scales white env_brdf by Fresnel LUT under IBL.
  it("verifies pbr frag spectral env_brdf indirect specular matches Rust model", async (t) => {
    const pbrRef = loadRustPbrRef(REPO_ROOT);
    const meshVertSrc = fs.readFileSync(path.join(REPO_ROOT, "site/js/shaders/mesh.vert"), "utf8");
    const pbrFragSrc = fs.readFileSync(PBR_FRAG_PATH, "utf8");
    const run = await runInWebGL2Browser(
      ({ meshVertSrc: vsSrc, pbrFragSrc: fsSrc, goldAsset, shUniforms }) => {
        const canvas = document.createElement("canvas");
        canvas.width = 1;
        canvas.height = 1;
        const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
        if (!gl || !gl.getExtension("EXT_color_buffer_float")) {
          throw new Error("WebGL2 EXT_color_buffer_float unavailable");
        }
        const compile = (type, src) => {
          const sh = gl.createShader(type);
          gl.shaderSource(sh, src);
          gl.compileShader(sh);
          if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
            throw new Error(gl.getShaderInfoLog(sh) || "shader compile failed");
          }
          return sh;
        };
        const prog = gl.createProgram();
        gl.attachShader(prog, compile(gl.VERTEX_SHADER, vsSrc));
        gl.attachShader(prog, compile(gl.FRAGMENT_SHADER, fsSrc));
        gl.linkProgram(prog);
        if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
          throw new Error(gl.getProgramInfoLog(prog) || "program link failed");
        }
        gl.useProgram(prog);
        const fbo = gl.createFramebuffer();
        gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
        for (let a = 0; a < 4; a++) {
          const tex = gl.createTexture();
          gl.bindTexture(gl.TEXTURE_2D, tex);
          gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 1, 1, 0, gl.RGBA, gl.FLOAT, null);
          gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + a, gl.TEXTURE_2D, tex, 0);
        }
        gl.drawBuffers([
          gl.COLOR_ATTACHMENT0,
          gl.COLOR_ATTACHMENT1,
          gl.COLOR_ATTACHMENT2,
          gl.COLOR_ATTACHMENT3,
        ]);
        const bindTex2D = (unit, w, h, data) => {
          const tex = gl.createTexture();
          gl.activeTexture(gl.TEXTURE0 + unit);
          gl.bindTexture(gl.TEXTURE_2D, tex);
          gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, data);
          gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
          gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
          gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
          gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        };
        bindTex2D(0, 1, 1, new Uint8Array([255, 255, 255, 255]));
        bindTex2D(1, 1, 1, new Uint8Array([255, 255, 255, 255]));
        bindTex2D(2, 1, 1, new Uint8Array([128, 128, 255, 255]));
        bindTex2D(11, 1, 1, new Uint8Array([255, 255, 255, 255]));
        bindTex2D(12, 1, 1, new Uint8Array([255, 255, 255, 255]));
        bindTex2D(13, 1, 1, new Uint8Array([255, 255, 255, 255]));
        bindTex2D(14, goldAsset.width, goldAsset.height, new Uint8Array(goldAsset.pixels));
        bindTex2D(15, 1, 1, new Uint8Array([255, 255, 255, 255]));
        const shadowArr = gl.createTexture();
        gl.activeTexture(gl.TEXTURE0 + 3);
        gl.bindTexture(gl.TEXTURE_2D_ARRAY, shadowArr);
        gl.texImage3D(
          gl.TEXTURE_2D_ARRAY,
          0,
          gl.R32F,
          2,
          2,
          4,
          0,
          gl.RED,
          gl.FLOAT,
          new Float32Array(16).fill(1e30),
        );
        gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        const bakedArr = gl.createTexture();
        gl.activeTexture(gl.TEXTURE0 + 4);
        gl.bindTexture(gl.TEXTURE_2D_ARRAY, bakedArr);
        gl.texImage3D(
          gl.TEXTURE_2D_ARRAY,
          0,
          gl.RGBA32F,
          1,
          1,
          1,
          0,
          gl.RGBA,
          gl.FLOAT,
          new Float32Array(4),
        );
        gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        for (let s = 0; s < 4; s++) {
          const cube = gl.createTexture();
          gl.activeTexture(gl.TEXTURE0 + 7 + s);
          gl.bindTexture(gl.TEXTURE_CUBE_MAP, cube);
          for (let f = 0; f < 6; f++) {
            gl.texImage2D(
              gl.TEXTURE_CUBE_MAP_POSITIVE_X + f,
              0,
              gl.R32F,
              1,
              1,
              0,
              gl.RED,
              gl.FLOAT,
              new Float32Array([1e30]),
            );
          }
          gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
          gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        }
        const id = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
        const u = (n) => gl.getUniformLocation(prog, n);
        gl.uniformMatrix4fv(u("u_viewProj"), false, id);
        gl.uniformMatrix4fv(u("u_model"), false, id);
        for (const [name, unit] of [
          ["u_albedoMap", 0],
          ["u_metalRoughMap", 1],
          ["u_normalMap", 2],
          ["u_shadowMaps", 3],
          ["u_shadowCube0", 7],
          ["u_shadowCube1", 8],
          ["u_shadowCube2", 9],
          ["u_shadowCube3", 10],
          ["u_heightMap", 11],
          ["u_projMap", 12],
          ["u_cloudShadowMap", 12],
          ["u_essLut", 13],
          ["u_fresnelLut", 14],
          ["u_probes", 15],
          ["u_bakedAtlas", 4],
          ["u_skyIbl", 5],
          ["u_reflProbes", 6],
        ]) {
          const loc = u(name);
          if (loc) gl.uniform1i(loc, unit);
        }
        gl.uniform1f(u("u_exposure"), 1.0);
        gl.uniform1f(u("u_linearOut"), 1.0);
        gl.uniform1f(u("u_ambient"), 0.0);
        gl.uniform1f(u("u_emissive"), 0.0);
        gl.uniform1f(u("u_parallax"), 0.0);
        gl.uniform1f(u("u_transmissionDiffuse"), 0.0);
        gl.uniform4f(u("u_probeCounts"), 0, 0, 0, 0);
        gl.uniform4f(u("u_bakedParams"), 0, 0, 0, 0);
        gl.uniform4f(u("u_coat"), 0, 0, 0, 0);
        gl.uniform4f(u("u_sheen"), 0, 0, 0, 1);
        gl.uniform4f(u("u_uvScale"), 1, 1, 0, 0);
        gl.uniform4f(u("u_triplanar"), 0, 0, 1, 0);
        gl.uniform4f(u("u_cloudShadow"), 0, 0, 1, 0);
        gl.uniform4f(u("u_lightLutParams"), 32, 32, 0, 0);
        gl.uniform4f(u("u_subsurface"), 0, 0, 0, 0);
        gl.uniform4f(u("u_snow"), 0, 0, 0, 0);
        gl.uniform4f(u("u_gi"), 0, 0, 0, 0);
        gl.uniform4f(u("u_color"), 0.5, 0.5, 0.5, 1.0);
        gl.uniform4f(u("u_surface"), 0.35, 1.0, 0.0, 1.5);
        gl.uniform4f(u("u_eye"), 0.0, 2.0, 0.0, 1.0);
        for (let i = 0; i < 7; i++) {
          const v = shUniforms[i];
          gl.uniform4f(u(`u_skySh${i}`), v[0], v[1], v[2], v[3]);
        }
        gl.uniform4f(u("u_skyIblParams"), 0, 0, 0, 1);
        gl.uniform4f(u("u_reflProbeParams"), 0, 0, 0, 0);

        const vao = gl.createVertexArray();
        gl.bindVertexArray(vao);
        const vbo = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
        const verts = new Float32Array([
          -1, -1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1,
          3, -1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1,
          -1, 3, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1,
        ]);
        gl.bufferData(gl.ARRAY_BUFFER, verts, gl.STATIC_DRAW);
        gl.enableVertexAttribArray(0);
        gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 48, 0);
        gl.enableVertexAttribArray(1);
        gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 48, 12);
        gl.enableVertexAttribArray(3);
        gl.vertexAttribPointer(3, 2, gl.FLOAT, false, 48, 24);
        gl.enableVertexAttribArray(4);
        gl.vertexAttribPointer(4, 4, gl.FLOAT, false, 48, 32);
        gl.viewport(0, 0, 1, 1);

        const drawWithFilm = (flag) => {
          gl.uniform4f(u("u_film"), flag, 0.0, 1.0, 0.0);
          gl.drawArrays(gl.TRIANGLES, 0, 3);
          gl.readBuffer(gl.COLOR_ATTACHMENT0);
          const px = new Float32Array(4);
          gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, px);
          return [px[0], px[1], px[2]];
        };
        return { spectral: drawWithFilm(1.0), schlick: drawWithFilm(0.0) };
      },
      {
        meshVertSrc,
        pbrFragSrc,
        goldAsset: pbrRef.assets.goldFresnelLut,
        shUniforms: pbrRef.ibl.shUniforms,
      },
      { repoRoot: REPO_ROOT },
    );
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(run.reason);
      return;
    }

    // At n = v = (0, 1, 0), nv = 1.0, gold Fresnel LUT texel u = 1.0 is the last texel of goldFresnelLut.
    const gold = pbrRef.assets.goldFresnelLut;
    const lastIdx = (gold.width - 1) * 4;
    const goldF0 = [
      gold.pixels[lastIdx] / 255,
      gold.pixels[lastIdx + 1] / 255,
      gold.pixels[lastIdx + 2] / 255,
    ];
    const r = 0.35;
    const r0 = -r + 1.0;
    const r1 = r * -0.0275 + 0.0425;
    const r2 = r * -0.572 + 1.04;
    const r3 = r * 0.022 - 0.04;
    const a004 = Math.min(r0 * r0, 2 ** -9.28) * r0 + r1;
    const eWhite = Math.min(1.0, Math.max(0.0, -1.04 * a004 + r2 + (1.04 * a004 + r3)));
    const upCase = pbrRef.ibl.cases.find((c) => c.normal[1] === 1 && c.normal[0] === 0 && c.normal[2] === 0);
    assert.ok(upCase, "expected sky IBL up-normal reference case");
    const irr = upCase.expectedIrradiance;
    const expectedSpectral = [0, 1, 2].map((k) => (goldF0[k] * eWhite * irr[k]) / Math.PI);
    const err = rgbError(run.value.spectral, expectedSpectral);
    assert.ok(
      err.maxRel <= 0.015,
      `pbr.frag spectral env_brdf indirect mismatch: got=${run.value.spectral}, expected=${expectedSpectral}, maxRel=${err.maxRel}`,
    );
    // Neutral grey base color [0.5; 3] under Schlick produces equal R/G/B weights,
    // whereas spectral gold Fresnel LUT produces strongly golden R > G > B.
    const [sr, sg, sb] = run.value.spectral;
    const [gr, gg, gb] = run.value.schlick;
    assert.ok(
      sr / irr[0] > sg / irr[1] && sg / irr[1] > sb / irr[2],
      `spectral gold indirect must preserve R > G > B reflectance: ${run.value.spectral}`,
    );
    assert.ok(
      Math.abs(((sr - gr) * Math.PI) / irr[0]) > 0.2,
      `u_film.x > 0.5 must diverge from Schlick base f0=0.5: spectral=${run.value.spectral} vs schlick=${run.value.schlick}`,
    );
  });
});
