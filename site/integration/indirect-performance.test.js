// Integration and acceptance tests for the Indirect Light 60 fps adoption of
// the shared quality governor, graceful chandelier GI invalidation, red-wall
// ceiling colour bleed preservation, and WebGPU realism floor.

import assert from "node:assert/strict";
import path from "node:path";
import { before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";
import { regionMeanRgb, verifyWebGpuGiBatch } from "../../scripts/realism/restir-gi-verify.js";
import { loadPlaywright } from "../../scripts/shader-parity/webgl2-harness.js";
import { startSiteServer } from "../../scripts/shader-parity/wgsl-runner.js";
import { WEBGPU_HEADLESS_ARGS } from "../../scripts/webgpu-prototype/webgpu-harness.js";
import { requireHardwareAdapter } from "./hardware-adapter.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

async function sampleIndirectCanvasLuminance(page, label) {
  const box = await page.locator("#view").boundingBox();
  const png = await page.screenshot({
    type: "png",
    clip: box
      ? {
          x: Math.max(0, Math.floor(box.x)),
          y: Math.max(0, Math.floor(box.y)),
          width: Math.max(1, Math.floor(box.width)),
          height: Math.max(1, Math.floor(box.height)),
        }
      : undefined,
    timeout: 60_000,
  });
  const dataUrl = `data:image/png;base64,${png.toString("base64")}`;
  const meanLuminance = await page.evaluate(async (url) => {
    const res = await fetch(url);
    const blob = await res.blob();
    const bmp = await createImageBitmap(blob);
    const c = document.createElement("canvas");
    c.width = bmp.width;
    c.height = bmp.height;
    const ctx = c.getContext("2d");
    ctx.drawImage(bmp, 0, 0);
    bmp.close();
    const data = ctx.getImageData(0, 0, c.width, c.height).data;
    let sum = 0;
    const px = c.width * c.height;
    for (let i = 0; i < data.length; i += 4) {
      sum += (0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2]) / 255;
    }
    return px > 0 ? sum / px : 0;
  }, dataUrl);
  return { label, meanLuminance };
}

function percentile(values, p) {
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const idx = Math.min(sorted.length - 1, Math.floor((p / 100) * (sorted.length - 1)));
  return sorted[idx];
}

let cachedIndirectBrowserRun = null;

