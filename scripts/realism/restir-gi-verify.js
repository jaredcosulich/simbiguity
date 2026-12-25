// restir-gi-verify.js — Headless Chromium Dawn verification harness for live
// WebGPU ReSTIR GI: 64-still-frame convergence against `pathtrace.wgsl`,
// House & Flagship Room realism verification, timestamp-query telemetry, and
// all 4 physical GI scenarios (ceiling bounce, sofa bleed, lamp refit, floor).

import os from "node:os";
import path from "node:path";

import { withChromiumLock } from "../browser-bench/chromium-lock.js";
import { computeSpeckleFraction } from "../browser-bench/walk-metrics.js";
import { computeFlipRgba, srgbToLinear } from "../shader-parity/flip-metric.js";
import { loadPlaywright } from "../shader-parity/webgl2-harness.js";
import { startSiteServer } from "../shader-parity/wgsl-runner.js";
import { WEBGPU_HEADLESS_ARGS, runInWebGPUBrowser } from "../webgpu-prototype/webgpu-harness.js";

const HEAVY_PATHTRACE_LOCK_DIR = path.join(os.tmpdir(), "simbiguity-heavy-pathtrace-lock");

/** Computes mean linear RGB, luminance, and R/B ratio over normalized box `[x0..x1, y0..y1]`. */
export function regionMeanRgb(rgba, width, height, x0, y0, x1, y1) {
  const ix0 = Math.max(0, Math.floor(x0 * width));
  const ix1 = Math.min(width, Math.ceil(x1 * width));
  const iy0 = Math.max(0, Math.floor(y0 * height));
  const iy1 = Math.min(height, Math.ceil(y1 * height));
  let r = 0;
  let g = 0;
  let b = 0;
  let n = 0;
  for (let y = iy0; y < iy1; y++) {
    for (let x = ix0; x < ix1; x++) {
      const i = (y * width + x) * 4;
      r += srgbToLinear(rgba[i] / 255);
      g += srgbToLinear(rgba[i + 1] / 255);
      b += srgbToLinear(rgba[i + 2] / 255);
      n += 1;
    }
  }
  const inv = n > 0 ? 1 / n : 0;
  const mr = r * inv;
  const mg = g * inv;
  const mb = b * inv;
  return {
    r: mr,
    g: mg,
    b: mb,
    luma: 0.2126 * mr + 0.7152 * mg + 0.0722 * mb,
    rbRatio: mr / Math.max(mb, 1e-5),
    pixels: n,
  };
}

function agxCurve(x) {
  const xc = Math.pow(Math.max(x, 0), 1.5);
  return xc / (xc + 0.34789654);
}

function linearToSrgbByte(c) {
  const v = Math.max(0, Math.min(1, c));
  const s = v <= 0.0031308 ? v * 12.92 : 1.055 * Math.pow(v, 1 / 2.4) - 0.055;
  return Math.round(s * 255);
}

/** Applies the engine's exact AgX filmic curve + sRGB encode to exposed linear RGB floats. */
export function tonemapAgxLinearRgb(rgb, pixelCount) {
  const out = Buffer.alloc(pixelCount * 4);
  for (let i = 0; i < pixelCount; i++) {
    const r = rgb[i * 3];
    const g = rgb[i * 3 + 1];
    const b = rgb[i * 3 + 2];
    const ir = 0.842479062253094 * r + 0.0784335999999992 * g + 0.0792237451477643 * b;
    const ig = 0.0423282422610123 * r + 0.878468636469772 * g + 0.0791661274605434 * b;
    const ib = 0.0423756549057051 * r + 0.0784336 * g + 0.879142973793104 * b;
    const fr = agxCurve(ir);
    const fg = agxCurve(ig);
    const fb = agxCurve(ib);
    const o0 = 1.19687900512017 * fr - 0.0980208811401368 * fg - 0.0990297440797205 * fb;
    const o1 = -0.0528968517574562 * fr + 1.15190312990417 * fg - 0.0989611768448433 * fb;
    const o2 = -0.0529716355144438 * fr - 0.0980434501171241 * fg + 1.15107367264116 * fb;
    out[i * 4] = linearToSrgbByte(o0 / 0.999828437059296);
    out[i * 4 + 1] = linearToSrgbByte(o1 / 1.00004510130187);
    out[i * 4 + 2] = linearToSrgbByte(o2 / 1.0000585869856);
    out[i * 4 + 3] = 255;
  }
  return out;
}

