// gpu-sim.js — Shared WebGPU compute facade for high-resolution live grid
// simulations: URL override parsing, device acquisition with clean CPU
// fallback, DOM path reporting, and re-exports of the host, buffer primitives,
// and five engine drivers.

const SOFTWARE_ADAPTER_RE = /swiftshader|llvmpipe|software|warp|subzero/i;

/**
 * Parses URL query & hash overrides for the simulation compute path:
 *   - `?sim=gpu` / `#sim=gpu` / `#gpu=1` -> force GPU (allows fallback adapter)
 *   - `?sim=cpu` / `#sim=cpu` / `#gpu=0` / `?webgpu=0` -> force CPU WASM engine
 *   - `#res=512` / `?res=1024` -> requested grid resolution
 *   - `#compare=1` -> side-by-side GPU vs CPU comparison mode
 */
export function parseSimOverride(search = undefined, hash = undefined) {
  let rawSearch = search;
  let rawHash = hash;
  if (rawSearch === undefined) {
    try {
      rawSearch = typeof globalThis.location === "object" ? globalThis.location?.search ?? "" : "";
    } catch {
      rawSearch = "";
    }
  }
  if (rawHash === undefined) {
    try {
      rawHash = typeof globalThis.location === "object" ? globalThis.location?.hash ?? "" : "";
    } catch {
      rawHash = "";
    }
  }
  const q = new URLSearchParams(String(rawSearch || "").replace(/^\?/, ""));
  const h = new URLSearchParams(String(rawHash || "").replace(/^#/, ""));
  const pick = (key) => h.get(key) ?? q.get(key);

  let mode = "auto";
  const sim = (pick("sim") ?? "").trim().toLowerCase();
  const gpuFlag = (pick("gpu") ?? "").trim().toLowerCase();
  const webgpu = (q.get("webgpu") ?? h.get("webgpu") ?? "").trim().toLowerCase();
  const renderer = (q.get("renderer") ?? "").trim().toLowerCase();

  if (
    sim === "cpu" ||
    gpuFlag === "0" ||
    gpuFlag === "false" ||
    webgpu === "0" ||
    webgpu === "false" ||
    renderer === "webgl2"
  ) {
    mode = "cpu";
  } else if (sim === "gpu" || gpuFlag === "1" || gpuFlag === "true" || webgpu === "1") {
    mode = "gpu";
  }

  const rawRes = Number.parseInt(pick("res") ?? "", 10);
  const resolution = Number.isFinite(rawRes) && rawRes >= 16 && rawRes <= 2048 ? rawRes : null;
  const compare = pick("compare") === "1" || pick("compare") === "true";

  return { mode, resolution, compare };
}

/** Reports whether a WebGPU adapter info record describes a software fallback. */
export function isSoftwareAdapterInfo(info) {
  if (!info) return false;
  if (info.isFallbackAdapter) return true;
  const text = [info.vendor, info.architecture, info.device, info.description].filter(Boolean).join(" ");
  return SOFTWARE_ADAPTER_RE.test(text);
}

/**
 * Acquires a WebGPU compute context, preferring to share the `GPUDevice`
 * already owned by a `WebGPUExecutor` so compute storage textures hand off to
 * rendering with zero CPU readback. Falls back cleanly to `{ backend: "cpu" }`
 * when WebGPU is missing, disabled via URL override, or device creation fails.
 */
export async function acquireGpuSimContext({
  exec = null,
  gpu = undefined,
  allowFallback = false,
  search = undefined,
  hash = undefined,
} = {}) {
  const override = parseSimOverride(search, hash);
  if (override.mode === "cpu") {
    return {
      backend: "cpu",
      sharedDevice: false,
      device: null,
      adapter: null,
      adapterInfo: null,
      software: false,
      fallbackReason: "CPU simulation forced by URL parameter",
      override,
    };
  }

  // Fast path: share the exact WebGPU device already created by WebGPUExecutor.
  if (exec?.backend === "webgpu" && exec.device) {
    const adapterInfo = exec.adapterInfo ?? exec.adapter?.info ?? null;
    const software = isSoftwareAdapterInfo(adapterInfo);
    const permitFallback = allowFallback || override.mode === "gpu";
    if (software && !permitFallback) {
      return {
        backend: "cpu",
        sharedDevice: false,
        device: null,
        adapter: null,
        adapterInfo,
        software: true,
        fallbackReason: "Software WebGPU adapter; using CPU engine",
        override,
      };
    }
    return {
      backend: "gpu",
      sharedDevice: true,
      device: exec.device,
      adapter: exec.adapter ?? null,
      adapterInfo,
      software,
      fallbackReason: null,
      override,
    };
  }

  const navGpu = gpu !== undefined ? gpu : globalThis.navigator?.gpu;
  if (!navGpu || typeof navGpu.requestAdapter !== "function") {
    return {
      backend: "cpu",
      sharedDevice: false,
      device: null,
      adapter: null,
      adapterInfo: null,
      software: false,
      fallbackReason: "WebGPU unavailable in this browser",
      override,
    };
  }

  const permitFallback = allowFallback || override.mode === "gpu";
  let adapter = null;
  try {
    adapter = await navGpu.requestAdapter({ powerPreference: "high-performance" });
  } catch {
    adapter = null;
  }
  if (!adapter && permitFallback) {
    try {
      adapter = await navGpu.requestAdapter({ forceFallbackAdapter: true });
    } catch {
      adapter = null;
    }
  }
  if (!adapter) {
    return {
      backend: "cpu",
      sharedDevice: false,
      device: null,
      adapter: null,
      adapterInfo: null,
      software: false,
      fallbackReason: "No WebGPU adapter available",
      override,
    };
  }

  const adapterInfo = adapter.info ?? null;
  const software = isSoftwareAdapterInfo(adapterInfo);
  if (software && !permitFallback) {
    return {
      backend: "cpu",
      sharedDevice: false,
      device: null,
      adapter: null,
      adapterInfo,
      software: true,
      fallbackReason: "Software WebGPU adapter; using CPU engine",
      override,
    };
  }

  try {
    const hasTs = Boolean(adapter.features?.has?.("timestamp-query"));
    const device = await adapter.requestDevice(
      hasTs ? { requiredFeatures: ["timestamp-query"] } : undefined,
    );
    return {
      backend: "gpu",
      sharedDevice: false,
      device,
      adapter,
      adapterInfo,
      software,
      fallbackReason: null,
      override,
    };
  } catch (err) {
    return {
      backend: "cpu",
      sharedDevice: false,
      device: null,
      adapter: null,
      adapterInfo,
      software,
      fallbackReason: `WebGPU device init failed: ${err?.message || String(err)}`,
      override,
    };
  }
}

/** Formats a concise simulation-path label for demo readouts and DOM metadata. */
export function describeSimPath({
  backend = "cpu",
  resolution = "",
  software = false,
  sharedDevice = false,
  fallbackReason = null,
  stepMs = null,
} = {}) {
  const resSuffix = resolution ? ` · ${resolution}` : "";
  const timeSuffix = Number.isFinite(stepMs) ? ` · ${stepMs.toFixed(2)} ms/step` : "";
  if (backend === "gpu") {
    const hw = software ? "WebGPU compute (software)" : "WebGPU compute";
    const handoff = sharedDevice ? " · zero-readback" : "";
    return {
      backend: "gpu",
      label: `${hw}${resSuffix}${handoff}${timeSuffix}`,
      shortLabel: `GPU${resSuffix}`,
      detail: fallbackReason || `${hw}${handoff}`,
    };
  }
  const why = fallbackReason ? ` (${fallbackReason})` : "";
  return {
    backend: "cpu",
    label: `CPU engine (WASM)${resSuffix}${timeSuffix}`,
    shortLabel: `CPU${resSuffix}`,
    detail: `CPU reference engine${why}`,
  };
}

/**
 * Records the active simulation compute path on `doc.body.dataset` and updates
 * a dedicated badge/readout element (`#r-sim-path` by default) so every demo
 * clearly displays whether it is running on GPU compute or the CPU fallback.
 */
export function exposeSimPath(doc, info, { elementId = "r-sim-path" } = {}) {
  const desc = describeSimPath(info);
  if (doc?.body?.dataset) {
    doc.body.dataset.simBackend = desc.backend;
    doc.body.dataset.simResolution = String(info?.resolution ?? "");
    doc.body.dataset.simLabel = desc.label;
    doc.body.dataset.simFallbackReason = String(info?.fallbackReason ?? "");
    if (Number.isFinite(info?.stepMs)) {
      doc.body.dataset.simStepMs = info.stepMs.toFixed(3);
    }
  }
  if (elementId && typeof doc?.getElementById === "function") {
    const el = doc.getElementById(elementId);
    if (el) {
      el.textContent = desc.label;
      if (el.dataset) el.dataset.backend = desc.backend;
      if (desc.detail) el.title = desc.detail;
    }
  }
  return desc;
}

export {
  DoubleBufferedBuffer,
  DoubleBufferedTexture,
  FixedStepDispatcher,
  GPU_SIM_SHADERS,
  align4,
  dispatchCount2d,
} from "./gpu-sim-buffers.js";
export { GpuSimHost, fetchComputeWgsl } from "./gpu-sim-host.js";
export { readFloat32Buffer, readRgba32fTexture, readRgba8Texture } from "./gpu-sim-readback.js";
export {
  GpuCanvasPresenter,
  GpuCausticsSim,
  GpuOceanSim,
  GpuReactionDiffusionSim,
  GpuShallowWaterSim,
  GpuSmoke3dSim,
  GpuWildfireSim,
} from "./gpu-sim-engines.js";
