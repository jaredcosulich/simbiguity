// wgsl-runner.js — headless Chromium Dawn test driver for:
//   1. Compiling all 34 WGSL shaders and creating all 30 GPURenderPipelines
//   2. Rendering flagship demos through WebGL2Executor and WebGPUExecutor on
//      identical Rust command buffers and measuring FLIP via flip-metric.js
//   3. Verifying live demo fallback (no navigator.gpu) and URL overrides.

import fs from "node:fs";
import http from "node:http";
import path from "node:path";

import {
  WEBGPU_HEADLESS_ARGS,
  runInWebGPUBrowser,
} from "../webgpu-prototype/webgpu-harness.js";
import { loadPlaywright } from "./webgl2-harness.js";
import { withChromiumLock } from "../browser-bench/chromium-lock.js";
import { computeFlipRgba } from "./flip-metric.js";
import { WGSL_PROGRAMS } from "../../site/js/wgpu-pipelines.js";

const MIME = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".wgsl": "text/plain; charset=utf-8",
  ".vert": "text/plain; charset=utf-8",
  ".frag": "text/plain; charset=utf-8",
  ".wasm": "application/wasm",
  ".sbbake": "application/octet-stream",
  ".json": "application/json; charset=utf-8",
  ".png": "image/png",
  ".css": "text/css; charset=utf-8",
});

