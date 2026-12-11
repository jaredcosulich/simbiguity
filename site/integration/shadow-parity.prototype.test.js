import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";

import {
  FAR,
  JITTER_PERIOD,
  MAX_FILTER_TEXELS,
  MIN_FILTER_TEXELS,
  PCF_TAPS,
  POISSON_DISK_12,
  compareBilinear,
  compareTexel,
  filterLitFraction,
  filterRadiusTexels,
  measureInteriorParity,
  shadowRotationAngle,
  tiltedEdgeMap,
} from "../../scripts/shader-parity/reference.js";
import {
  SHADER_MUTATIONS,
  buildParityVariants,
  mutateAverageDepth,
  mutateBrokenFloor,
  mutateFlippedRotation,
  mutateFrozenFrame,
  mutateNearest,
  mutateShiftedPoissonTap,
} from "../../scripts/shader-parity/mutations.js";
import {
  buildShadowMaps,
  buildShadowSceneGeometry,
  launchAndRenderShadowVariants,
  loadPlaywright,
  renderShadowVariantsInPage,
} from "../../scripts/shader-parity/webgl2-runner.js";
import {
  runShadowParityInBrowser,
  summarizeVariantParity,
} from "../../scripts/shader-parity/shadow-filter.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const PBR_FRAG_PATH = path.join(REPO_ROOT, "site/js/shaders/pbr.frag");
const REPORT_PATH = path.join(REPO_ROOT, "docs/shader-parity-report.md");
const FOLLOWUP_PLAN_PATH = path.join(
  REPO_ROOT,
  ".codeyam/plans/add-headless-webgl2-shader-parity-test-for-the-shadow-filter.md",
);
const PARITY_TOLERANCE = 1e-3;

/** Builds synthetic GPU readback arrays from `filterLitFraction` with an optional scale factor. */
function buildSyntheticReadback(map, size, radiusTexels, frame, bilinear = true, scale = 1.0) {
  const out = new Array(size * size).fill(0);
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      const uv = [(px + 0.5) / size, (py + 0.5) / size];
      const angle = shadowRotationAngle(px + 0.5, py + 0.5, frame);
      out[py * size + px] =
        scale * filterLitFraction(map, size, uv, radiusTexels, angle, 2.0, bilinear);
    }
  }
  return out;
}

