// renderer-select.js — selects between WebGPUExecutor and WebGL2Executor at
// load time, handles URL overrides (?webgpu=0 / ?webgpu=1 / ?renderer=...),
// and exposes the active backend on the page for screenshots and bug reports.

import { flushAndAwaitFence } from "./gl-pace.js";
import { recordExecutor, wantsExecutorRecording } from "./executor-recorder.js";

const SOFTWARE_RE = /swiftshader|llvmpipe|software|warp|subzero/i;
const prewarmedWebGpu = new WeakSet();

/**
 * Parses URL query overrides for the 3D renderer backend.
 * Recognises `?webgpu=0` / `?webgpu=1` and `?renderer=webgl2` / `?renderer=webgpu`.
 * @param {string} [search]
 * @returns {"webgpu" | "webgl2" | "auto"}
 */
export function parseRendererOverride(search = undefined) {
  let raw = search;
  if (raw === undefined) {
    try {
      raw = typeof globalThis.location === "object" ? globalThis.location?.search ?? "" : "";
    } catch {
      raw = "";
    }
  }
  if (typeof raw !== "string" || raw.length === 0) return "auto";
  const params = new URLSearchParams(raw.startsWith("?") ? raw : `?${raw}`);
  const renderer = (params.get("renderer") ?? "").trim().toLowerCase();
  if (renderer === "webgl2" || renderer === "webgl") return "webgl2";
  if (renderer === "webgpu") return "webgpu";
  const webgpu = (params.get("webgpu") ?? "").trim().toLowerCase();
  if (webgpu === "0" || webgpu === "false" || webgpu === "off") return "webgl2";
  if (webgpu === "1" || webgpu === "true" || webgpu === "on") return "webgpu";
  return "auto";
}

/**
 * Reports whether an executor or WebGL2 rendering context is backed by a
 * software rasteriser (SwiftShader, llvmpipe, WARP, or a WebGPU fallback adapter).
 * @param {object | null | undefined} execOrGl
 * @returns {boolean}
 */
export function isSoftwareExecutor(execOrGl) {
  if (!execOrGl) return false;
  if (execOrGl.backend === "webgpu") {
    const info = execOrGl.adapterInfo ?? execOrGl.adapter?.info ?? null;
    if (info?.isFallbackAdapter) return true;
    const text = [info?.vendor, info?.architecture, info?.device, info?.description]
      .filter(Boolean)
      .join(" ");
    return SOFTWARE_RE.test(text);
  }
  const gl = execOrGl.gl ?? execOrGl;
  if (!gl || typeof gl.getParameter !== "function") return false;
  const dbg = gl.getExtension?.("WEBGL_debug_renderer_info");
  const name = String(
    (dbg && gl.getParameter?.(dbg.UNMASKED_RENDERER_WEBGL)) ||
      gl.getParameter?.(gl.RENDERER) ||
      "",
  );
  return SOFTWARE_RE.test(name);
}

/**
 * Formats a concise human-readable description of an executor's backend for
 * UI readouts, DOM dataset attributes, and bug reports.
 * @param {object | null | undefined} exec
 * @returns {{ backend: "webgpu" | "webgl2", label: string, software: boolean, detail: string }}
 */
export function describeRendererBackend(exec) {
  const software = isSoftwareExecutor(exec);
  if (exec?.backend === "webgpu") {
    const info = exec.adapterInfo ?? exec.adapter?.info ?? null;
    const parts = [info?.vendor, info?.architecture, info?.device, info?.description]
      .filter(Boolean);
    const detail = parts.join(" / ") || (software ? "WebGPU fallback adapter" : "WebGPU");
    return {
      backend: "webgpu",
      label: software ? "WebGPU (software)" : "WebGPU",
      software,
      detail,
    };
  }
  const gl = exec?.gl ?? null;
  let detail = software ? "WebGL2 software" : "WebGL2";
  if (gl && typeof gl.getParameter === "function") {
    const dbg = gl.getExtension?.("WEBGL_debug_renderer_info");
    const name = String(
      (dbg && gl.getParameter?.(dbg.UNMASKED_RENDERER_WEBGL)) ||
        gl.getParameter?.(gl.RENDERER) ||
        "",
    ).trim();
    if (name) detail = name;
  }
  return {
    backend: "webgl2",
    label: software ? "WebGL2 (software)" : "WebGL2",
    software,
    detail,
  };
}

/**
 * Records the active renderer backend on `doc.body.dataset` and, if present,
 * writes the concise label into `#r-renderer` (or `options.elementId`).
 * @param {Document | null | undefined} doc
 * @param {object | null | undefined} exec
 * @param {{ elementId?: string }} [options]
 */
export function exposeRendererBackend(doc, exec, { elementId = "r-renderer" } = {}) {
  const info = describeRendererBackend(exec);
  if (doc?.body?.dataset) {
    doc.body.dataset.renderer = info.backend;
    doc.body.dataset.rendererLabel = info.label;
    doc.body.dataset.rendererDetail = info.detail;
  }
  if (elementId && typeof doc?.getElementById === "function") {
    const el = doc.getElementById(elementId);
    if (el) el.textContent = info.label;
  }
  return info;
}