function runIndirectBrowserSuite() {
  if (cachedIndirectBrowserRun) return cachedIndirectBrowserRun;
  cachedIndirectBrowserRun = (async () => {
    const pw = loadPlaywright(REPO_ROOT);
    if (!pw?.chromium) return { available: false, reason: "Playwright not installed" };
    return withChromiumLock("shared", async () => {
      const srv = await startSiteServer(path.join(REPO_ROOT, "site"));
      const browser = await pw.chromium.launch({
        headless: true,
        args: [...WEBGPU_HEADLESS_ARGS],
      });
      const consoleErrors = [];
      const pageErrors = [];
      try {
        const page = await browser.newPage({
          viewport: { width: 960, height: 600 },
          deviceScaleFactor: 1,
        });
        page.on("pageerror", (err) => pageErrors.push(String(err)));
        page.on("console", (msg) => {
          if (msg.type() === "error" || /Destroyed texture|uncaptured|WebGPU validation/i.test(msg.text())) {
            consoleErrors.push(msg.text());
          }
        });

        await page.goto(`${srv.origin}/demos/indirect/?webgpu=1`, {
          waitUntil: "domcontentloaded",
          timeout: 90_000,
        });
        await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
          timeout: 90_000,
        });

        // Collect live frame intervals via rAF on the default foyer view
        // (24 frames on hardware GPUs for a real p95, 3 frames on software fallback).
        const intervals = await page.evaluate(
          () =>
            new Promise((resolve) => {
              const exec = window.__simbiguityLastExecutor;
              const isSoftware = Boolean(
                exec?.adapterInfo?.isFallbackAdapter || document.body?.dataset?.renderer !== "webgpu",
              );
              const target = isSoftware ? 4 : 25;
              const deltas = [];
              let prev = performance.now();
              const start = prev;
              const deadline = start + (isSoftware ? 15_000 : 3_000);
              function step(ts) {
                deltas.push(ts - prev);
                prev = ts;
                if (deltas.length >= target || (deltas.length >= 3 && ts >= deadline)) {
                  resolve(deltas.slice(1));
                  return;
                }
                requestAnimationFrame(step);
              }
              requestAnimationFrame(step);
            }),
        );

        const litSamples = [];
        litSamples.push(await sampleIndirectCanvasLuminance(page, "lit-default"));

        // Orbit drag in the foyer.
        const box = await page.locator("#view").boundingBox();
        const cx = (box?.x ?? 100) + (box?.width ?? 400) * 0.5;
        const cy = (box?.y ?? 100) + (box?.height ?? 250) * 0.5;
        await page.mouse.move(cx, cy);
        await page.mouse.down();
        for (let i = 1; i <= 4; i++) {
          await page.mouse.move(cx + i * 20, cy - i * 4);
          await page.waitForTimeout(35);
        }
        await page.mouse.up();
        litSamples.push(await sampleIndirectCanvasLuminance(page, "after-orbit"));

        // Switch chandelier off from the same camera angle and verify smooth bounce-light fade without dark flash or errors.
        const beforeOff = await page.evaluate(() => {
          const text = document.getElementById("r-ceiling")?.textContent?.trim() ?? "";
          const m = text.match(/([\d.]+)\s*lx/);
          return { ceilingLux: m ? Number(m[1]) : null };
        });
        await page.click('[data-light="off"]');
        await page.waitForTimeout(150);
        const midFadeSample = await sampleIndirectCanvasLuminance(page, "chandelier-mid-fade");
        await page.waitForFunction(
          (startLux) => {
            const light = document.getElementById("r-light")?.textContent ?? "";
            const ceil = document.getElementById("r-ceiling")?.textContent ?? "";
            const m = ceil.match(/([\d.]+)\s*lx/);
            const lux = m ? Number(m[1]) : null;
            return light.startsWith("Off") && (startLux === null || (lux !== null && lux < startLux * 0.6));
          },
          beforeOff.ceilingLux,
          { timeout: 30_000 },
        );
        const afterOff = await page.evaluate(() => {
          const text = document.getElementById("r-ceiling")?.textContent?.trim() ?? "";
          const m = text.match(/([\d.]+)\s*lx/);
          return {
            ceilingLux: m ? Number(m[1]) : null,
            lightText: document.getElementById("r-light")?.textContent?.trim() ?? "",
          };
        });
        const offSample = await sampleIndirectCanvasLuminance(page, "chandelier-off");

        // Switch chandelier back on and verify lit frame returns.
        await page.click('[data-light="on"]');
        await page.waitForFunction(
          () => (document.getElementById("r-light")?.textContent ?? "").startsWith("On"),
          null,
          { timeout: 15_000 },
        );
        litSamples.push(await sampleIndirectCanvasLuminance(page, "chandelier-back-on"));

        // Viewport resize under live render.
        await page.setViewportSize({ width: 820, height: 520 });
        await page.waitForTimeout(200);
        litSamples.push(await sampleIndirectCanvasLuminance(page, "after-resize"));

        const telemetry = await page.evaluate(() => {
          const exec = window.__simbiguityLastExecutor;
          return {
            renderer: document.body?.dataset?.renderer ?? "unknown",
            qualityRung: document.body?.dataset?.qualityRung ?? "",
            gpuErrors: Number(document.body?.dataset?.gpuErrors ?? "0"),
            gpuErrorsText: document.getElementById("r-gpu-errors")?.textContent?.trim() ?? "",
            qualityText: document.getElementById("r-quality")?.textContent?.trim() ?? "",
            frameText: document.getElementById("r-frame")?.textContent?.trim() ?? "",
            ceilingTint: Number(document.body?.dataset?.ceilingTint ?? "0"),
            isFallbackAdapter: Boolean(
              exec?.adapterInfo?.isFallbackAdapter || document.body?.dataset?.renderer !== "webgpu",
            ),
          };
        });

        return {
          available: true,
          intervals,
          p95Ms: percentile(intervals, 95),
          litSamples,
          beforeOff,
          afterOff,
          midFadeSample,
          offSample,
          telemetry,
          consoleErrors,
          pageErrors,
        };
      } finally {
        await browser.close();
        await srv.close();
      }
    });
  })();
  return cachedIndirectBrowserRun;
}