describe("shader-parity reference helpers", () => {
  // Clamps penumbra radius to the bilinear or nearest floor and caps at MAX_FILTER_TEXELS.
  it("clamps filter radius to floor and ceiling", () => {
    assert.equal(filterRadiusTexels(0.0, true), MIN_FILTER_TEXELS);
    assert.equal(filterRadiusTexels(-3.5, true), MIN_FILTER_TEXELS);
    assert.equal(filterRadiusTexels(0.8, true), MIN_FILTER_TEXELS);
    assert.equal(filterRadiusTexels(0.5, false), 1.0);
    assert.equal(filterRadiusTexels(4.25, true), 4.25);
    assert.equal(filterRadiusTexels(100.0, true), MAX_FILTER_TEXELS);
  });

  // Rotates the PCF disc deterministically per pixel and frame, stays in zero to tau, and wraps at JITTER_PERIOD.
  it("computes bounded periodic shadow rotation angles", () => {
    const a0 = shadowRotationAngle(120.5, 84.5, 0);
    const a1 = shadowRotationAngle(120.5, 84.5, 1);
    const aWrap = shadowRotationAngle(120.5, 84.5, JITTER_PERIOD);
    const aNeg = shadowRotationAngle(120.5, 84.5, -JITTER_PERIOD);
    const neighbor = shadowRotationAngle(121.5, 84.5, 0);
    assert.ok(a0 >= 0 && a0 < 2 * Math.PI);
    assert.ok(a1 >= 0 && a1 < 2 * Math.PI);
    assert.ok(Math.abs(a0 - a1) > 1e-3);
    assert.ok(Math.abs(a0 - neighbor) > 1e-3);
    assert.ok(Math.abs(a0 - aWrap) < 1e-12);
    assert.ok(Math.abs(a0 - aNeg) < 1e-12);
  });

  // Compares single texels with coordinate clamping and strict less-than shadow classification.
  it("clamps coordinates and classifies single shadow texels", () => {
    const map = new Float32Array([1.0, FAR, 2.0, 1.5]);
    assert.equal(compareTexel(map, 2, -5, -5, 2.0), 0.0);
    assert.equal(compareTexel(map, 2, 5, 0, 2.0), 1.0);
    assert.equal(compareTexel(map, 2, 0, 1, 2.0), 1.0);
    assert.equal(compareTexel(map, 2, 1, 1, 2.0), 0.0);
  });

  // Blends four 0 or 1 comparisons bilinearly rather than averaging raw depths and handles empty or out-of-bounds inputs.
  it("blends bilinear comparisons instead of raw depths", () => {
    const map = new Float32Array([1.0, FAR, 1.0, FAR]);
    assert.ok(Math.abs(compareBilinear(map, 2, [0.5, 0.5], 2.0) - 0.5) < 1e-12);
    assert.ok(Math.abs(compareBilinear(map, 2, [0.25, 0.5], 2.0) - 0.0) < 1e-12);
    assert.ok(Math.abs(compareBilinear(map, 2, [0.75, 0.5], 2.0) - 1.0) < 1e-12);
    assert.equal(compareBilinear(new Float32Array(0), 0, [0.5, 0.5], 2.0), 1.0);
    assert.equal(compareBilinear(map, 2, [-0.1, 0.5], 2.0), 1.0);
    assert.equal(compareBilinear(map, 2, [0.5, 1.1], 2.0), 1.0);
  });

  // Evaluates the 12-tap Poisson PCF filter smoothly across tilted edges and matches nearest far from edges.
  it("filters uniform and tilted edge shadow maps accurately", () => {
    assert.equal(POISSON_DISK_12.length, PCF_TAPS);
    assert.equal(filterLitFraction(new Float32Array(0), 0, [0.5, 0.5], 5.0, 0.0, 2.0, true), 1.0);

    const litMap = new Float32Array(16 * 16).fill(FAR);
    const darkMap = new Float32Array(16 * 16).fill(0.5);
    assert.equal(filterLitFraction(litMap, 16, [0.5, 0.5], 3.0, 0.7, 2.0, true), 1.0);
    assert.equal(filterLitFraction(darkMap, 16, [0.5, 0.5], 3.0, 0.7, 2.0, true), 0.0);
    assert.equal(filterLitFraction(darkMap, 16, [0.5, 0.5], 3.0, 0.7, 2.0, false), 0.0);

    const edge = tiltedEdgeMap(64, (30 * Math.PI) / 180);
    const midBilinear = filterLitFraction(edge, 64, [0.5, 0.5], 5.0, 0.0, 2.0, true);
    assert.ok(midBilinear > 0.35 && midBilinear < 0.65);
  });

  // Builds symmetric tilted-edge shadow maps with blocker depth 1.0 on one half and FAR on the other.
  it("builds tilted edge shadow maps and handles empty sizes", () => {
    assert.equal(tiltedEdgeMap(0, 0).length, 0);
    const map = tiltedEdgeMap(16, (30 * Math.PI) / 180);
    assert.equal(map.length, 256);
    const shadowed = map.filter((v) => v === 1.0).length;
    const lit = map.filter((v) => v === Math.fround(FAR)).length;
    assert.equal(shadowed + lit, 256);
    assert.equal(shadowed, 128);
  });

  // Measures exact zero error on matching readbacks, flags mismatched nearest readbacks, and rejects zero unshadowed pixels.
  it("measures interior parity and rejects invalid unshadowed denominators", () => {
    const size = 24;
    const edge = tiltedEdgeMap(size, (30 * Math.PI) / 180);
    const unlit = new Array(size * size).fill(2.5);
    const matching = buildSyntheticReadback(edge, size, 5.0, 0, true, 2.5);
    const nearest = buildSyntheticReadback(edge, size, 5.0, 0, false, 2.5);

    const ok = measureInteriorParity(matching, unlit, { map: edge, size, radiusTexels: 5.0, frame: 0, margin: 4 });
    assert.equal(ok.count, 16 * 16);
    assert.ok(ok.maxErr < 1e-12);
    assert.ok(ok.meanErr < 1e-12);

    const broken = measureInteriorParity(nearest, unlit, { map: edge, size, radiusTexels: 5.0, frame: 0, margin: 4 });
    assert.ok(broken.maxErr > 0.03, `expected nearest mismatch > 0.03, got ${broken.maxErr}`);

    const skipped = measureInteriorParity(matching, unlit, {
      map: edge,
      size,
      radiusTexels: 5.0,
      frame: 0,
      margin: 4,
      skipGpuOne: true,
    });
    assert.ok(skipped.count < ok.count);

    const empty = measureInteriorParity(matching, unlit, { map: edge, size: 8, radiusTexels: 5.0, frame: 0, margin: 4 });
    assert.deepEqual(empty, { maxErr: 0, meanErr: 0, count: 0 });

    const zeroDenom = unlit.slice();
    zeroDenom[4 * size + 4] = 0;
    assert.throws(
      () => measureInteriorParity(matching, zeroDenom, { map: edge, size, radiusTexels: 5.0, frame: 0, margin: 4 }),
      RangeError,
    );
  });
});