function decodeFloat32Base64(b64, count) {
  const buf = Buffer.from(b64, "base64");
  return new Float32Array(buf.buffer, buf.byteOffset, count);
}

function compositeHdrRgba(directBuf, directStride, directScale, pbrDiff, pbrSurf, giDiff, giSpec, expScale, px) {
  const linear = new Float32Array(px * 3);
  for (let i = 0; i < px; i++) {
    for (let c = 0; c < 3; c++) {
      const direct = directBuf[i * directStride + c] * directScale;
      const indirect = (pbrDiff[i * 4 + c] * giDiff[i * 4 + c] + pbrSurf[i * 4 + c] * giSpec[i * 4 + c]) * expScale;
      linear[i * 3 + c] = direct + indirect;
    }
  }
  return tonemapAgxLinearRgb(linear, px);
}

function scoreBatchResult(r) {
  const px = r.width * r.height;
  const refRgba = Buffer.from(r.refRgba, "base64");
  const refDir = decodeFloat32Base64(r.refDirRgb, px * 3);
  const pbrCol = decodeFloat32Base64(r.pbrCol, px * 4);
  const pbrSurf = decodeFloat32Base64(r.pbrSurf, px * 4);
  const pbrDiff = decodeFloat32Base64(r.pbrDiff, px * 4);
  const aDiff1 = decodeFloat32Base64(r.aDiff1, px * 4);
  const aSpec1 = decodeFloat32Base64(r.aSpec1, px * 4);
  const aDiffN = decodeFloat32Base64(r.aDiffN, px * 4);
  const aSpecN = decodeFloat32Base64(r.aSpecN, px * 4);

  const f1Rgba = compositeHdrRgba(refDir, 3, r.expScale, pbrDiff, pbrSurf, aDiff1, aSpec1, r.expScale, px);
  const fNRgba = compositeHdrRgba(refDir, 3, r.expScale, pbrDiff, pbrSurf, aDiffN, aSpecN, r.expScale, px);
  const liveHdrRgba = compositeHdrRgba(pbrCol, 4, 1.0, pbrDiff, pbrSurf, aDiffN, aSpecN, r.expScale, px);

  return {
    key: r.key ?? r.scene,
    scene: r.scene,
    width: r.width,
    height: r.height,
    giW: r.giW,
    giH: r.giH,
    giScale: r.giScale,
    giFrames: r.giFrames,
    refSamples: r.refSamples,
    giGpuMs: r.giGpuMs,
    giStageMs: r.giStageMs,
    pack_trace_scene: r.pack_trace_scene,
    giPipelines: r.giPipelines,
    frame1VsRef: computeFlipRgba(refRgba, f1Rgba, r.width, r.height),
    frameNVsRef: computeFlipRgba(refRgba, fNRgba, r.width, r.height),
    liveHdrVsRef: computeFlipRgba(refRgba, liveHdrRgba, r.width, r.height),
    frame1Rgba: f1Rgba,
    frameNRgba: fNRgba,
    liveHdrRgba,
    refRgba,
  };
}

async function runGiBatchInPage(cfg) {
  const { runGiBatchInBrowser } = await import(`${cfg.origin}/js/wgpu-gi-verify-page.js`);
  return runGiBatchInBrowser(cfg);
}

async function runFourScenariosInPage(cfg) {
  const { runFourScenariosInBrowser } = await import(`${cfg.origin}/js/wgpu-gi-verify-page.js`);
  return runFourScenariosInBrowser(cfg);
}