/** Starts a local static HTTP server serving `siteDir` on `127.0.0.1:0` with CORS enabled. */
export async function startSiteServer(siteDir) {
  const root = path.resolve(siteDir);
  const server = http.createServer((req, res) => {
    const clean = decodeURIComponent((req.url || "/").split("?")[0]);
    const rel = clean === "/" || clean.endsWith("/") ? `${clean.replace(/^\/+/, "")}index.html` : clean.replace(/^\/+/, "");
    const target = path.resolve(root, rel);
    if (!target.startsWith(root) || !fs.existsSync(target) || fs.statSync(target).isDirectory()) {
      res.writeHead(404, { "Content-Type": "text/plain", "Access-Control-Allow-Origin": "*" });
      res.end(`Not found: ${clean}`);
      return;
    }
    const ext = path.extname(target).toLowerCase();
    res.writeHead(200, {
      "Content-Type": MIME[ext] || "application/octet-stream",
      "Cache-Control": "no-store",
      "Access-Control-Allow-Origin": "*",
    });
    res.end(fs.readFileSync(target));
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const addr = server.address();
  return {
    origin: `http://127.0.0.1:${addr.port}`,
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}

/**
 * Compiles all 34 WGSL shaders and builds all 30 GPURenderPipelines in real
 * headless Chromium Dawn, returning any compilation or validation errors.
 */
export async function verifyAllWgslPipelinesInBrowser(repoRoot) {
  const siteDir = path.join(repoRoot, "site");
  const routes = {};
  for (const name of [...new Set(WGSL_PROGRAMS.flat())]) {
    routes[`/js/shaders/wgsl/${name}`] = {
      contentType: "text/plain; charset=utf-8",
      body: fs.readFileSync(path.join(siteDir, "js/shaders/wgsl", name), "utf8"),
    };
  }
  for (const jsFile of [
    "command-decode.js",
    "gpu-timer.js",
    "render-scale.js",
    "frame-pacer.js",
    "gpu-timer.js",
    "wgpu-uniforms.js",
    "wgpu-texture-pack.js",
    "wgpu-resources.js",
    "wgpu-pipelines.js",
    "wgpu-bindgroups.js",
    "wgpu-dispatch-resources.js",
    "wgpu-dispatch.js",
    "wgpu-readback.js",
    "webgpu-photo-layout.js",
    "wgpu-restir-gi-layout.js",
    "wgpu-restir-gi-state.js",
    "wgpu-restir-gi-passes.js",
    "wgpu-restir-gi.js",
    "webgpu-executor.js",
  ]) {
    routes[`/js/${jsFile}`] = {
      contentType: "application/javascript; charset=utf-8",
      body: fs.readFileSync(path.join(siteDir, "js", jsFile), "utf8"),
    };
  }

  return runInWebGPUBrowser(
    async () => {
      if (!navigator.gpu) return { ok: false, error: "navigator.gpu unavailable" };
      const adapter =
        (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
        (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
      if (!adapter) return { ok: false, error: "adapter unavailable" };
      const device = await adapter.requestDevice();
      const validationErrors = [];
      device.addEventListener("uncapturederror", (ev) => {
        validationErrors.push(ev.error?.message || String(ev.error));
      });
      device.pushErrorScope("validation");

      const { WGSL_PROGRAMS, WGPU_PASS_PROGRAMS, getOrCompileModule, getOrCreatePipeline } =
        await import("/js/wgpu-pipelines.js");
      const { WebGPUExecutor } = await import("/js/webgpu-executor.js");

      const canvas = document.createElement("canvas");
      canvas.width = 64;
      canvas.height = 64;
      const exec = await WebGPUExecutor.create(canvas, adapter, device, {
        shaderBaseUrl: `${location.origin}/js/webgpu-executor.js`,
        verifyShaders: false,
      });

      const shaderErrors = [];
      const names = [...new Set(WGSL_PROGRAMS.flat())];
      const compiled = names.map((name) => ({
        name,
        mod: getOrCompileModule(device, exec.modules, exec.sources, name),
      }));
      const infos = await Promise.all(compiled.map(({ mod }) => mod.getCompilationInfo()));
      for (let i = 0; i < compiled.length; i++) {
        const { name } = compiled[i];
        for (const msg of infos[i].messages) {
          if (msg.type === "error") {
            shaderErrors.push(`${name}:${msg.lineNum}:${msg.linePos} ${msg.message}`);
          }
        }
      }

      if (shaderErrors.length === 0) {
        for (let id = 0; id < WGSL_PROGRAMS.length; id++) {
          const isPass = WGPU_PASS_PROGRAMS.has(id);
          const isDepth = id === 8 || id === 29;
          const isVel = id === 28;
          const spec = isDepth
            ? { colorFormat: "r32float", colorCount: 1, hasDepth: true }
            : isPass || isVel
              ? { colorFormat: id === 7 ? exec.format : "rgba16float", colorCount: 1, hasDepth: false }
              : { colorFormat: "rgba16float", colorCount: 4, hasDepth: true };
          getOrCreatePipeline(exec, id, spec, {
            blendMode: 0,
            depthTest: !isPass,
            depthWrite: !isPass,
            cullMode: 0,
          });
        }
      }

      const scopeErr = await device.popErrorScope();
      if (scopeErr) validationErrors.push(scopeErr.message);
      exec.destroy();
      return {
        ok: shaderErrors.length === 0 && validationErrors.length === 0,
        shaderCount: names.length,
        pipelineCount: WGSL_PROGRAMS.length,
        shaderErrors,
        validationErrors,
        adapter: adapter.info
          ? {
              vendor: adapter.info.vendor || "",
              architecture: adapter.info.architecture || "",
              isFallbackAdapter: Boolean(adapter.info.isFallbackAdapter),
            }
          : null,
      };
    },
    {},
    { repoRoot, routes, timeoutMs: 240_000 },
  );
}

/** Browser-side page function rendering a list of demos on either `"webgpu"` or `"webgl2"`. */
async function renderDemosOnBackendInPage(cfg) {
  const origin = cfg.origin;
  const loadDemoView = async (slug) => {
    if (slug === "walk") {
      const { loadWalk } = await import(`${origin}/js/engines/walk.js`);
      const { Walk } = await loadWalk(`${origin}/pkg/simbiguity_walk_wasm.wasm`);
      return new Walk();
    }
    if (slug === "house") {
      const { loadHouse } = await import(`${origin}/js/engines/house.js`);
      const { House } = await loadHouse(`${origin}/pkg/simbiguity_house_wasm.wasm`);
      return new House();
    }
    if (slug === "circuit-3d") {
      const { loadCircuitsView } = await import(`${origin}/js/engines/circuits-view.js`);
      const { Circuit3D } = await loadCircuitsView(`${origin}/pkg/simbiguity_circuits_view_wasm.wasm`);
      const v = new Circuit3D({ volts: 9, closed: true });
      v.seek(0.25);
      return v;
    }
    const { loadRender } = await import(`${origin}/js/engines/render.js`);
    const mod = await loadRender(`${origin}/pkg/simbiguity_render_wasm.wasm`);
    if (slug === "flagship-room") return new mod.Flagship({ preset: "noon", mode: "room", seed: 101 });
    if (slug === "flagship-room-lamplight") return new mod.Flagship({ preset: "lamplight", mode: "room", seed: 101 });
    if (slug === "materials") return new mod.Materials({ mode: "grid" });
    if (slug === "shadows") return new mod.Shadows({ room: 0, sizeIdx: 1 });
    if (slug === "indirect") return new mod.Indirect({ shot: 0, effects: 3 });
    if (slug === "camera") return new mod.Camera({ daylight: true, bloom: true });
    throw new Error(`Unknown demo slug: ${slug}`);
  };

  const toBase64 = (bytes) => {
    let s = "";
    for (let i = 0; i < bytes.length; i += 8192) s += String.fromCharCode(...bytes.subarray(i, i + 8192));
    return btoa(s);
  };

  const canvas = document.createElement("canvas");
  canvas.width = cfg.width;
  canvas.height = cfg.height;
  document.body.appendChild(canvas);

  let exec;
  let gl = null;
  const gpuErrors = [];
  let adapterInfo = null;
  if (cfg.backend === "webgpu") {
    if (!navigator.gpu) return { ok: false, error: "navigator.gpu unavailable" };
    const adapter =
      (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
      (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
    if (!adapter) return { ok: false, error: "WebGPU adapter unavailable" };
    const hasTs = adapter.features.has("timestamp-query");
    const device = await adapter.requestDevice(hasTs ? { requiredFeatures: ["timestamp-query"] } : undefined);
    device.addEventListener("uncapturederror", (ev) => {
      gpuErrors.push(ev.error?.message || String(ev.error));
    });
    adapterInfo = adapter.info
      ? {
          vendor: adapter.info.vendor || "",
          architecture: adapter.info.architecture || "",
          isFallbackAdapter: Boolean(adapter.info.isFallbackAdapter),
        }
      : null;
    const { WebGPUExecutor } = await import(`${origin}/js/webgpu-executor.js`);
    exec = await WebGPUExecutor.create(canvas, adapter, device);
  } else {
    gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
    if (!gl) return { ok: false, error: "WebGL2 unavailable" };
    const { WebGL2Executor } = await import(`${origin}/js/webgl2-executor.js`);
    exec = await WebGL2Executor.create(gl);
  }

  const frames = {};
  for (const slug of cfg.demos) {
    const view = await loadDemoView(slug);
    for (const m of view.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface ?? null, m.lightmapUvs ?? null);
    }
    if (typeof view.textures === "function") {
      for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
    const words = view.frame(cfg.width, cfg.height);
    const t0 = performance.now();
    let rgba;
    if (cfg.backend === "webgpu") {
      exec.execute(words);
      const tex = exec.context.getCurrentTexture();
      const bpr = Math.ceil((cfg.width * 4) / 256) * 256;
      const readBuf = exec.device.createBuffer({
        size: bpr * cfg.height,
        usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
      });
      const enc = exec.device.createCommandEncoder();
      enc.copyTextureToBuffer({ texture: tex }, { buffer: readBuf, bytesPerRow: bpr }, [cfg.width, cfg.height, 1]);
      exec.device.queue.submit([enc.finish()]);
      await readBuf.mapAsync(GPUMapMode.READ);
      const mapped = new Uint8Array(readBuf.getMappedRange());
      rgba = new Uint8Array(cfg.width * cfg.height * 4);
      const isBgra = exec.format === "bgra8unorm";
      for (let y = 0; y < cfg.height; y++) {
        const srcRow = y * bpr;
        const dstRow = y * cfg.width * 4;
        for (let x = 0; x < cfg.width; x++) {
          const s = srcRow + x * 4;
          const d = dstRow + x * 4;
          rgba[d] = isBgra ? mapped[s + 2] : mapped[s];
          rgba[d + 1] = mapped[s + 1];
          rgba[d + 2] = isBgra ? mapped[s] : mapped[s + 2];
          rgba[d + 3] = mapped[s + 3];
        }
      }
      readBuf.unmap();
      readBuf.destroy();
    } else {
      exec.execute(words);
      gl.finish();
      const raw = new Uint8Array(cfg.width * cfg.height * 4);
      gl.readPixels(0, 0, cfg.width, cfg.height, gl.RGBA, gl.UNSIGNED_BYTE, raw);
      rgba = new Uint8Array(cfg.width * cfg.height * 4);
      const rowBytes = cfg.width * 4;
      for (let y = 0; y < cfg.height; y++) {
        rgba.set(raw.subarray((cfg.height - 1 - y) * rowBytes, (cfg.height - y) * rowBytes), y * rowBytes);
      }
    }
    frames[slug] = { rgbaBase64: toBase64(rgba), wallMs: performance.now() - t0, gpuMs: exec.lastGpuMs() };
    view.free?.();
  }
  exec.destroy?.();
  return { ok: gpuErrors.length === 0, gpuErrors, adapterInfo, frames };
}

/**
 * Renders canonical 3D demos through WebGPUExecutor and WebGL2Executor on
 * identical Rust WASM command streams and computes Andersson FLIP per demo.
 */
export async function compareFlagshipDemosWebGpuVsWebGl2({
  repoRoot,
  demos = ["flagship-room", "materials", "shadows", "indirect", "camera", "circuit-3d", "walk", "house"],
  width = 160,
  height = 100,
} = {}) {
  const srv = await startSiteServer(path.join(repoRoot, "site"));
  try {
    const wgpuRes = await runInWebGPUBrowser(
      renderDemosOnBackendInPage,
      { origin: srv.origin, backend: "webgpu", demos, width, height },
      { repoRoot, timeoutMs: 240_000 },
    );
    if (!wgpuRes.available) return { available: false, reason: wgpuRes.reason };
    if (!wgpuRes.value?.ok) {
      throw new Error(`WebGPU demo render failed: ${wgpuRes.value?.error || wgpuRes.value?.gpuErrors?.join("; ")}`);
    }

    const glRes = await runInWebGPUBrowser(
      renderDemosOnBackendInPage,
      { origin: srv.origin, backend: "webgl2", demos, width, height },
      { repoRoot, timeoutMs: 240_000 },
    );
    if (!glRes.available || !glRes.value?.ok) {
      throw new Error(`WebGL2 reference render failed: ${glRes.value?.error || glRes.reason}`);
    }

    const scores = {};
    for (const slug of demos) {
      const refBuf = Buffer.from(glRes.value.frames[slug].rgbaBase64, "base64");
      const gpuBuf = Buffer.from(wgpuRes.value.frames[slug].rgbaBase64, "base64");
      scores[slug] = {
        ...computeFlipRgba(refBuf, gpuBuf, width, height),
        wallMs: wgpuRes.value.frames[slug].wallMs,
        gpuMs: wgpuRes.value.frames[slug].gpuMs,
      };
    }
    return { available: true, adapterInfo: wgpuRes.value.adapterInfo, width, height, scores };
  } finally {
    await srv.close();
  }
}

/**
 * Loads a real demo page in headless Chromium under three modes:
 *   1. `webgpu=1` override
 *   2. `webgpu=0` override
 *   3. `navigator.gpu` absent (automatic WebGL2 fallback)
 * Verifying `document.body.dataset.renderer`, `#r-renderer`, and zero fatal errors.
 */
export async function checkDemoFallbackAndOverrides({
  repoRoot,
  demoPath = "/demos/flagship-room/",
} = {}) {
  const pw = loadPlaywright(repoRoot);
  if (!pw) return { available: false, reason: "Playwright not installed" };
  return withChromiumLock("shared", async () => {
    const srv = await startSiteServer(path.join(repoRoot, "site"));
    const browser = await pw.chromium.launch({ headless: true, args: [...WEBGPU_HEADLESS_ARGS] });
    try {
      const runCase = async (query, hideGpu) => {
        const context = await browser.newContext({ viewport: { width: 640, height: 400 } });
        if (hideGpu) {
          await context.addInitScript(() => {
            Object.defineProperty(navigator, "gpu", { value: undefined, configurable: true });
          });
        }
        const page = await context.newPage();
        const pageErrors = [];
        const consoleErrors = [];
        page.on("pageerror", (err) => pageErrors.push(err.message));
        page.on("console", (msg) => {
          if (msg.type() === "error") consoleErrors.push(msg.text());
        });
        await page.goto(`${srv.origin}${demoPath}${query}`, { waitUntil: "domcontentloaded" });
        try {
          await page.waitForFunction(
            () => Boolean(document.body.dataset.renderer) && document.body.dataset.renderer !== "",
            null,
            { timeout: 60_000 },
          );
        } catch (err) {
          const notice = await page.evaluate(() => document.getElementById("notice")?.textContent || "");
          throw new Error(
            `${err.message} (query=${query} hideGpu=${hideGpu} notice=${JSON.stringify(notice)} pageErrors=${JSON.stringify(pageErrors)} consoleErrors=${JSON.stringify(consoleErrors)})`,
          );
        }
        await page.waitForTimeout(300);
        const info = await page.evaluate(() => ({
          renderer: document.body.dataset.renderer || "",
          rendererLabel: document.getElementById("r-renderer")?.textContent?.trim() || "",
          canvasW: document.querySelector("canvas")?.width || 0,
          canvasH: document.querySelector("canvas")?.height || 0,
        }));
        await context.close();
        const rendered =
          info.renderer !== "" && info.canvasW > 0 && info.canvasH > 0 && pageErrors.length === 0 ? 1 : 0;
        return { ...info, pageErrors, rendered };
      };
      return {
        available: true,
        forcedWebGpu: await runCase("?webgpu=1", false),
        forcedWebGl2: await runCase("?webgpu=0", false),
        fallbackNoGpu: await runCase("", true),
      };
    } finally {
      await browser.close();
      await srv.close();
    }
  });
}
