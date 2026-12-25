// capture-demo.js — Headless Chromium GPU frame capture and WebGPU high-resolution
// reference runner for `xtask realism --gpu` (zero npm dependencies).
//
// Two modes:
//   1. `captureDemoGpuFrame(...)` — serves `site/` on 127.0.0.1, opens a flagship
//      demo at its curated camera/time hash, waits for readiness + TAA settle
//      frames, reads back BOTH the pre-tonemap HDR float target (`SBF3`) and the
//      tone-mapped RGBA8 canvas output, plus N still frames for temporal stability.
//   2. `renderWebGpuReference(...)` — runs `site/js/webgpu-photo.js` +
//      `site/js/shaders/pathtrace.wgsl` in headless Chromium WebGPU reference mode
//      at a fixed seed, resolution, and sample count, writing `SBF3` float + RGBA8.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  computeCaptureHash,
  loadAll3dDemoSpecs,
  loadDemoCaptureSpec,
  parseDemoRealismToml,
} from "./demo-manifest.js";
export {
  computeCaptureHash,
  loadAll3dDemoSpecs,
  loadDemoCaptureSpec,
  parseDemoRealismToml,
};

import {
  SWIFTSHADER_ARGS,
  resolveWebGL2Backend,
} from "../shader-parity/webgl2-harness.js";
import { withChromiumLock } from "../browser-bench/chromium-lock.js";
import {
  WEBGPU_HEADLESS_ARGS,
  runInWebGPUBrowser,
} from "../webgpu-prototype/webgpu-harness.js";
import {
  contentTypeForStaticPath,
  siteJsStaticDirs,
  startStaticRouteServer,
} from "../webgpu-prototype/static-route-server.js";
import {
  REFERENCE_HEIGHT,
  REFERENCE_SAMPLES,
  REFERENCE_WIDTH,
  encodeFloatImage,
} from "../../site/js/webgpu-photo-reference.js";

/** Resolves MIME content-type for a static file path under `site/`. */
export function contentTypeForPath(filePath) {
  return contentTypeForStaticPath(filePath);
}

/**
 * Starts a local `127.0.0.1` HTTP server rooted at `siteDir` so headless
 * Chromium can load ES modules, WASM bundles, and WebGL2/WebGPU shaders on a
 * secure origin without path traversal outside `siteDir`.
 */
export async function startSiteServer(siteDir) {
  return startStaticRouteServer({}, { staticDirs: { "/": siteDir } });
}

/** Encodes a `Uint8Array` to base64 in chunks to avoid call-stack limits. */
export function bytesToBase64(bytes) {
  return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString("base64");
}

/** Builds the canonical demo URL on `origin` with optional query, tour mode, and `#hash`. */
export function buildDemoCaptureUrl(origin, slug, hash = "", renderer = "webgl2", { tourStop = null } = {}) {
  const cleanHash = hash && !hash.startsWith("#") ? `#${hash}` : (hash || "");
  const parts = ["embed"];
  if (renderer === "webgpu") parts.push("webgpu=1");
  if (tourStop) {
    parts.push("tour=main");
    parts.push("tourClock=frame");
  }
  return `${origin}/demos/${slug}/?${parts.join("&")}${cleanHash}`;
}