async function runFireflyAndWalkInPage(cfg) {
  const { runFireflyClampAndWalkCheckInBrowser } = await import(`${cfg.origin}/js/wgpu-gi-verify-walk.js`);
  return runFireflyClampAndWalkCheckInBrowser(cfg);
}

/** Runs real GPU firefly clamp, Flagship walking/still per-pass timings, and speckle verification. */
export async function verifyGiFireflyAndWalk({ repoRoot, width = 320, height = 200 } = {}) {
  const srv = await startSiteServer(path.join(repoRoot, "site"));
  try {
    const run = await runInWebGPUBrowser(
      runFireflyAndWalkInPage,
      { origin: srv.origin, width, height },
      { repoRoot, timeoutMs: 240_000 },
    );
    if (!run.available) return { available: false, reason: run.reason };
    if (!run.value?.ok) {
      throw new Error(`GI firefly/walk check failed: ${run.value?.error || run.value?.gpuErrors?.join("; ")}`);
    }
    const walkRgba = Buffer.from(run.value.walk.rgbaBase64, "base64");
    const walkSpeckleFraction = computeSpeckleFraction(walkRgba, run.value.walk.width, run.value.walk.height);
    return {
      available: true,
      hasTimestampQuery: run.value.hasTimestampQuery,
      adapter: run.value.adapter,
      firefly: run.value.firefly,
      walk: {
        width: run.value.walk.width,
        height: run.value.walk.height,
        giGpuMs: run.value.walk.giGpuMs,
        perPassMs: run.value.walk.perPassMs,
        speckleFraction: walkSpeckleFraction,
      },
      still: run.value.still,
    };
  } finally {
    await srv.close();
  }
}

/**
 * Evaluates a batch of live WebGPU ReSTIR GI scenes against `pathtrace.wgsl`
 * in a single headless Chromium Dawn session.
 */
export async function verifyWebGpuGiBatch({ repoRoot, jobs, timeoutMs = 1_200_000 } = {}) {
  const execBatch = async () => {
    const srv = await startSiteServer(path.join(repoRoot, "site"));
    try {
      const run = await runInWebGPUBrowser(runGiBatchInPage, { origin: srv.origin, jobs }, { repoRoot, timeoutMs });
      if (!run.available) return { available: false, reason: run.reason };
      if (!run.value?.ok) {
        throw new Error(`WebGPU ReSTIR GI batch failed: ${run.value?.error || run.value?.gpuErrors?.join("; ")}`);
      }
      const byScene = {};
      for (const raw of run.value.results) byScene[raw.key ?? raw.scene] = scoreBatchResult(raw);
      return {
        available: true,
        hasTimestampQuery: run.value.hasTimestampQuery,
        adapter: run.value.adapter,
        byScene,
      };
    } finally {
      await srv.close();
    }
  };
  return os.cpus().length <= 8
    ? withChromiumLock("exclusive", execBatch, { lockDir: HEAVY_PATHTRACE_LOCK_DIR })
    : execBatch();
}

