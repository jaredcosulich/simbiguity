import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import { isCiOrRequired } from "../../scripts/shader-parity/webgl2-harness.js";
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
  PBR_MUTATION_TARGETS,
  PBR_PARITY_TOLERANCES,
  loadRustPbrRef,
  renderPbrParityInPage,
  runPbrParityInBrowser,
  summarizePbrVariant,
} from "../../scripts/shader-parity/pbr-runner.js";
import {
  COMPOSITE_MUTATION_TARGETS,
  COMPOSITE_PARITY_TOLERANCE,
  loadRustCompositeRef,
  renderCompositeParityInPage,
  runCompositeParityInBrowser,
  summarizeCompositeVariant,
} from "../../scripts/shader-parity/composite-runner.js";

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

/** Lazily runs the full P0 `pbr.frag` + 18-mutation WebGL2 parity sweep once per process. */
function getSharedPbrRun() {
  if (!cachedPbrRun) {
    cachedPbrRun = runPbrParityInBrowser({
      repoRoot: REPO_ROOT,
      requireBrowser: isCiOrRequired(),
    });
  }
  return cachedPbrRun;
}

/** Lazily runs the full P0 `composite.frag` + 9-mutation WebGL2 parity sweep once per process. */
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

  // Verifies all 18 pbr.frag and 9 composite.frag in-memory mutations apply cleanly and fail on empty source.
  it("applies every P0 pbr and composite mutation in memory and rejects missing anchors", () => {
    const pbrSrc = fs.readFileSync(PBR_FRAG_PATH, "utf8");
    const pbrVariants = buildPbrParityVariants(pbrSrc);
    assert.equal(pbrVariants.baseline, pbrSrc);
    assert.equal(Object.keys(PBR_MUTATIONS).length, 18);
    assert.deepEqual(Object.keys(PBR_MUTATION_TARGETS), Object.keys(PBR_MUTATIONS));
    for (const [name, fn] of Object.entries(PBR_MUTATIONS)) {
      assert.notEqual(pbrVariants[name], pbrSrc, `PBR mutation ${name} must alter pbr.frag`);
      assert.throws(() => fn("// empty shader"), Error);
    }
    assert.throws(() => buildPbrParityVariants(pbrSrc, ["unknown"]), RangeError);

    const compSrc = fs.readFileSync(COMPOSITE_FRAG_PATH, "utf8");
    const compVariants = buildCompositeParityVariants(compSrc);
    assert.equal(compVariants.baseline, compSrc);
    assert.equal(Object.keys(COMPOSITE_MUTATIONS).length, 9);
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
    };
    const pbrSummary = summarizePbrVariant(synthPbr, pbrRef);
    assert.equal(pbrSummary.brdf.maxAbs, 0);
    assert.equal(pbrSummary.ltc.maxAbs, 0);
    assert.equal(pbrSummary.iblClearcoat.maxAbs, 0);

    const compRef = loadRustCompositeRef(REPO_ROOT);
    assert.equal(compRef.target, "composite");
    assert.deepEqual(loadRustParityRef(REPO_ROOT, "composite").sources, compRef.sources);

    const synthComp = {
      tonemap: compRef.tonemap.expected,
      visionPerceive: compRef.visionPerceive.expected,
      visionBlur: compRef.visionBlur.expected,
      bloomComposite: compRef.bloomComposite.expected,
      vignette: Object.fromEntries(compRef.vignetteCases.map((vc) => [vc.name, vc.expected])),
      grading: Object.fromEntries(compRef.grading.cases.map((gc) => [gc.name, gc.expected])),
      grain: Object.fromEntries(compRef.grain.frames.map((gf) => [String(gf.frame), gf.expected])),
    };
    const compSummary = summarizeCompositeVariant(synthComp, compRef);
    assert.equal(compSummary.tonemap.maxAbs, 0);
    assert.equal(compSummary.vignette.maxAbs, 0);
    assert.equal(compSummary.grading.maxAbs, 0);
    assert.equal(compSummary.grain.maxAbs, 0);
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
    ];
    for (const cat of categories) {
      assert.ok(
        withinPbrTolerance(b[cat]),
        `pbr.frag baseline ${cat} exceeded tolerance: maxAbs=${b[cat].maxAbs}, maxRel=${b[cat].maxRel} (worst=${b[cat].worstCase})`,
      );
    }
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
      "bloomComposite",
      "vignette",
      "grading",
      "grain",
    ]) {
      assert.ok(
        b[stage].maxAbs <= COMPOSITE_PARITY_TOLERANCE,
        `composite.frag baseline ${stage} maxAbs ${b[stage].maxAbs} exceeded ${COMPOSITE_PARITY_TOLERANCE}`,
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
      blurRadius: (r) => r.visionBlur,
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

    const brokenShaderCopiesCaught = pbrCaught === 18 && compCaught === 9 ? 1 : 0;
    assert.equal(brokenShaderCopiesCaught, 1);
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
});