/** Browser-side frame waiter and pre-tonemap HDR + tonemapped RGBA8 + still-frame reader. */
export async function readDemoFramesInPage({ settleFrames = 8, stabilityFrames = 3, tourStop = null }) {
  const toBase64 = (u8) => {
    let bin = "";
    const step = 8192;
    for (let i = 0; i < u8.length; i += step) {
      bin += String.fromCharCode(...u8.subarray(i, i + step));
    }
    return btoa(bin);
  };
  const nextRaf = () => new Promise((r) => requestAnimationFrame(() => r()));

  const deadline = performance.now() + 60_000;
  while (performance.now() < deadline) {
    if (
      document.body?.dataset?.ready === "true" &&
      document.body?.dataset?.surfacesReady !== "loading" &&
      globalThis.__simbiguityLastExecutor
    ) {
      break;
    }
    await new Promise((r) => setTimeout(r, 50));
  }
  const exec = globalThis.__simbiguityLastExecutor;
  if (!exec) {
    return { ok: false, error: "Renderer executor did not initialize on page" };
  }

  if (tourStop) {
    const stopDeadline = performance.now() + 120_000;
    while (performance.now() < stopDeadline) {
      if (document.body?.dataset?.tourStop === tourStop) break;
      if (document.body?.dataset?.tourDone === "true") {
        return { ok: false, error: `Tour finished before reaching stop "${tourStop}"` };
      }
      await new Promise((r) => setTimeout(r, 25));
    }
    if (document.body?.dataset?.tourStop !== tourStop) {
      return { ok: false, error: `Timed out waiting for tour stop "${tourStop}"` };
    }
  }

  exec.enableReadback?.(true);
  if (typeof window !== "undefined" && typeof Event !== "undefined") {
    window.dispatchEvent(new Event("resize"));
  }
  const stepFrame = typeof globalThis.__simbiguityStepFrame === "function"
    ? globalThis.__simbiguityStepFrame
    : null;
  for (let i = 0; i < settleFrames; i++) {
    if (stepFrame) await stepFrame();
    await nextRaf();
  }
  if (stepFrame && exec.backend === "webgpu") {
    await stepFrame();
  }

  const hdr = await exec.readPreTonemapHdr();
  const tonemapped = await exec.readCanvasRgba();
  const stillFrames = [toBase64(tonemapped.rgba)];
  for (let i = 1; i < stabilityFrames; i++) {
    if (stepFrame) await stepFrame();
    await nextRaf();
    const next = await exec.readCanvasRgba();
    stillFrames.push(toBase64(next.rgba));
  }

  let hdrFloatBase64 = null;
  let hdrWidth = 0;
  let hdrHeight = 0;
  if (hdr && hdr.rgb) {
    hdrWidth = hdr.width;
    hdrHeight = hdr.height;
    hdrFloatBase64 = toBase64(new Uint8Array(hdr.rgb.buffer, hdr.rgb.byteOffset, hdr.rgb.byteLength));
  }

  return {
    ok: true,
    backend: exec.backend ?? "webgl2",
    rtGiActive: Boolean(exec.isRtGiFrameActive?.()),
    giGpuMs: exec.lastGiGpuMs?.() ?? null,
    giStageMs: exec.lastGiStageMs?.() ?? null,
    width: tonemapped.width,
    height: tonemapped.height,
    tonemappedBase64: stillFrames[0],
    stillFramesBase64: stillFrames,
    hasHdr: Boolean(hdrFloatBase64),
    hdrWidth,
    hdrHeight,
    hdrFloatBase64,
  };
}

function resolveTourHash(repoRoot, slug) {
  const tourJsonPath = path.join(repoRoot, "site/demos", slug, "tour.json");
  if (!fs.existsSync(tourJsonPath)) return null;
  try {
    return JSON.parse(fs.readFileSync(tourJsonPath, "utf8"))?.hash ?? null;
  } catch {
    return null;
  }
}

/**
 * Captures a flagship demo's live GPU output (WebGL2 or WebGPU ReSTIR GI) in
 * headless Chromium: pre-tonemap linear HDR (`SBF3`), tone-mapped RGBA8, and
 * `stabilityFrames` consecutive still frames after TAA/GI settles.
 */