/** Runs all 4 physical ReSTIR GI scenario assertions in real headless Chromium Dawn. */
export async function verifyFourGiScenarios({
  repoRoot,
  width = 160,
  height = 100,
  giFrames = 10,
} = {}) {
  const srv = await startSiteServer(path.join(repoRoot, "site"));
  try {
    const run = await runInWebGPUBrowser(
      runFourScenariosInPage,
      { origin: srv.origin, width, height, giFrames },
      { repoRoot, timeoutMs: 480_000 },
    );
    if (!run.available) return { available: false, reason: run.reason };
    if (!run.value?.ok) {
      throw new Error(`Four GI scenarios failed: ${run.value?.error || run.value?.gpuErrors?.join("; ")}`);
    }
    const rt = Buffer.from(run.value.sofaRtBase64, "base64");
    const left = Buffer.from(run.value.sofaLampLeftBase64, "base64");
    const right = Buffer.from(run.value.sofaLampRightBase64, "base64");
    const direct = Buffer.from(run.value.sofaDirectOnlyBase64, "base64");

    return {
      available: true,
      fullKind: run.value.fullKind,
      refitLeftKind: run.value.refitLeftKind,
      refitRightKind: run.value.refitRightKind,
      fullByteLength: run.value.fullByteLength,
      refitByteLength: run.value.refitByteLength,
      refitCount: run.value.refitCount,
      giGpuMs: run.value.giGpuMs,
      giStageMs: run.value.giStageMs,
      ceilingRt: regionMeanRgb(rt, width, height, 0.25, 0.02, 0.75, 0.22),
      ceilingDirect: regionMeanRgb(direct, width, height, 0.25, 0.02, 0.75, 0.22),
      wallAboveSofaRt: regionMeanRgb(rt, width, height, 0.30, 0.28, 0.70, 0.48),
      wallAboveSofaDirect: regionMeanRgb(direct, width, height, 0.30, 0.28, 0.70, 0.48),
      lampShiftFlip: computeFlipRgba(left, right, width, height),
      floorRt: regionMeanRgb(rt, width, height, 0.10, 0.78, 0.90, 0.98),
      floorDirect: regionMeanRgb(direct, width, height, 0.10, 0.78, 0.90, 0.98),
      floorReflectionFlip: computeFlipRgba(direct, rt, width, height),
    };
  } finally {
    await srv.close();
  }
}

/**
 * Loads the Flagship Period Room page under WebGPU and measures time-to-ready
 * (`dataset.ready`), `#r-frame` readout, `#r-indirect` label, and live GI size.
 */
export async function measureFlagshipDefaultPageWebGpu({
  repoRoot,
  query = "?webgpu=1",
  hash = "",
  viewport = { width: 960, height: 600 },
  timeoutMs = 180_000,
} = {}) {
  const pw = loadPlaywright(repoRoot);
  if (!pw) return { available: false, reason: "Playwright not installed" };
  return withChromiumLock("shared", async () => {
    const srv = await startSiteServer(path.join(repoRoot, "site"));
    const browser = await pw.chromium.launch({ headless: true, args: [...WEBGPU_HEADLESS_ARGS] });
    try {
      const page = await browser.newPage({ viewport });
      const pageErrors = [];
      page.on("pageerror", (err) => pageErrors.push(err.message));
      const t0 = performance.now();
      await page.goto(`${srv.origin}/demos/flagship-room/${query}${hash}`, {
        waitUntil: "domcontentloaded",
        timeout: timeoutMs,
      });
      await page.waitForFunction(() => document.body.dataset.ready === "true", null, { timeout: timeoutMs });
      const readySec = (performance.now() - t0) / 1000;
      await page.waitForTimeout(150);
      const info = await page.evaluate(() => {
        const exec = window.__simbiguityLastExecutor;
        const frameText = document.getElementById("r-frame")?.textContent?.trim() ?? "";
        const m = frameText.match(/([\d.]+)\s*ms/);
        return {
          renderer: document.body.dataset.renderer || "",
          indirectLabel: document.getElementById("r-indirect")?.textContent?.trim() ?? "",
          indirectTitle: document.getElementById("r-indirect")?.title ?? "",
          frameText,
          frameMs: m ? Number(m[1]) : null,
          giGpuMs: exec?.lastGiGpuMs?.() ?? null,
          giScale: exec?.giEngine?.giScale ?? null,
          giW: exec?.giEngine?.giW ?? null,
          giH: exec?.giEngine?.giH ?? null,
          isFallbackAdapter: Boolean(exec?.adapterInfo?.isFallbackAdapter),
        };
      });
      return { available: true, readySec, pageErrors, ...info };
    } finally {
      await browser.close();
      await srv.close();
    }
  });
}