async function tryAcquireWebGpuAdapter(gpu, allowFallback) {
  if (!gpu || typeof gpu.requestAdapter !== "function") return null;
  let adapter = null;
  try {
    adapter = await gpu.requestAdapter({ powerPreference: "high-performance" });
  } catch {
    adapter = null;
  }
  if (adapter && !allowFallback && isSoftwareExecutor({ backend: "webgpu", adapter })) {
    adapter = null;
  }
  if (!adapter && allowFallback) {
    try {
      adapter = await gpu.requestAdapter({ forceFallbackAdapter: true });
    } catch {
      adapter = null;
    }
  }
  return adapter;
}

/**
 * Chooses and initializes the live 3D executor for `canvas`.
 * Prefers WebGPU when `navigator.gpu` yields an adapter (unless overridden via
 * `?webgpu=0` / `?renderer=webgl2` or `options.floatTargets === false`), and
 * falls back cleanly to WebGL2 without pre-acquiring a conflicting context.
 * @param {HTMLCanvasElement} canvas
 * @param {object} [options]
 */
export async function pickExecutor(canvas, options = {}) {
  const override = parseRendererOverride(options.search);
  const gpu = options.gpu !== undefined ? options.gpu : globalThis.navigator?.gpu;
  const forceWebGL = override === "webgl2" || options.floatTargets === false;
  const allowFallback = options.allowFallback ?? (override === "webgpu");
  const doc = options.document !== undefined ? options.document : globalThis.document;

  if (!forceWebGL && gpu) {
    const adapter = await tryAcquireWebGpuAdapter(gpu, allowFallback);
    if (adapter) {
      try {
        const requiredFeatures = [];
        for (const feat of [
          "timestamp-query",
          "texture-compression-bc",
          "texture-compression-etc2",
          "texture-compression-astc",
        ]) {
          if (adapter.features?.has?.(feat)) requiredFeatures.push(feat);
        }
        const device = await adapter.requestDevice(
          requiredFeatures.length > 0 ? { requiredFeatures } : undefined,
        );
        const mod = options.loadWebGPU
          ? await options.loadWebGPU()
          : await import("./webgpu-executor.js");
        const exec = await mod.WebGPUExecutor.create(canvas, adapter, device, options);
        exec.backend = "webgpu";
        const out = (options.record ?? wantsExecutorRecording(options.search))
          ? recordExecutor(exec)
          : exec;
        if (out !== exec && typeof globalThis !== "undefined") {
          globalThis.__simbiguityLastExecutor = out;
        }
        if (options.expose !== false) exposeRendererBackend(doc, out, options);
        return out;
      } catch (err) {
        if (options.strictWebGPU) throw err;
        // Fall through to WebGL2 if WebGPU device/context creation fails.
      }
    } else if (options.strictWebGPU) {
      throw new Error("WebGPU adapter unavailable");
    }
  }

  const webglAttrs = options.webglAttributes ?? {
    antialias: false,
    preserveDrawingBuffer: true,
  };
  const gl = options.gl ?? canvas?.getContext?.("webgl2", webglAttrs);
  const mod = options.loadWebGL2
    ? await options.loadWebGL2()
    : await import("./webgl2-executor.js");
  const exec = await mod.WebGL2Executor.create(gl, options);
  exec.backend = "webgl2";
  const out = (options.record ?? wantsExecutorRecording(options.search))
    ? recordExecutor(exec)
    : exec;
  if (out !== exec && typeof globalThis !== "undefined") {
    globalThis.__simbiguityLastExecutor = out;
  }
  if (options.expose !== false) exposeRendererBackend(doc, out, options);
  return out;
}

/**
 * Waits non-blockingly for queued GPU work on `exec` to complete on either
 * backend: `device.queue.onSubmittedWorkDone()` on WebGPU or
 * `flushAndAwaitFence(exec.gl)` on WebGL2, bounded by `opts.timeoutMs`.
 * @param {object | null | undefined} exec
 * @param {{ timeoutMs?: number, pollMs?: number }} [opts]
 * @returns {Promise<"signaled" | "timeout" | "lost" | "fallback">}
 */
export async function awaitExecutorIdle(exec, opts = {}) {
  if (!exec) return "fallback";
  const timeoutMs = opts.timeoutMs ?? 4200;
  const onDone = exec.device?.queue?.onSubmittedWorkDone;
  if (exec.backend === "webgpu" || (!exec.gl && typeof onDone === "function")) {
    if (typeof onDone !== "function") return "fallback";
    let timer = null;
    try {
      return await Promise.race([
        Promise.resolve(onDone.call(exec.device.queue)).then(() => "signaled"),
        new Promise((resolve) => {
          timer = setTimeout(() => resolve("timeout"), timeoutMs);
        }),
      ]);
    } finally {
      if (timer !== null) clearTimeout(timer);
    }
  }
  if (!exec.gl) return "fallback";
  return flushAndAwaitFence(exec.gl, opts);
}

/**
 * Backend-neutral shader/pipeline pre-warm helper.
 * On WebGL2 it compiles program `id` via `exec.getProgram(id)`; on WebGPU it
 * triggers `exec.prewarmPipelines?.()` at most once per executor instance.
 * @param {object | null | undefined} exec
 * @param {number} id
 */
export function prewarmProgram(exec, id) {
  if (!exec) return null;
  if (exec.backend === "webgpu" || typeof exec.getProgram !== "function") {
    if (typeof exec.prewarmPipelines === "function" && !prewarmedWebGpu.has(exec)) {
      prewarmedWebGpu.add(exec);
      return exec.prewarmPipelines();
    }
    return null;
  }
  return exec.getProgram(id);
}
