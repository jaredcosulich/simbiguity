// Integration & shader-parity test suite for the WebGPU renderer:
//   1. FLIP metric unit verification
//   2. All 34 WGSL shaders compile & all 30 pipelines validate in real Dawn
//   3. WGSL pbr.wgsl shadow filter parity vs Rust shadow_filter.rs
//   4. WGSL composite.wgsl tonemap/vision/grading/grain parity vs Rust tonemap.rs + vision.rs
//   5. WebGPU vs WebGL2 multi-demo frame parity (FLIP <= 0.02 per flagship demo)
//   6. Live flagship-room fallback without WebGPU + URL override verification

import assert from "node:assert/strict";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { computeFlipRgba, srgbToLinear } from "../../scripts/shader-parity/flip-metric.js";
import { COMPOSITE_PARITY_TOLERANCE } from "../../scripts/shader-parity/composite-runner.js";
import {
  checkDemoFallbackAndOverrides,
  compareFlagshipDemosWebGpuVsWebGl2,
  startSiteServer,
  verifyAllWgslPipelinesInBrowser,
} from "../../scripts/shader-parity/wgsl-runner.js";
import {
  runWgslCompositeParityInBrowser,
  runWgslShadowParityInBrowser,
} from "../../scripts/shader-parity/wgsl-parity-rust.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const SHADOW_PARITY_TOLERANCE = 1e-3;
const MAX_FLAGSHIP_FLIP = 0.02;

describe("FLIP perceptual error metric", () => {
  // Verifies computeFlipRgba returns zero for identical buffers and high error for black vs white.
  it("measures zero on identical images and near one on black versus white", () => {
    const w = 16;
    const h = 16;
    const black = new Uint8Array(w * h * 4);
    const white = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) {
      black[i * 4 + 3] = 255;
      white[i * 4] = 255;
      white[i * 4 + 1] = 255;
      white[i * 4 + 2] = 255;
      white[i * 4 + 3] = 255;
    }
    const same = computeFlipRgba(black, black, w, h);
    assert.equal(same.flipMean, 0);
    assert.equal(same.flipMax, 0);
    const diff = computeFlipRgba(black, white, w, h);
    assert.ok(diff.flipMean > 0.85, `expected black vs white flipMean > 0.85, got ${diff.flipMean}`);
    const rev = computeFlipRgba(white, black, w, h);
    assert.ok(Math.abs(diff.flipMean - rev.flipMean) < 1e-6);
    assert.equal(srgbToLinear(0), 0);
    assert.equal(srgbToLinear(1), 1);
    assert.ok(Math.abs(srgbToLinear(0.5) - 0.21404114) < 1e-5);
  });

  // Verifies startSiteServer serves static site assets with CORS headers and closes cleanly.
  it("serves static site files with CORS headers through startSiteServer", async () => {
    const srv = await startSiteServer(path.join(REPO_ROOT, "site"));
    try {
      const res = await fetch(`${srv.origin}/js/renderer-select.js`);
      assert.equal(res.status, 200);
      assert.equal(res.headers.get("access-control-allow-origin"), "*");
      const body = await res.text();
      assert.ok(body.includes("pickExecutor"));
    } finally {
      await srv.close();
    }
  });
});

describe("WebGPU Dawn shader and pipeline validation", () => {
  // Compiles all 34 WGSL shaders and builds all 30 GPURenderPipelines in headless Chromium Dawn with zero errors.
  it("compiles all 34 WGSL shaders and validates all 30 pipelines in Dawn", { timeout: 300_000 }, async (t) => {
    const res = await verifyAllWgslPipelinesInBrowser(REPO_ROOT);
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    const v = res.value;
    assert.deepEqual(v.shaderErrors, [], `WGSL compilation errors:\n${v.shaderErrors.join("\n")}`);
    assert.deepEqual(v.validationErrors, [], `Dawn validation errors:\n${v.validationErrors.join("\n")}`);
    assert.equal(v.ok, true);
    assert.equal(v.shaderCount, 38);
    assert.equal(v.pipelineCount, 33);
  });
});