describe("shader-parity mutations and runner helpers", () => {
  // Applies every in-memory mutation cleanly to unmodified pbr.frag and throws when targets are missing.
  it("mutates pbr frag in memory and rejects missing anchors", () => {
    const src = fs.readFileSync(PBR_FRAG_PATH, "utf8");
    const mutatedNearest = mutateNearest(src);
    assert.notEqual(mutatedNearest, src);
    assert.ok(mutatedNearest.includes("ivec2 tc = clamp"));

    const mutatedAvg = mutateAverageDepth(src);
    assert.ok(mutatedAvg.includes("mix(mix(d00, d10, f.x), mix(d01, d11, f.x), f.y) < refDist"));

    const mutatedFloor = mutateBrokenFloor(src);
    assert.ok(mutatedFloor.includes("const float MIN_FILTER_TEXELS = 0.5;"));

    const mutatedRot = mutateFlippedRotation(src);
    assert.ok(mutatedRot.includes("mat2(cos(ang), -sin(ang), sin(ang), cos(ang))"));

    const mutatedFrame = mutateFrozenFrame(src);
    assert.ok(!mutatedFrame.includes("mod(u_shadowFrame, 16.0)"));

    const mutatedTap = mutateShiftedPoissonTap(src);
    assert.ok(mutatedTap.includes("vec2( 0.800000,  0.500000)"));

    for (const mutator of Object.values(SHADER_MUTATIONS)) {
      assert.throws(() => mutator("// empty shader without anchors"), Error);
    }
  });

  // Builds baseline plus requested mutation variants and rejects unknown mutation names.
  it("builds parity variant maps and validates mutation names", () => {
    const src = fs.readFileSync(PBR_FRAG_PATH, "utf8");
    const variants = buildParityVariants(src);
    assert.equal(variants.baseline, src);
    assert.deepEqual(Object.keys(variants), ["baseline", ...Object.keys(SHADER_MUTATIONS)]);
    assert.throws(() => buildParityVariants(src, ["nonexistent"]), RangeError);
  });

  // Builds the flat XZ receiver plane geometry, orthographic projection, and shadow test maps and rejects invalid sizes.
  it("builds scene geometry and shadow maps cleanly", () => {
    const geo = buildShadowSceneGeometry(64);
    assert.equal(geo.verts.length, 6 * 12);
    assert.equal(geo.orthoMat.length, 16);
    assert.equal(geo.identity.length, 16);
    assert.equal(geo.yPlane, -4.0);
    assert.equal(geo.refDist, 2.0);
    assert.throws(() => buildShadowSceneGeometry(0), RangeError);
    assert.throws(() => buildShadowSceneGeometry(12.5), RangeError);

    const maps = buildShadowMaps(32, 30);
    assert.equal(maps.edgeMap.length, 32 * 32);
    assert.equal(maps.allLitMap[0], Math.fround(FAR));
    assert.equal(maps.allDarkMap[0], 1.0);
    assert.throws(() => buildShadowMaps(-4, 30), RangeError);
  });

  // Summarizes multi-variant readbacks into soft, sun-floor, and all-dark parity metrics.
  it("summarizes variant parity readbacks across all shadow passes", () => {
    const mapSize = 24;
    const { edgeMap, allDarkMap } = buildShadowMaps(mapSize, 30);
    const unlit = new Array(mapSize * mapSize).fill(1.0);
    const rendered = {
      baseline: {
        unlit,
        soft0: buildSyntheticReadback(edgeMap, mapSize, 5.0, 0, true),
        soft7: buildSyntheticReadback(edgeMap, mapSize, 5.0, 7, true),
        sunHard: buildSyntheticReadback(edgeMap, mapSize, 0.00465 * 1.5, 0, true),
        allDark: new Array(mapSize * mapSize).fill(0.0),
      },
      nearest: {
        unlit,
        soft0: buildSyntheticReadback(edgeMap, mapSize, 5.0, 0, false),
        soft7: buildSyntheticReadback(edgeMap, mapSize, 5.0, 7, false),
        sunHard: buildSyntheticReadback(edgeMap, mapSize, 0.00465 * 1.5, 0, false),
        allDark: new Array(mapSize * mapSize).fill(0.0),
      },
    };
    const summary = summarizeVariantParity(rendered, { edgeMap, allDarkMap, mapSize, margin: 6 });
    assert.ok(summary.baseline.softFrame0.maxErr < 1e-12);
    assert.ok(summary.baseline.softFrame7.maxErr < 1e-12);
    assert.ok(summary.baseline.sunFloorActive.maxErr < 1e-12);
    assert.equal(summary.baseline.allDark.maxErr, 0.0);
    assert.ok(summary.nearest.softFrame0.maxErr > 0.03);
    assert.ok(summary.nearest.softFrame7.maxErr > 0.03);
  });

  // Verifies renderShadowVariantsInPage rejects missing WebGL2 context and missing float render target extensions cleanly.
  it("rejects unavailable webgl2 context or float extension in page renderer", () => {
    const prevDoc = globalThis.document;
    try {
      globalThis.document = {
        createElement: () => ({ width: 0, height: 0, getContext: () => null }),
      };
      assert.throws(
        () => renderShadowVariantsInPage({ size: 8, shaderVariants: {} }),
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
        () => renderShadowVariantsInPage({ size: 8, shaderVariants: {} }),
        /EXT_color_buffer_float unavailable/,
      );
    } finally {
      if (prevDoc === undefined) delete globalThis.document;
      else globalThis.document = prevDoc;
    }
  });

  // Verifies launchAndRenderShadowVariants launches SwiftShader cleanly and returns empty rendered output for zero variants.
  it("launches headless webgl2 runner and returns maps for empty variants", async (t) => {
    if (!loadPlaywright(REPO_ROOT)) {
      t.skip("Playwright not installed in this environment");
      return;
    }
    const meshVertSrc = fs.readFileSync(path.join(REPO_ROOT, "site/js/shaders/mesh.vert"), "utf8");
    const run = await launchAndRenderShadowVariants({
      repoRoot: REPO_ROOT,
      meshVertSrc,
      variants: {},
      mapSize: 16,
      edgeAngleDeg: 30,
    });
    assert.equal(run.available, true);
    assert.deepEqual(run.rendered, {});
    assert.equal(run.maps.edgeMap.length, 16 * 16);
  });
});

