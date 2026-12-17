// clouds-bench.js — Headless Chromium Dawn & WebGL2 runner for volumetric cloud
// renderer parity (WebGPU vs WebGL2 FLIP across frame 0 full-march and frame 1
// temporal 2x2 checkerboard reprojection) and 1080p half-res cloud pass timing.

import path from "node:path";

import { runInWebGPUBrowser } from "../webgpu-prototype/webgpu-harness.js";
import { computeFlipRgba } from "./flip-metric.js";
import { startSiteServer } from "./wgsl-runner.js";

/** Returns true when a WebGPU adapter info record describes a software/CPU fallback renderer. */
export function isSoftwareAdapterInfo(info) {
  if (!info) return true;
  if (info.isFallbackAdapter) return true;
  const desc = `${info.vendor || ""} ${info.architecture || ""} ${info.device || ""} ${info.description || ""}`;
  return /swiftshader|llvmpipe|lavapipe|warp|software|cpu/i.test(desc);
}

/** Browser-side helper rendering frame 0 (full march) and frame 1 (temporal checkerboard) of the weather sky scene. */
async function renderCloudsOnBackendInPage(cfg) {
  const { origin, backend, width, height, benchWidth, benchHeight } = cfg;
  const { loadCircuit3D } = await import(`${origin}/js/simbiguity-render.js`);
  const mod = await loadCircuit3D(`${origin}/pkg/simbiguity_render_wasm.wasm`);

  const toBase64 = (bytes) => {
    let s = "";
    for (let i = 0; i < bytes.length; i += 8192) s += String.fromCharCode(...bytes.subarray(i, i + 8192));
    return btoa(s);
  };

  const makeExecutor = async (w, h) => {
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    document.body.appendChild(canvas);
    const gpuErrors = [];
    let adapterInfo = null;
    if (backend === "webgpu") {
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
            device: adapter.info.device || "",
            description: adapter.info.description || "",
            isFallbackAdapter: Boolean(adapter.info.isFallbackAdapter),
          }
        : null;
      const { WebGPUExecutor } = await import(`${origin}/js/webgpu-executor.js`);
      const exec = await WebGPUExecutor.create(canvas, adapter, device);
      return { ok: true, canvas, exec, gl: null, gpuErrors, adapterInfo };
    }
    const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
    if (!gl) return { ok: false, error: "WebGL2 unavailable" };
    const { WebGL2Executor } = await import(`${origin}/js/webgl2-executor.js`);
    const exec = await WebGL2Executor.create(gl);
    return { ok: true, canvas, exec, gl, gpuErrors, adapterInfo };
  };

  const readCanvasRgba = async (exec, gl, w, h) => {
    if (backend === "webgpu") {
      const tex = exec.context.getCurrentTexture();
      const bpr = Math.ceil((w * 4) / 256) * 256;
      const readBuf = exec.device.createBuffer({
        size: bpr * h,
        usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
      });
      const enc = exec.device.createCommandEncoder();
      enc.copyTextureToBuffer({ texture: tex }, { buffer: readBuf, bytesPerRow: bpr }, [w, h, 1]);
      exec.device.queue.submit([enc.finish()]);
      await readBuf.mapAsync(GPUMapMode.READ);
      const mapped = new Uint8Array(readBuf.getMappedRange());
      const rgba = new Uint8Array(w * h * 4);
      const isBgra = exec.format === "bgra8unorm";
      for (let y = 0; y < h; y++) {
        const srcRow = y * bpr;
        const dstRow = y * w * 4;
        for (let x = 0; x < w; x++) {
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
      return rgba;
    }
    gl.finish();
    const raw = new Uint8Array(w * h * 4);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, raw);
    const rgba = new Uint8Array(w * h * 4);
    const rowBytes = w * 4;
    for (let y = 0; y < h; y++) {
      rgba.set(raw.subarray((h - 1 - y) * rowBytes, (h - y) * rowBytes), y * rowBytes);
    }
    return rgba;
  };

  const uploadWeatherResources = (exec, view) => {
    for (const m of view.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface ?? null, m.lightmapUvs ?? null);
    }
    const vol = view.cloudVolume();
    if (vol) exec.uploadVolume(0, vol.size, vol.size, vol.size, vol.data, true);
  };

  const setup = await makeExecutor(width, height);
  if (!setup.ok) return setup;
  const { exec, gl, gpuErrors, adapterInfo } = setup;

  const view = new mod.Weather({ sky: "seeded", hour: 13.5 });
  view.setView("sky");
  uploadWeatherResources(exec, view);

  const w0 = view.frame(width, height);
  exec.execute(w0);
  const frame0 = await readCanvasRgba(exec, gl, width, height);

  const w1 = view.frame(width, height);
  exec.execute(w1);
  const frame1 = await readCanvasRgba(exec, gl, width, height);

  let bench = null;
  if (backend === "webgpu" && benchWidth > 0 && benchHeight > 0) {
    setup.canvas.width = benchWidth;
    setup.canvas.height = benchHeight;
    const warmWords = view.frame(benchWidth, benchHeight);
    exec.execute(warmWords);
    await exec.device.queue.onSubmittedWorkDone();

    const steadyWords = view.frame(benchWidth, benchHeight);
    const t0 = performance.now();
    exec.execute(steadyWords);
    await exec.device.queue.onSubmittedWorkDone();
    const wallMs = performance.now() - t0;
    bench = {
      width: benchWidth,
      height: benchHeight,
      cloudWidth: Math.max(1, benchWidth >> 1),
      cloudHeight: Math.max(1, benchHeight >> 1),
      wallMs,
      gpuMs: exec.lastGpuMs(),
    };
  }

  view.free();
  exec.destroy?.();
  return {
    ok: gpuErrors.length === 0,
    gpuErrors,
    adapterInfo,
    frame0Base64: toBase64(frame0),
    frame1Base64: toBase64(frame1),
    bench,
  };
}