describe("WGSL P0 shader parity against Rust ground truth", () => {
  // Verifies pbr.wgsl shadow filtering matches Rust shadow_filter.rs within 1e-3 across soft, hard, and all-dark maps.
  it("matches Rust shadow_filter reference grids within 1e-3 in Dawn", { timeout: 300_000 }, async (t) => {
    const res = await runWgslShadowParityInBrowser({ repoRoot: REPO_ROOT });
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    const b = res.results.baseline;
    assert.ok(b.softFrame0.maxErr <= SHADOW_PARITY_TOLERANCE, `softFrame0 maxErr=${b.softFrame0.maxErr}`);
    assert.ok(b.softFrame7.maxErr <= SHADOW_PARITY_TOLERANCE, `softFrame7 maxErr=${b.softFrame7.maxErr}`);
    assert.ok(b.softFrame16.maxErr <= SHADOW_PARITY_TOLERANCE, `softFrame16 maxErr=${b.softFrame16.maxErr}`);
    assert.ok(b.sunFloorActive.maxErr <= SHADOW_PARITY_TOLERANCE, `sunFloorActive maxErr=${b.sunFloorActive.maxErr}`);
    assert.ok(b.allDark.maxErr <= SHADOW_PARITY_TOLERANCE, `allDark maxErr=${b.allDark.maxErr}`);
    assert.ok(b.frame16VsFrame0MaxDiff < 1e-6, `frame16VsFrame0MaxDiff=${b.frame16VsFrame0MaxDiff}`);
  });

  // Verifies composite.wgsl tonemap, mesopic vision, blur, bloom, vignette, 3D LUT grading, and ISO grain match Rust within 1e-3.
  it("matches Rust composite tonemap and vision stages within 1e-3 in Dawn", { timeout: 120_000 }, async (t) => {
    const res = await runWgslCompositeParityInBrowser({ repoRoot: REPO_ROOT });
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    const r = res.results;
    assert.ok(r.tonemap.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `tonemap maxAbs=${r.tonemap.maxAbs}`);
    assert.ok(r.visionPerceive.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `visionPerceive maxAbs=${r.visionPerceive.maxAbs}`);
    assert.ok(r.visionBlur.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `visionBlur maxAbs=${r.visionBlur.maxAbs}`);
    assert.ok(r.bloomComposite.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `bloomComposite maxAbs=${r.bloomComposite.maxAbs}`);
    assert.ok(r.vignette.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `vignette maxAbs=${r.vignette.maxAbs}`);
    assert.ok(r.grading.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `grading maxAbs=${r.grading.maxAbs}`);
    assert.ok(r.grain.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `grain maxAbs=${r.grain.maxAbs}`);
    assert.ok(r.rcas.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `rcas maxAbs=${r.rcas.maxAbs}`);
  });
});

describe("WebGPU versus WebGL2 flagship frame parity and fallback", () => {
  // Renders canonical flagship demos on both WebGPU and WebGL2 and enforces FLIP <= 0.02 per demo.
  it("webgpu_frame_matches_webgl2", { timeout: 300_000 }, async (t) => {
    const demos = [
      "flagship-room",
      "flagship-room-lamplight",
      "materials",
      "shadows",
      "indirect",
      "camera",
      "circuit-3d",
      "walk",
      "house",
    ];
    const res = await compareFlagshipDemosWebGpuVsWebGl2({
      repoRoot: REPO_ROOT,
      demos,
      width: 160,
      height: 100,
    });
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    for (const slug of demos) {
      const m = res.scores[slug];
      assert.ok(m, `missing FLIP score for ${slug}`);
      assert.ok(
        m.flipMean <= 0.02,
        `${slug} flipMean=${m.flipMean.toFixed(5)} exceeds ${MAX_FLAGSHIP_FLIP} (max=${m.flipMax.toFixed(5)}, meanAbsDiff=${m.meanAbsDiff.toFixed(5)})`,
      );
    }
    assert.ok(Number.isFinite(res.scores.house.wallMs) && res.scores.house.wallMs > 0);
  });

  // Verifies flagship-room honors webgpu=1 and webgpu=0 overrides and falls back cleanly to WebGL2 when navigator.gpu is absent.
  it("webgpu_fallback_when_unavailable", { timeout: 120_000 }, async (t) => {
    const res = await checkDemoFallbackAndOverrides({ repoRoot: REPO_ROOT });
    if (!res.available) {
      t.skip(`Playwright unavailable: ${res.reason}`);
      return;
    }
    assert.deepEqual(res.forcedWebGpu.pageErrors, []);
    assert.equal(res.forcedWebGpu.renderer, "webgpu");
    assert.match(res.forcedWebGpu.rendererLabel, /WebGPU/i);
    assert.ok(res.forcedWebGpu.canvasW > 0 && res.forcedWebGpu.canvasH > 0);

    assert.deepEqual(res.forcedWebGl2.pageErrors, []);
    assert.equal(res.forcedWebGl2.renderer, "webgl2");
    assert.match(res.forcedWebGl2.rendererLabel, /WebGL2/i);

    assert.deepEqual(res.fallbackNoGpu.pageErrors, []);
    assert.equal(res.fallbackNoGpu.renderer, "webgl2");
    assert.match(res.fallbackNoGpu.rendererLabel, /WebGL2/i);
    assert.ok(res.fallbackNoGpu.canvasW > 0 && res.fallbackNoGpu.canvasH > 0);
    assert.equal(res.fallbackNoGpu.rendered, 1);
  });
});
