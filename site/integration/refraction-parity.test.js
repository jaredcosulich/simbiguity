import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import {
  LIVE_REFRACTION_MAX_MEAN_DIFF,
  buildBrokenTransmissionShader,
  computeMeanPixelDiff,
  loadGlassRefractionPayload,
  renderPresetGlassDemoInPage,
  renderRefractionPassInPage,
  runGlassRefractionParityInBrowser,
} from "../../scripts/shader-parity/refraction-runner.js";
import { isCiOrRequired } from "../../scripts/shader-parity/webgl2-harness.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const TRANSMISSION_FRAG_PATH = path.join(REPO_ROOT, "site/js/shaders/transmission.frag");

describe("refraction-parity runner helpers", () => {
  // Verifies computeMeanPixelDiff computes exact zero error on matching frames, partitions glass vs non-glass pixels for both RGB and RGBA reference strides, and rejects empty or truncated buffers.
  it("computes normalized mean pixel diffs across glass and non-glass masks", () => {
    const live = [100, 150, 200, 255, 50, 50, 50, 255];
    const refRgbaSame = [100, 150, 200, 255, 50, 50, 50, 255];
    const same = computeMeanPixelDiff(live, refRgbaSame, [1, 0], { refStride: 4 });
    assert.equal(same.totalPixels, 2);
    assert.equal(same.glassPixels, 1);
    assert.equal(same.meanAll, 0);
    assert.equal(same.meanGlass, 0);
    assert.equal(same.meanNonGlass, 0);

    // Pixel 0 (glass) differs by 255 on all 3 channels (diff = 1.0); pixel 1 (non-glass) differs by 0.
    const refRgbDiff = [100, 150, 200, 50, 50, 50];
    const liveDiff = [100, 150, 200, 255, 50, 50, 50, 255];
    liveDiff[0] = 0;
    liveDiff[1] = 0;
    liveDiff[2] = 0;
    refRgbDiff[0] = 255;
    refRgbDiff[1] = 255;
    refRgbDiff[2] = 255;
    const part = computeMeanPixelDiff(liveDiff, refRgbDiff, [1, 0], { refStride: 3 });
    assert.equal(part.glassPixels, 1);
    assert.equal(part.meanGlass, 1.0);
    assert.equal(part.meanNonGlass, 0.0);
    assert.equal(part.meanAll, 0.5);

    const noGlass = computeMeanPixelDiff(live, refRgbaSame, [0, 0], { refStride: 4 });
    assert.equal(noGlass.glassPixels, 0);
    assert.equal(noGlass.meanGlass, 0);

    assert.throws(() => computeMeanPixelDiff([], [], []), /at least one pixel/);
    assert.throws(() => computeMeanPixelDiff(live, [0, 0, 0], [1, 0], { refStride: 4 }), /refBuf length/);
  });

  // Verifies buildBrokenTransmissionShader mutates unmodified transmission.frag to zero out transmission and rejects shaders missing the expected anchor.
  it("mutates transmission frag for fault injection and rejects missing anchors", () => {
    const src = fs.readFileSync(TRANSMISSION_FRAG_PATH, "utf8");
    const broken = buildBrokenTransmissionShader(src);
    assert.notEqual(broken, src);
    assert.ok(broken.includes("vec3 transmitted = vec3(0.0);"));
    assert.throws(() => buildBrokenTransmissionShader("// no anchor"), /missing expected transmitted/);
  });

  // Verifies browser-side refraction page helpers reject missing WebGL2 contexts cleanly without throwing opaque null dereferences.
  it("rejects unavailable WebGL2 contexts in browser page helpers", async () => {
    const prevDoc = globalThis.document;
    try {
      globalThis.document = {
        createElement: () => ({ width: 0, height: 0, getContext: () => null }),
      };
      await assert.rejects(
        () =>
          renderRefractionPassInPage({
            origin: "http://127.0.0.1",
            w: 8,
            h: 8,
            meshes: [],
            words: [],
          }),
        /WebGL2 context unavailable/,
      );
      await assert.rejects(
        () =>
          renderPresetGlassDemoInPage({
            origin: "http://127.0.0.1",
            w: 8,
            h: 8,
          }),
        /WebGL2 context unavailable/,
      );
    } finally {
      if (prevDoc === undefined) delete globalThis.document;
      else globalThis.document = prevDoc;
    }
  });

  // Verifies loadGlassRefractionPayload invokes xtask shader-parity-ref glass-refraction and returns meshes, draw commands, and reference RGBA pixels.
  it("loads glass-refraction payload from Rust xtask", () => {
    const payload = loadGlassRefractionPayload(REPO_ROOT, {
      width: 16,
      height: 12,
      samples: 2,
    });
    assert.equal(payload.target, "glass-refraction");
    assert.equal(payload.width, 16);
    assert.equal(payload.height, 12);
    assert.equal(payload.samples, 2);
    assert.ok(Array.isArray(payload.meshes) && payload.meshes.length >= 2);
    assert.ok(Array.isArray(payload.words) && payload.words.length > 16);
    assert.equal(payload.refRgba.length, 16 * 12 * 4);
  });
});