export async function captureDemoGpuFrame({
  repoRoot = process.cwd(),
  slug,
  hash = undefined,
  pose = undefined,
  tourStop = null,
  seed = undefined,
  time = undefined,
  renderer = "webgl2",
  width = REFERENCE_WIDTH,
  height = REFERENCE_HEIGHT,
  settleFrames = undefined,
  stabilityFrames = undefined,
  outDir = null,
  timeoutMs = 120_000,
}) {
  if (!slug) throw new Error("captureDemoGpuFrame requires a demo slug");
  const manifestSpec = loadDemoCaptureSpec(repoRoot, slug);
  const tourHash = tourStop ? resolveTourHash(repoRoot, slug) : null;
  const effectiveHash = hash !== undefined ? hash : (tourHash ?? manifestSpec?.hash ?? "");
  const effectivePose = tourStop ?? (pose !== undefined ? pose : (manifestSpec?.pose ?? "default"));
  const effectiveSeed = seed !== undefined ? seed : (manifestSpec?.seed ?? 0);
  const effectiveTime = time !== undefined ? time : (manifestSpec?.time ?? 0);
  const effectiveSettle = settleFrames ?? manifestSpec?.settleFrames ?? 8;
  const effectiveStability = stabilityFrames ?? manifestSpec?.stabilityFrames ?? 3;
  const backend = resolveWebGL2Backend({ repoRoot, backend: "playwright" });
  if (!backend.available || backend.backend !== "playwright") {
    return { available: false, reason: backend.reason || "Playwright Chromium required for demo capture" };
  }
  return withChromiumLock("shared", async () => {
    const srv = await startSiteServer(path.join(repoRoot, "site"));
    const launchArgs = renderer === "webgpu" ? [...WEBGPU_HEADLESS_ARGS] : [...SWIFTSHADER_ARGS];
    const browser = await backend.pw.chromium.launch({
      headless: true,
      args: launchArgs,
    });
    try {
      const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 1 });
      page.setDefaultTimeout(timeoutMs);
      await page.goto(
        buildDemoCaptureUrl(srv.origin, slug, effectiveHash, renderer, { tourStop }),
        { waitUntil: "domcontentloaded" },
      );
      await page.addStyleTag({
        content: "html,body{margin:0!important;padding:0!important;overflow:hidden!important}#view{position:fixed!important;inset:0!important;width:100vw!important;height:100vh!important;aspect-ratio:auto!important;border-radius:0!important}",
      });
      const res = await page.evaluate(readDemoFramesInPage, {
        settleFrames: effectiveSettle,
        stabilityFrames: effectiveStability,
        tourStop,
      });
      if (!res?.ok) {
        throw new Error(`GPU capture failed for ${slug}: ${res?.error || "unknown error"}`);
      }
      const rgbaBytes = Buffer.from(res.tonemappedBase64, "base64");
      const captureHash = computeCaptureHash(rgbaBytes);
      const stillFrames = res.stillFramesBase64.map((b64) => Buffer.from(b64, "base64"));
      let hdrSbf3 = null;
      if (res.hasHdr && res.hdrFloatBase64) {
        const raw = Buffer.from(res.hdrFloatBase64, "base64");
        const rgb = new Float32Array(raw.buffer, raw.byteOffset, raw.byteLength / 4);
        hdrSbf3 = encodeFloatImage({ width: res.hdrWidth, height: res.hdrHeight, exposureScale: 1.0, rgb });
      }
      const files = {};
      if (outDir) {
        fs.mkdirSync(outDir, { recursive: true });
        files.tonemappedRgba = path.join(outDir, `${slug}-gpu.rgba`);
        fs.writeFileSync(files.tonemappedRgba, rgbaBytes);
        files.stillFrames = stillFrames.map((buf, idx) => {
          const p = path.join(outDir, `${slug}-still-${idx}.rgba`);
          fs.writeFileSync(p, buf);
          return p;
        });
        if (hdrSbf3) {
          files.hdrFloat = path.join(outDir, `${slug}-hdr.sbf3`);
          fs.writeFileSync(files.hdrFloat, hdrSbf3);
        }
      }
      return {
        available: true,
        slug,
        pose: effectivePose,
        ...(tourStop ? { tourStop } : {}),
        hash: effectiveHash,
        seed: effectiveSeed,
        time: effectiveTime,
        captureHash,
        backend: res.backend,
        rtGiActive: res.rtGiActive,
        giGpuMs: res.giGpuMs,
        giStageMs: res.giStageMs,
        width: res.width,
        height: res.height,
        hasHdr: res.hasHdr,
        hdrWidth: res.hdrWidth,
        hdrHeight: res.hdrHeight,
        stillFrameCount: stillFrames.length,
        files,
      };
    } finally {
      await browser.close();
      await srv.close();
    }
  });
}

/** Browser-side executor driving `site/js/webgpu-photo.js` reference mode. */
export async function executeWebGpuReferenceInPage({ width, height, samples, seed }) {
  const { WebGpuPhotoExecutor } = await import("/js/webgpu-photo.js");
  const [sceneRes, metaRes] = await Promise.all([fetch("/scene.bin"), fetch("/meta.json")]);
  const sceneBytes = new Uint8Array(await sceneRes.arrayBuffer());
  const meta = await metaRes.json();
  const exec = await WebGpuPhotoExecutor.create({
    shaderUrl: "/js/shaders/pathtrace.wgsl",
    allowFallback: true,
  });
  try {
    const ref = await exec.renderReference({
      sceneBytes,
      meta,
      width,
      height,
      samples,
      seed,
      batchSize: Math.min(samples, 16),
    });
    const toBase64 = (u8) => {
      let bin = "";
      for (let i = 0; i < u8.length; i += 8192) {
        bin += String.fromCharCode(...u8.subarray(i, i + 8192));
      }
      return btoa(bin);
    };
    return {
      ok: true,
      width: ref.width,
      height: ref.height,
      samples: ref.samples,
      seed: ref.seed,
      exposureScale: ref.exposureScale,
      floatBase64: toBase64(ref.floatBytes),
      rgbaBase64: toBase64(new Uint8Array(ref.rgba.buffer, ref.rgba.byteOffset, ref.rgba.byteLength)),
      telemetry: ref.telemetry,
    };
  } finally {
    exec.destroy();
  }
}

/**
 * Renders a deterministic WebGPU path-traced reference from `sceneBinPath` +
 * `metaJsonPath` using `site/js/webgpu-photo.js`, writing `SBF3` float + RGBA8.
 */
