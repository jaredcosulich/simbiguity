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
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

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
  REFERENCE_HEIGHT,
  REFERENCE_SAMPLES,
  REFERENCE_WIDTH,
  encodeFloatImage,
} from "../../site/js/webgpu-photo-reference.js";

const MIME_TYPES = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".wasm": "application/wasm",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".frag": "text/plain; charset=utf-8",
  ".vert": "text/plain; charset=utf-8",
  ".wgsl": "text/plain; charset=utf-8",
  ".bin": "application/octet-stream",
  ".sbmesh": "application/octet-stream",
  ".sbtex": "application/octet-stream",
  ".txt": "text/plain; charset=utf-8",
});

/** Resolves MIME content-type for a static file path under `site/`. */
export function contentTypeForPath(filePath) {
  const ext = path.extname(filePath).toLowerCase();
  return MIME_TYPES[ext] || "application/octet-stream";
}

/**
 * Starts a local `127.0.0.1` HTTP server rooted at `siteDir` so headless
 * Chromium can load ES modules, WASM bundles, and WebGL2/WebGPU shaders on a
 * secure origin without path traversal outside `siteDir`.
 */
export async function startSiteServer(siteDir) {
  const root = path.resolve(siteDir);
  const server = http.createServer((req, res) => {
    const rawPath = decodeURIComponent((req.url || "/").split("?")[0]);
    let rel = rawPath.replace(/^\/+/, "");
    if (!rel || rel.endsWith("/")) rel += "index.html";
    const full = path.resolve(root, rel);
    if (!full.startsWith(root + path.sep) && full !== root) {
      res.writeHead(403, { "Content-Type": "text/plain" });
      res.end("Forbidden");
      return;
    }
    if (!fs.existsSync(full) || fs.statSync(full).isDirectory()) {
      res.writeHead(404, { "Content-Type": "text/plain" });
      res.end(`Not found: ${rawPath}`);
      return;
    }
    res.writeHead(200, {
      "Content-Type": contentTypeForPath(full),
      "Cache-Control": "no-store",
    });
    fs.createReadStream(full).pipe(res);
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const addr = server.address();
  return {
    port: addr.port,
    origin: `http://127.0.0.1:${addr.port}`,
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}

/** Encodes a `Uint8Array` to base64 in chunks to avoid call-stack limits. */
export function bytesToBase64(bytes) {
  return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString("base64");
}

/** Builds the canonical demo URL on `origin` with optional query and `#hash`. */
export function buildDemoCaptureUrl(origin, slug, hash = "", renderer = "webgl2") {
  const cleanHash = hash && !hash.startsWith("#") ? `#${hash}` : (hash || "");
  const query = renderer === "webgpu" ? "?embed&webgpu=1" : "?embed";
  return `${origin}/demos/${slug}/${query}${cleanHash}`;
}

/** Browser-side frame waiter and pre-tonemap HDR + tonemapped RGBA8 + still-frame reader. */
export async function readDemoFramesInPage({ settleFrames = 8, stabilityFrames = 3 }) {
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

/**
 * Captures a flagship demo's live GPU output (WebGL2 or WebGPU ReSTIR GI) in
 * headless Chromium: pre-tonemap linear HDR (`SBF3`), tone-mapped RGBA8, and
 * `stabilityFrames` consecutive still frames after TAA/GI settles.
 */
export async function captureDemoGpuFrame({
  repoRoot = process.cwd(),
  slug,
  hash = "",
  renderer = "webgl2",
  width = REFERENCE_WIDTH,
  height = REFERENCE_HEIGHT,
  settleFrames = 8,
  stabilityFrames = 3,
  outDir = null,
  timeoutMs = 120_000,
}) {
  if (!slug) throw new Error("captureDemoGpuFrame requires a demo slug");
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
      await page.goto(buildDemoCaptureUrl(srv.origin, slug, hash, renderer), { waitUntil: "domcontentloaded" });
      await page.addStyleTag({
        content: "html,body{margin:0!important;padding:0!important;overflow:hidden!important}#view{position:fixed!important;inset:0!important;width:100vw!important;height:100vh!important;aspect-ratio:auto!important;border-radius:0!important}",
      });
      const res = await page.evaluate(readDemoFramesInPage, { settleFrames, stabilityFrames });
      if (!res?.ok) {
        throw new Error(`GPU capture failed for ${slug}: ${res?.error || "unknown error"}`);
      }
      const rgbaBytes = Buffer.from(res.tonemappedBase64, "base64");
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
  const siteJs = path.join(repoRoot, "site/js");
  const routes = {
    "/scene.bin": { contentType: "application/octet-stream", body: fs.readFileSync(sceneBinPath) },
    "/meta.json": { contentType: "application/json; charset=utf-8", body: fs.readFileSync(metaJsonPath, "utf8") },
    "/js/webgpu-photo.js": { contentType: "application/javascript; charset=utf-8", body: fs.readFileSync(path.join(siteJs, "webgpu-photo.js"), "utf8") },
    "/js/webgpu-photo-layout.js": { contentType: "application/javascript; charset=utf-8", body: fs.readFileSync(path.join(siteJs, "webgpu-photo-layout.js"), "utf8") },
    "/js/webgpu-photo-session.js": { contentType: "application/javascript; charset=utf-8", body: fs.readFileSync(path.join(siteJs, "webgpu-photo-session.js"), "utf8") },
    "/js/webgpu-photo-reference.js": { contentType: "application/javascript; charset=utf-8", body: fs.readFileSync(path.join(siteJs, "webgpu-photo-reference.js"), "utf8") },
    "/js/shaders/pathtrace.wgsl": { contentType: "text/plain; charset=utf-8", body: fs.readFileSync(path.join(siteJs, "shaders/pathtrace.wgsl"), "utf8") },
  };
  const browserRes = await runInWebGPUBrowser(
    executeWebGpuReferenceInPage,
    { width, height, samples, seed },
    { repoRoot, routes, timeoutMs },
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
    hash: "",
    renderer: "webgl2",
    width: REFERENCE_WIDTH,
    height: REFERENCE_HEIGHT,
    samples: REFERENCE_SAMPLES,
    seed: 0,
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
    else if (a === "--renderer") opts.renderer = argv[++i];
    else if (a === "--width") opts.width = Number(argv[++i]);
    else if (a === "--height") opts.height = Number(argv[++i]);
    else if (a === "--samples") opts.samples = Number(argv[++i]);
    else if (a === "--seed") opts.seed = Number(argv[++i]);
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
        ? renderWebGpuReference({ repoRoot, ...opts })
        : Promise.reject(new Error("Usage: capture-demo.js <capture-demo|render-reference> [flags]"));
  runner
    .then((result) => process.stdout.write(`${JSON.stringify(result, null, 2)}\n`))
    .catch((err) => {
      process.stderr.write(`${err?.stack || err}\n`);
      process.exitCode = 1;
    });
}