describe("shader parity investigation acceptance values", () => {
  // Verifies the empirical investigation report, queued follow-up plan, and zero modifications to shaders or Rust crates.
  it("report_written", () => {
    assert.ok(fs.existsSync(REPORT_PATH), "docs/shader-parity-report.md must exist");
    const report = fs.readFileSync(REPORT_PATH, "utf8");
    const requiredReportMarkers = [
      "1.50 × 10⁻⁴",
      "2.19 × 10⁻⁴",
      "5.87 × 10⁻⁵",
      "`1e-3`",
      "`broken_nearest`",
      "`broken_avg_depth`",
      "`broken_floor_05`",
      "`broken_rot_sign`",
      "`broken_frozen_frame`",
      "`broken_poisson_tap`",
      "## 3. Alternatives and cost comparison",
      "## 4. Does the same parity gap exist elsewhere?",
      "site/js/shaders/composite.frag",
    ];
    for (const marker of requiredReportMarkers) {
      assert.ok(report.includes(marker), `report missing required marker: ${marker}`);
    }

    assert.ok(fs.existsSync(FOLLOWUP_PLAN_PATH), "queued follow-up plan must exist");
    const plan = fs.readFileSync(FOLLOWUP_PLAN_PATH, "utf8");
    assert.ok(plan.includes("## Acceptance Values"), "follow-up plan must define Acceptance Values");
    assert.ok(plan.includes("shadow_filter_soft_parity"), "follow-up plan must name soft parity acceptance value");

    const diff = execFileSync(
      "git",
      ["diff", "--name-only", "HEAD", "--", "site/js/shaders", "crates"],
      { cwd: REPO_ROOT, encoding: "utf8" },
    ).trim();
    assert.equal(diff, "", "investigation must not modify site/js/shaders/ or crates/");

    const reportWritten =
      fs.existsSync(REPORT_PATH) &&
      fs.existsSync(FOLLOWUP_PLAN_PATH) &&
      requiredReportMarkers.every((m) => report.includes(m)) &&
      diff === ""
        ? 1
        : 0;
    assert.equal(reportWritten, 1, "report_written acceptance value must equal 1");
  });

  // Runs unmodified pbr.frag and all six deliberately broken shader variants on headless SwiftShader WebGL2 and confirms every broken filter fails parity.
  it("broken_shader_detected", async (t) => {
    const pw = loadPlaywright(REPO_ROOT);
    if (!pw) {
      t.skip("Playwright not installed in this environment");
      return;
    }

    const baseFrag = fs.readFileSync(PBR_FRAG_PATH, "utf8");
    const variants = buildParityVariants(baseFrag);
    const run = await runShadowParityInBrowser({
      repoRoot: REPO_ROOT,
      variants,
      mapSize: 64,
      edgeAngleDeg: 30,
    });
    assert.equal(run.available, true);

    const { baseline } = run.results;
    assert.ok(
      baseline.softFrame0.maxErr <= PARITY_TOLERANCE,
      `baseline softFrame0 ${baseline.softFrame0.maxErr} exceeded ${PARITY_TOLERANCE}`,
    );
    assert.ok(
      baseline.softFrame7.maxErr <= PARITY_TOLERANCE,
      `baseline softFrame7 ${baseline.softFrame7.maxErr} exceeded ${PARITY_TOLERANCE}`,
    );
    assert.ok(
      baseline.sunFloorActive.maxErr <= PARITY_TOLERANCE,
      `baseline sunFloorActive ${baseline.sunFloorActive.maxErr} exceeded ${PARITY_TOLERANCE}`,
    );
    assert.ok(
      baseline.allDark.maxErr <= 1e-5,
      `baseline allDark ${baseline.allDark.maxErr} exceeded 1e-5`,
    );

    const mutationNames = Object.keys(SHADER_MUTATIONS);
    let detected = 0;
    for (const name of mutationNames) {
      const m = run.results[name];
      const worst = Math.max(m.softFrame0.maxErr, m.softFrame7.maxErr, m.sunFloorActive.maxErr);
      assert.ok(
        worst > PARITY_TOLERANCE,
        `broken variant ${name} was not detected: worst error ${worst} <= ${PARITY_TOLERANCE}`,
      );
      if (worst > PARITY_TOLERANCE) detected++;
    }
    const brokenShaderDetected = detected === mutationNames.length ? 1 : 0;
    assert.equal(brokenShaderDetected, 1, "broken_shader_detected acceptance value must equal 1");
  });
});