export async function renderWebGpuReference({
  repoRoot = process.cwd(),
  sceneBinPath,
  metaJsonPath,
  width = REFERENCE_WIDTH,
  height = REFERENCE_HEIGHT,
  samples = REFERENCE_SAMPLES,
  seed = 0,
  outFloatPath = null,
  outRgbaPath = null,
  timeoutMs = 300_000,
}) {
  if (!sceneBinPath || !metaJsonPath) {
    throw new Error("renderWebGpuReference requires sceneBinPath and metaJsonPath");
  }
  const routes = {
    "/scene.bin": { contentType: "application/octet-stream", body: fs.readFileSync(sceneBinPath) },
    "/meta.json": { contentType: "application/json; charset=utf-8", body: fs.readFileSync(metaJsonPath, "utf8") },
  };
  const browserRes = await runInWebGPUBrowser(
    executeWebGpuReferenceInPage,
    { width, height, samples, seed },
    { repoRoot, routes, staticDirs: siteJsStaticDirs(repoRoot), timeoutMs },
  );
  if (!browserRes.available) {
    return { available: false, reason: browserRes.reason };
  }
  const val = browserRes.value;
  if (!val?.ok) {
    throw new Error(`WebGPU reference failed: ${val?.error || "unknown error"}`);
  }
  if (outFloatPath) {
    fs.mkdirSync(path.dirname(outFloatPath), { recursive: true });
    fs.writeFileSync(outFloatPath, Buffer.from(val.floatBase64, "base64"));
  }
  if (outRgbaPath) {
    fs.mkdirSync(path.dirname(outRgbaPath), { recursive: true });
    fs.writeFileSync(outRgbaPath, Buffer.from(val.rgbaBase64, "base64"));
  }
  return {
    available: true,
    width: val.width,
    height: val.height,
    samples: val.samples,
    seed: val.seed,
    exposureScale: val.exposureScale,
    outFloatPath,
    outRgbaPath,
    telemetry: val.telemetry,
    flagsUsed: WEBGPU_HEADLESS_ARGS,
  };
}

/** Parses CLI flags for `scripts/realism/capture-demo.js`. */
export function parseCaptureCliArgs(argv) {
  const mode = argv[0];
  const opts = {
    mode,
    slug: null,
    hash: undefined,
    pose: undefined,
    tourStop: null,
    renderer: "webgl2",
    width: REFERENCE_WIDTH,
    height: REFERENCE_HEIGHT,
    samples: REFERENCE_SAMPLES,
    seed: undefined,
    time: undefined,
    settleFrames: 8,
    stabilityFrames: 3,
    outDir: null,
    sceneBinPath: null,
    metaJsonPath: null,
    outFloatPath: null,
    outRgbaPath: null,
  };
  for (let i = 1; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--slug") opts.slug = argv[++i];
    else if (a === "--hash") opts.hash = argv[++i];
    else if (a === "--pose") opts.pose = argv[++i];
    else if (a === "--tour-stop") opts.tourStop = argv[++i];
    else if (a === "--renderer") opts.renderer = argv[++i];
    else if (a === "--width") opts.width = Number(argv[++i]);
    else if (a === "--height") opts.height = Number(argv[++i]);
    else if (a === "--samples") opts.samples = Number(argv[++i]);
    else if (a === "--seed") opts.seed = Number(argv[++i]);
    else if (a === "--time") opts.time = Number(argv[++i]);
    else if (a === "--settle-frames") opts.settleFrames = Number(argv[++i]);
    else if (a === "--stability-frames") opts.stabilityFrames = Number(argv[++i]);
    else if (a === "--out-dir") opts.outDir = argv[++i];
    else if (a === "--scene-bin") opts.sceneBinPath = argv[++i];
    else if (a === "--meta-json") opts.metaJsonPath = argv[++i];
    else if (a === "--out-float") opts.outFloatPath = argv[++i];
    else if (a === "--out-rgba") opts.outRgbaPath = argv[++i];
    else throw new Error(`Unknown argument: ${a}`);
  }
  return opts;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const opts = parseCaptureCliArgs(process.argv.slice(2));
  const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
  const runner =
    opts.mode === "capture-demo"
      ? captureDemoGpuFrame({ repoRoot, ...opts })
      : opts.mode === "render-reference"
        ? renderWebGpuReference({ repoRoot, ...opts, seed: opts.seed ?? 0 })
        : opts.mode === "list-demos"
          ? Promise.resolve(loadAll3dDemoSpecs(repoRoot))
          : opts.mode === "show-spec"
            ? Promise.resolve(loadDemoCaptureSpec(repoRoot, opts.slug))
            : Promise.reject(
                new Error(
                  "Usage: capture-demo.js <capture-demo|render-reference|list-demos|show-spec> [flags]",
                ),
              );
  runner
    .then((result) => process.stdout.write(`${JSON.stringify(result, null, 2)}\n`))
    .catch((err) => {
      process.stderr.write(`${err?.stack || err}\n`);
      process.exitCode = 1;
    });
}
