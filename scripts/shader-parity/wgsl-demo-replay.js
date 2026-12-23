// wgsl-demo-replay.js — Multi-demo WebGPU vs WebGL2 record-and-replay parity
// and interleaved ABAB frame-cost timing across every 3D demo wired through
// `pickExecutor`. Runs bounded parallel Chromium host workers, each reusing one
// WebGL2Executor and one WebGPUExecutor so GLSL/WGSL compile once per worker.

import path from "node:path";

import { withChromiumLock } from "../browser-bench/chromium-lock.js";
import { loadDemoCaptureSpec } from "../realism/demo-manifest.js";
import { WEBGPU_HEADLESS_ARGS, startStaticRouteServer } from "../webgpu-prototype/webgpu-harness.js";
import { computeFlipRgba } from "./flip-metric.js";
import { loadPlaywright } from "./webgl2-harness.js";
import {
  BUCKET_E_WEBGL2_ALLOWLIST,
  discoverDirectWebGl2Demos,
  discoverPickExecutorDemos,
  formatDemoUrl,
  medianOf,
  parseRealismFlipFloors,
} from "./wgsl-demo-inventory.js";
import { checkDemosFallbackAndWebGpuHealth } from "./wgsl-demo-health.js";

export {
  BUCKET_E_WEBGL2_ALLOWLIST,
  checkDemosFallbackAndWebGpuHealth,
  discoverDirectWebGl2Demos,
  discoverPickExecutorDemos,
  parseRealismFlipFloors,
};