/**
 * Renders the volumetric weather sky scene through both WebGPU and WebGL2
 * across frame 0 (full march) and frame 1 (2x2 checkerboard reprojection),
 * returning Andersson FLIP scores plus an advisory 1080p half-res cloud timing.
 */
export async function runCloudsParityAndCostInBrowser({
  repoRoot,
  width = 160,
  height = 100,
  benchWidth = 1920,
  benchHeight = 1080,
} = {}) {
  const srv = await startSiteServer(path.join(repoRoot, "site"));
  try {
    const wgpuRes = await runInWebGPUBrowser(
      renderCloudsOnBackendInPage,
      { origin: srv.origin, backend: "webgpu", width, height, benchWidth, benchHeight },
      { repoRoot, timeoutMs: 180_000 },
    );
    if (!wgpuRes.available) return { available: false, reason: wgpuRes.reason };
    if (!wgpuRes.value?.ok) {
      throw new Error(`WebGPU clouds render failed: ${wgpuRes.value?.error || wgpuRes.value?.gpuErrors?.join("; ")}`);
    }

    const glRes = await runInWebGPUBrowser(
      renderCloudsOnBackendInPage,
      { origin: srv.origin, backend: "webgl2", width, height, benchWidth: 0, benchHeight: 0 },
      { repoRoot, timeoutMs: 120_000 },
    );
    if (!glRes.available || !glRes.value?.ok) {
      throw new Error(`WebGL2 clouds render failed: ${glRes.value?.error || glRes.reason}`);
    }

    const f0 = computeFlipRgba(
      Buffer.from(glRes.value.frame0Base64, "base64"),
      Buffer.from(wgpuRes.value.frame0Base64, "base64"),
      width,
      height,
    );
    const f1 = computeFlipRgba(
      Buffer.from(glRes.value.frame1Base64, "base64"),
      Buffer.from(wgpuRes.value.frame1Base64, "base64"),
      width,
      height,
    );
    return {
      available: true,
      adapterInfo: wgpuRes.value.adapterInfo,
      software: isSoftwareAdapterInfo(wgpuRes.value.adapterInfo),
      frame0: f0,
      frame1: f1,
      bench: wgpuRes.value.bench,
    };
  } finally {
    await srv.close();
  }
}