describe("live screen-space refraction vs PhotoRenderer parity", () => {
  // Pins 0 +/- 5% mean pixel difference between live WebGL2 transmission.frag and PhotoRenderer on the glass-of-water test view, verifies a fault-injected transmission.frag fails the threshold, and confirms the live Materials PRESET_GLASS demo transmits bright light with non-black lower glass.
  it("live_refraction_matches_reference", async (t) => {
    const run = await runGlassRefractionParityInBrowser({
      repoRoot: REPO_ROOT,
      width: 96,
      height: 72,
      samples: 32,
      requireBrowser: isCiOrRequired(),
    });
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip live_refraction_matches_reference");
      t.skip(run.reason);
      return;
    }

    const { baseline, broken, demoCheck } = run.value;
    assert.ok(
      baseline.glassPixels > 200,
      `expected substantial glass silhouette pixels, got ${baseline.glassPixels}`,
    );
    assert.ok(
      baseline.meanAll <= LIVE_REFRACTION_MAX_MEAN_DIFF,
      `live WebGL2 vs PhotoRenderer full-frame mean diff ${(baseline.meanAll * 100).toFixed(2)}% exceeded 5%`,
    );
    assert.ok(
      baseline.meanGlass <= LIVE_REFRACTION_MAX_MEAN_DIFF,
      `live WebGL2 vs PhotoRenderer glass-pixel mean diff ${(baseline.meanGlass * 100).toFixed(2)}% exceeded 5%`,
    );

    // Fault-injection control: zeroing transmitted light in transmission.frag must exceed 5%.
    assert.ok(
      broken.meanAll > LIVE_REFRACTION_MAX_MEAN_DIFF,
      `broken transmission.frag full-frame diff ${(broken.meanAll * 100).toFixed(2)}% should exceed 5%`,
    );
    assert.ok(
      broken.meanGlass > LIVE_REFRACTION_MAX_MEAN_DIFF,
      `broken transmission.frag glass-pixel diff ${(broken.meanGlass * 100).toFixed(2)}% should exceed 5%`,
    );

    // Live Materials PRESET_GLASS regression guards:
    // 1. cat_glass("water", ...) must transmit bright light (not dark opaque catalog albedo).
    // 2. Lifting the cylinder 0.5 mm clear of y = 0 keeps lower glass non-black in PhotoRenderer.
    const luma = ([r, g, b]) => 0.2126 * r + 0.7152 * g + 0.0722 * b;
    assert.ok(
      luma(demoCheck.centerLive) > 120,
      `PRESET_GLASS live water centre too dark (${JSON.stringify(demoCheck.centerLive)}); cat_glass color regression?`,
    );
    assert.ok(
      luma(demoCheck.centerRef) > 120,
      `PRESET_GLASS reference water centre too dark (${JSON.stringify(demoCheck.centerRef)})`,
    );
    assert.ok(
      luma(demoCheck.lowerRef) > 40,
      `PRESET_GLASS reference lower glass clipped to black (${JSON.stringify(demoCheck.lowerRef)}); tabletop clearance regression?`,
    );
  });
});