/** Browser-side init: creates reusable WebGL2 & WebGPU executors and a sized iframe host. */
async function initReplayHostInPage({ origin, width, height }) {
  const [{ replayRecording }, { WebGL2Executor }, { WebGPUExecutor }] = await Promise.all([
    import(`${origin}/js/executor-recorder.js`),
    import(`${origin}/js/webgl2-executor.js`),
    import(`${origin}/js/webgpu-executor.js`),
  ]);

  if (!navigator.gpu) return { ok: false, error: "navigator.gpu unavailable" };
  const adapter =
    (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
    (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
  if (!adapter) return { ok: false, error: "WebGPU adapter unavailable" };
  const requiredFeatures = adapter.features?.has?.("timestamp-query") ? ["timestamp-query"] : [];
  const device = await adapter.requestDevice(requiredFeatures.length ? { requiredFeatures } : undefined);

  const info = adapter.info ?? {};
  const adapterInfo = {
    vendor: info.vendor || "",
    architecture: info.architecture || "",
    description: info.description || "",
    isFallbackAdapter: Boolean(info.isFallbackAdapter),
  };
  const isSoftware =
    adapterInfo.isFallbackAdapter ||
    /swiftshader|llvmpipe|software|warp|subzero/i.test(
      `${adapterInfo.vendor} ${adapterInfo.architecture} ${adapterInfo.description}`,
    );

  const glCanvas = Object.assign(document.createElement("canvas"), { width, height });
  const gl = glCanvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) return { ok: false, error: "Replay WebGL2 context unavailable" };
  const gpuCanvas = Object.assign(document.createElement("canvas"), { width, height });

  const glExec = await WebGL2Executor.create(gl);
  const gpuExec = await WebGPUExecutor.create(gpuCanvas, adapter, device, {
    verifyShaders: false,
    prewarm: false,
  });
  gpuExec.enableReadback(true);

  const gpuErrors = [];
  device.addEventListener("uncapturederror", (ev) => gpuErrors.push(ev.error?.message || String(ev.error)));

  globalThis.__simbiguityReplayHost = {
    replayRecording, gl, glCanvas, glExec, gpuCanvas, gpuExec, device, gpuErrors, isSoftware,
  };
  return { ok: true, adapterInfo, isSoftware };
}

/** Browser-side per-demo step: loads demo in a fresh 320×200 iframe, grabs recording, replays both backends. */
async function replayOneDemoInHost({ url, width, height, measureTiming, warmupFrames, timingPairs, timeoutMs }) {
  const host = globalThis.__simbiguityReplayHost;
  const { replayRecording, gl, glCanvas, glExec, gpuCanvas, gpuExec, device, gpuErrors, isSoftware } = host;
  const toBase64 = (bytes) => {
    let s = "";
    for (let i = 0; i < bytes.length; i += 8192) s += String.fromCharCode(...bytes.subarray(i, i + 8192));
    return btoa(s);
  };
  const errStart = gpuErrors.length;
  const pageErrors = [];
  let rec = null;

  const iframe = document.createElement("iframe");
  iframe.style.cssText = `position:fixed;inset:0;width:${width}px;height:${height}px;border:0;margin:0;padding:0;`;
  document.body.appendChild(iframe);
  try {
    iframe.src = url;
    const deadline = performance.now() + timeoutMs;
    while (performance.now() < deadline) {
      try {
        const cw = iframe.contentWindow;
        const cd = iframe.contentDocument;
        if (cw && cw.location?.href !== "about:blank" && !cw.__errHooked) {
          cw.__errHooked = true;
          cw.addEventListener("error", (ev) => pageErrors.push(ev.message || "error"));
        }
        const exec = cw?.__simbiguityLastExecutor;
        if (cd?.body?.dataset?.ready === "true" && typeof exec?.getRecording === "function") {
          const candidate = exec.getRecording();
          if (candidate?.words?.length > 0) { rec = candidate; break; }
        }
      } catch { /* wait for same-origin load */ }
      await new Promise((r) => setTimeout(r, 40));
    }
    if (!rec) {
      const candidate = iframe.contentWindow?.__simbiguityLastExecutor?.getRecording?.();
      if (candidate?.words?.length > 0) rec = candidate;
    }
  } finally {
    try { iframe.contentWindow?.__simbiguityLastExecutor?.gl?.getExtension?.("WEBGL_lose_context")?.loseContext?.(); } catch {}
    iframe.src = "about:blank";
    iframe.remove();
  }

  if (!rec?.words?.length) return { ok: false, error: "No recorded draw frame within timeout", pageErrors };

  const rw = rec.canvasWidth > 0 ? rec.canvasWidth : width;
  const rh = rec.canvasHeight > 0 ? rec.canvasHeight : height;
  if (glCanvas.width !== rw || glCanvas.height !== rh) { glCanvas.width = rw; glCanvas.height = rh; }
  if (gpuCanvas.width !== rw || gpuCanvas.height !== rh) { gpuCanvas.width = rw; gpuCanvas.height = rh; }

  // Reset per-scene resources and render targets between demos while keeping compiled shaders & pipelines cached.
  for (const t of gpuExec.textures.values()) if (!t.external) t.texture?.destroy?.();
  for (const v of gpuExec.volumes.values()) v.texture?.destroy?.();
  for (const tgt of gpuExec.targets.values()) {
    for (const tex of tgt.textures ?? []) tex?.destroy?.();
    tgt.depth?.destroy?.();
  }
  gpuExec.textures.clear();
  gpuExec.volumes.clear();
  gpuExec.meshes.clear();
  gpuExec.targets.clear();
  gpuExec.group1Cache?.clear?.();
  gpuExec.lastPreTonemapTargetId = null;
  gpuExec.lastLitHdrTargetId = null;
  gpuExec.state.boundMesh = null;
  gpuExec.state.boundTarget = null;
  gpuExec.state.boundTextures = gpuExec.neutral.neutral.map((e) => e.view);
  gpuExec.state.passViews = [null, null, null, null, null];
  gpuExec.state.passTargetIds = [null, null, null, null, null];
  for (const t of glExec.textures.values()) gl.deleteTexture(t);
  for (const tgt of glExec.targets.values()) {
    if (tgt.fbo) gl.deleteFramebuffer(tgt.fbo);
    for (const tex of tgt.textures ?? []) gl.deleteTexture(tex);
    if (tgt.depth) gl.deleteRenderbuffer(tgt.depth);
  }
  glExec.textures.clear();
  glExec._halfFloatMeta?.clear?.();
  glExec.volumes.clear();
  glExec.meshes.clear();
  glExec.targets.clear();
  glExec.bound = null;
  glExec.lastPreTonemapTargetId = null;
  glExec._boundMeshId = -1;
  glExec._boundTex0 = null;
  glExec._boundTex1 = null;
  glExec._boundTex2 = null;

  replayRecording(rec, glExec);
  gl.finish();
  const glRgba = glExec.readCanvasRgba().rgba;

  replayRecording(rec, gpuExec);
  const gpuRgba = (await gpuExec.readCanvasRgba()).rgba;

  let timing = null;
  if (measureTiming && !isSoftware) {
    for (let i = 0; i < warmupFrames; i++) {
      glExec.execute(rec.words); gl.finish();
      gpuExec.execute(rec.words); await device.queue.onSubmittedWorkDone();
    }
    const glTimes = [];
    const gpuTimes = [];
    for (let i = 0; i < timingPairs; i++) {
      const runGl = () => { const t0 = performance.now(); glExec.execute(rec.words); gl.finish(); glTimes.push(performance.now() - t0); };
      const runGpu = async () => { const t0 = performance.now(); gpuExec.execute(rec.words); await device.queue.onSubmittedWorkDone(); gpuTimes.push(performance.now() - t0); };
      if (i % 2 === 0) { runGl(); await runGpu(); } else { await runGpu(); runGl(); }
    }
    timing = { glTimes, gpuTimes };
  }

  const newGpuErrors = gpuErrors.slice(errStart);
  return {
    ok: newGpuErrors.length === 0,
    gpuErrors: newGpuErrors,
    pageErrors,
    width: rw,
    height: rh,
    meshCount: rec.meshes.length,
    textureCount: rec.textures.length,
    volumeCount: rec.volumes.length,
    wordCount: rec.words.length,
    glBase64: toBase64(glRgba),
    gpuBase64: toBase64(gpuRgba),
    timing,
  };
}

async function runReplayWorkerBrowser(pw, origin, repoRoot, takeNextSlug, cfg, out) {
  const browser = await pw.chromium.launch({ headless: true, args: [...WEBGPU_HEADLESS_ARGS] });
  try {
    const context = await browser.newContext({ viewport: { width: cfg.width, height: cfg.height }, deviceScaleFactor: 1 });
    const page = await context.newPage();
    await page.goto(`${origin}/__replay`, { waitUntil: "domcontentloaded" });
    const init = await page.evaluate(initReplayHostInPage, { origin, width: cfg.width, height: cfg.height });
    if (!init?.ok) {
      out.initError = init?.error || "Replay host init failed";
      return;
    }
    if (!out.adapterInfo) {
      out.adapterInfo = init.adapterInfo;
      out.isSoftwareAdapter = Boolean(init.isSoftware);
    }

    let slug;
    while ((slug = takeNextSlug()) !== null) {
      const spec = loadDemoCaptureSpec(repoRoot, slug);
      const url = formatDemoUrl(origin, slug, "?embed&webgpu=0&record", spec?.hash ?? "");
      try {
        let timer;
        const res = await Promise.race([
          page.evaluate(replayOneDemoInHost, { url, ...cfg, timeoutMs: cfg.perDemoTimeoutMs }),
          new Promise((_, reject) => {
            timer = setTimeout(
              () => reject(new Error(`Demo replay timed out after ${cfg.perDemoTimeoutMs + 25_000}ms`)),
              cfg.perDemoTimeoutMs + 25_000,
            );
          }),
        ]).finally(() => clearTimeout(timer));
        if (!res?.ok) {
          out.results[slug] = {
            ok: false,
            error: res?.error || res?.gpuErrors?.join("; ") || "replay failed",
            pageErrors: res?.pageErrors ?? [],
          };
        } else {
          const glBuf = Buffer.from(res.glBase64, "base64");
          const gpuBuf = Buffer.from(res.gpuBase64, "base64");
          const flip = computeFlipRgba(glBuf, gpuBuf, res.width, res.height);
          const glMedianMs = res.timing ? medianOf(res.timing.glTimes) : null;
          const gpuMedianMs = res.timing ? medianOf(res.timing.gpuTimes) : null;
          const costRatio = glMedianMs && glMedianMs > 0 && gpuMedianMs !== null ? gpuMedianMs / glMedianMs : null;
          out.results[slug] = {
            ok: true,
            width: res.width,
            height: res.height,
            meshCount: res.meshCount,
            textureCount: res.textureCount,
            volumeCount: res.volumeCount,
            wordCount: res.wordCount,
            ...flip,
            glMedianMs,
            gpuMedianMs,
            costRatio,
            pageErrors: res.pageErrors ?? [],
          };
        }
      } catch (err) {
        out.results[slug] = { ok: false, error: err.message, pageErrors: [] };
      }
    }
    await page.evaluate(() => {
      const h = globalThis.__simbiguityReplayHost;
      h?.gpuExec?.destroy?.();
      h?.gl?.getExtension?.("WEBGL_lose_context")?.loseContext?.();
    }).catch(() => {});
    await context.close();
  } finally {
    await browser.close();
  }
}

/**
 * Records one settled frame from each demo via `?embed&webgpu=0&record`, replays
 * it through shared WebGL2 and WebGPU executors at `width×height`, computes FLIP,
 * and (on hardware adapters) measures interleaved ABAB frame-cost ratios.
 */
export async function replayDemoFramesWebGpuVsWebGl2({
  repoRoot,
  demos = null,
  width = 320,
  height = 200,
  measureTiming = true,
  warmupFrames = 10,
  timingPairs = 30,
  perDemoTimeoutMs = 75_000,
  concurrency = 4,
} = {}) {
  const pw = loadPlaywright(repoRoot);
  if (!pw) return { available: false, reason: "Playwright not installed" };
  const slugList = demos ?? discoverPickExecutorDemos(repoRoot);

  return withChromiumLock("shared", async () => {
    const routes = {
      "/__replay": {
        contentType: "text/html; charset=utf-8",
        body: "<!doctype html><html><body style='margin:0;overflow:hidden'></body></html>",
      },
    };
    const srv = await startStaticRouteServer(routes, { staticDirs: { "/": path.join(repoRoot, "site") }, cors: true });
    const out = { results: {}, adapterInfo: null, isSoftwareAdapter: true, initError: null };
    let nextIdx = 0;
    const takeNext = () => (nextIdx < slugList.length ? slugList[nextIdx++] : null);
    const cfg = { width, height, measureTiming, warmupFrames, timingPairs, perDemoTimeoutMs };
    const nWorkers = Math.max(1, Math.min(concurrency, slugList.length));

    try {
      await Promise.all(
        Array.from({ length: nWorkers }, () => runReplayWorkerBrowser(pw, srv.origin, repoRoot, takeNext, cfg, out)),
      );
      if (!out.adapterInfo && out.initError) {
        return { available: false, reason: out.initError };
      }
      return {
        available: true,
        adapterInfo: out.adapterInfo,
        isSoftwareAdapter: out.isSoftwareAdapter,
        width,
        height,
        demos: slugList,
        results: out.results,
      };
    } finally {
      await srv.close();
    }
  });
}