describe("Indirect Light live frame pacing and GPU validation acceptance", () => {
  // Verifies target indirect_frame_ms_p95: live default foyer measures frame intervals, populates readouts, and fades smoothly on chandelier switch.
  it("indirect_frame_ms_p95", { timeout: 360_000 }, async (t) => {
    const res = await runIndirectBrowserSuite();
    if (!res.available) {
      t.skip(`Headless browser unavailable: ${res.reason}`);
      return;
    }
    assert.deepEqual(res.pageErrors, []);
    assert.ok(res.intervals.length >= 2, `expected live rAF interval samples, got ${res.intervals.length}`);
    assert.ok(res.p95Ms !== null && res.p95Ms > 0, `expected positive p95 frame time, got ${res.p95Ms}`);
    assert.ok(res.telemetry.qualityText.length > 0, "expected populated quality rung readout");
    assert.ok(res.telemetry.ceilingTint > 1.0, `expected red-wall ceiling tint > 1.0, got ${res.telemetry.ceilingTint}`);
    assert.ok(
      res.beforeOff.ceilingLux !== null && res.afterOff.ceilingLux !== null,
      `expected numeric ceiling lux readouts before/after switch, got ${JSON.stringify(res.beforeOff)} -> ${JSON.stringify(res.afterOff)}`,
    );
    assert.ok(
      res.afterOff.ceilingLux < res.beforeOff.ceilingLux * 0.6,
      `chandelier-off ceiling bounce ${res.afterOff.ceilingLux} lx should fade well below lit ${res.beforeOff.ceilingLux} lx`,
    );
    assert.ok(
      res.midFadeSample.meanLuminance >= 0.05,
      `mid-fade frame flashed black (${res.midFadeSample.meanLuminance.toFixed(3)}) after chandelier toggle`,
    );
  });

  // Verifies hardware budget for indirect_frame_ms_p95: live default foyer p95 stays <= 16.7 ms on a hardware WebGPU adapter and skips on software fallback.
  it("indirect_frame_ms_p95_hardware_budget", { timeout: 360_000 }, async (t) => {
    const res = await runIndirectBrowserSuite();
    if (!res.available) {
      t.skip(`Headless browser unavailable: ${res.reason}`);
      return;
    }
    if (!requireHardwareAdapter(t, res.telemetry.isFallbackAdapter)) return;
    assert.ok(
      res.p95Ms <= 16.7,
      `hardware indirect default view p95 ${res.p95Ms.toFixed(2)} ms exceeded 16.7 ms 60 fps target`,
    );
  });

  // Verifies target indirect_gpu_validation_errors: zero GPU validation or uncaptured errors and zero black lit frames across orbit, chandelier toggle, and resize.
  it("indirect_gpu_validation_errors", { timeout: 360_000 }, async (t) => {
    const res = await runIndirectBrowserSuite();
    if (!res.available) {
      t.skip(`Headless browser unavailable: ${res.reason}`);
      return;
    }
    assert.equal(res.telemetry.gpuErrors, 0, `expected 0 GPU errors, got ${res.telemetry.gpuErrors}`);
    assert.equal(res.telemetry.gpuErrorsText, "0");
    assert.deepEqual(res.pageErrors, []);
    assert.deepEqual(res.consoleErrors, []);
    const blackLit = res.litSamples.filter((s) => s.meanLuminance < 0.05);
    assert.equal(
      blackLit.length,
      0,
      `detected black lit frames (<5% mean luminance): ${JSON.stringify(blackLit)}`,
    );
  });
});

describe("Indirect Light red-wall colour bleed and realism acceptance", () => {
  let batch = null;

  before(async () => {
    batch = await verifyWebGpuGiBatch({
      repoRoot: REPO_ROOT,
      jobs: [
        {
          key: "foyer-half",
          scene: "foyer",
          width: 64,
          height: 40,
          giFrames: 64,
          refSamples: 256,
          flatTextures: false,
          giScale: 0.5,
        },
      ],
      timeoutMs: 600_000,
    });
  }, { timeout: 660_000 });

  // Verifies target indirect_ceiling_colour_bleed_ratio: ceiling red/green tint under half-res WebGPU ReSTIR GI stays >= 0.9 of the path-traced reference.
  it("indirect_ceiling_colour_bleed_ratio", (t) => {
    assert.ok(batch, "WebGPU foyer batch must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    const r = batch.byScene["foyer-half"];
    assert.equal(r.giScale, 0.5);
    const liveCeil = regionMeanRgb(r.frameNRgba, r.width, r.height, 0.15, 0.02, 0.85, 0.28);
    const refCeil = regionMeanRgb(r.refRgba, r.width, r.height, 0.15, 0.02, 0.85, 0.28);
    assert.ok(refCeil.g > 1e-4 && liveCeil.g > 1e-4, "ceiling crop must receive measurable bounce light");
    const refRg = refCeil.r / refCeil.g;
    const liveRg = liveCeil.r / liveCeil.g;
    const ratio = liveRg / refRg;
    assert.ok(refRg > 1.05, `reference foyer ceiling should be tinted red (R/G=${refRg.toFixed(3)})`);
    assert.ok(
      ratio >= 0.9,
      `indirect ceiling colour-bleed ratio ${ratio.toFixed(3)} (live R/G=${liveRg.toFixed(3)}, ref R/G=${refRg.toFixed(3)}) fell below 0.9 target`,
    );
  });

  // Verifies target indirect_realism_flip: default half-res WebGPU ReSTIR GI foyer stays within FLIP <= 0.09 of pathtrace.wgsl.
  it("indirect_realism_flip", (t) => {
    assert.ok(batch, "WebGPU foyer batch must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    const r = batch.byScene["foyer-half"];
    assert.equal(r.giScale, 0.5);
    assert.ok(
      r.frameNVsRef.flipMean <= 0.09,
      `foyer half-res WebGPU ReSTIR GI FLIP=${r.frameNVsRef.flipMean.toFixed(4)} exceeded 0.09 floor`,
    );
  });
});
