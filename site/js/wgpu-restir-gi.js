// wgpu-restir-gi.js — Thin public facade for live WebGPU ReSTIR GI, ray-traced
// glossy reflections, GPU triangle-traced irradiance probes, and SVGF denoising.

import { SCENE_BIN_MAGIC, toUint8Array } from "./webgpu-photo-layout.js";
import { dispatchExecutorRtGi } from "./wgpu-restir-gi-dispatch.js";
import {
  DEFAULT_DENOISE_UPSAMPLE_WGSL_URL,
  DEFAULT_DENOISE_WGSL_URL,
  DEFAULT_GI_SCALE,
  DEFAULT_RESTIR_WGSL_URL,
  DENOISE_PARAMS_BYTES,
  FIREFLY_CLAMP_MULT,
  GI_PARAMS_BYTES,
  MAX_HALF_RES_GI_PIXELS,
  MAX_NATIVE_GI_PIXELS,
  RESERVOIR_STRIDE_BYTES,
  WGPT_REFIT_MAGIC,
  WGRF_FLAG_SPARSE,
  clampFireflySample,
  clampGiScale,
  compileValidatedModule,
  computeBytesHash,
  createGiLayoutsAndPipelines,
  parseRefitHeader,
  selectGiResolution,
} from "./wgpu-restir-gi-layout.js";
import { encodeGiFrame } from "./wgpu-restir-gi-passes.js";
import {
  createGiEngineState,
  destroyGiEngineState,
  flushPendingDestroy,
  resetGiHistory,
  startGiTimestampReadback,
} from "./wgpu-restir-gi-state.js";
import {
  applyFullTracePacket,
  applyRefitTracePacket,
} from "./wgpu-restir-gi-upload.js";

export {
  DEFAULT_DENOISE_UPSAMPLE_WGSL_URL,
  DEFAULT_DENOISE_WGSL_URL,
  DEFAULT_GI_SCALE,
  DEFAULT_RESTIR_WGSL_URL,
  DENOISE_PARAMS_BYTES,
  FIREFLY_CLAMP_MULT,
  GI_PARAMS_BYTES,
  MAX_HALF_RES_GI_PIXELS,
  MAX_NATIVE_GI_PIXELS,
  RESERVOIR_STRIDE_BYTES,
  WGPT_REFIT_MAGIC,
  WGRF_FLAG_SPARSE,
  clampFireflySample,
  clampGiScale,
  computeBytesHash,
  dispatchExecutorRtGi,
  flushPendingDestroy,
  parseRefitHeader,
  selectGiResolution,
};

/**
 * Live WebGPU compute GI engine driving GPU triangle-traced probes, ReSTIR GI
 * diffuse bounce light, GGX VNDF glossy reflections, and 4-pass SVGF denoising.
 */
export class WebGpuGiEngine {
  /** Fetches and compiles both compute WGSL shaders and constructs a ready engine. */
  static async create(device, options = {}) {
    const fetchImpl = options.fetchImpl ?? globalThis.fetch;
    const loadText = async (url, inline) => {
      if (typeof inline === "string") return inline;
      const res = await fetchImpl(url);
      if (!res.ok) throw new Error(`Failed to fetch ${url}: HTTP ${res.status}`);
      return res.text();
    };
    const loadUpsample =
      typeof options.upsampleCode === "string" || typeof options.denoiseCode !== "string";
    const [restirCode, denoiseCode, upsampleCode] = await Promise.all([
      loadText(options.restirUrl ?? DEFAULT_RESTIR_WGSL_URL, options.restirCode),
      loadText(options.denoiseUrl ?? DEFAULT_DENOISE_WGSL_URL, options.denoiseCode),
      loadUpsample
        ? loadText(options.upsampleUrl ?? DEFAULT_DENOISE_UPSAMPLE_WGSL_URL, options.upsampleCode)
        : Promise.resolve(null),
    ]);
    const [restirMod, denoiseMod, upsampleMod] = await Promise.all([
      compileValidatedModule(device, "restir_gi.wgsl", restirCode),
      compileValidatedModule(device, "denoise.wgsl", denoiseCode),
      upsampleCode !== null
        ? compileValidatedModule(device, "denoise_upsample.wgsl", upsampleCode)
        : Promise.resolve(null),
    ]);
    return new WebGpuGiEngine(device, restirMod, denoiseMod, { ...options, upsampleMod });
  }

  constructor(device, restirMod, denoiseMod, options = {}) {
    const built = createGiLayoutsAndPipelines(
      device,
      restirMod,
      denoiseMod,
      options.upsampleMod ?? denoiseMod,
    );
    this._state = createGiEngineState(device, built, options);
  }

  get hasScene() { return this._state.hasScene; }
  get giW() { return this._state.giW; }
  get giH() { return this._state.giH; }
  get giScale() { return this._state.giScale; }
  set giScale(v) {
    const next = clampGiScale(v);
    if (Math.abs(this._state.giScale - next) > 1e-6) {
      this._state.giScale = next;
    }
  }
  get frameIndex() { return this._state.frameIndex; }
  get stillFrames() { return this._state.stillFrames; }
  get amortiseMode() { return this._state.amortiseMode; }
  get refitCount() { return this._state.refitCount; }
  get fullUploadCount() { return this._state.fullUploadCount; }
  get denoisedDiffuseView() { return this._state.denoisedDiffuseView; }
  get denoisedSpecView() { return this._state.denoisedSpecView; }
  get denoisedDiffuseTexture() { return this._state.denoisedDiffuseTexture ?? this._state.atrousDiff[1]?.texture ?? null; }
  get denoisedSpecTexture() { return this._state.denoisedSpecTexture ?? this._state.atrousSpec[1]?.texture ?? null; }
  get activeProbeEntry() { return this._state.activeProbeEntry; }
  get activeProbeGrid() { return this._state.activeProbeGrid; }
  get lastGiGpuMs() { return this._state.lastGiGpuMs; }
  get lastStageMs() { return this._state.lastStageMs; }
  get lastPerPassMs() { return this._state.lastPerPassMs; }
  get lastRefitMs() { return this._state.lastRefitMs; }
  get pendingDestroyCount() { return this._state.pendingDestroy?.length ?? 0; }
  get probeSeeded() { return this._state.probeSeeded; }
  set probeSeeded(v) { this._state.probeSeeded = Boolean(v); }

  /** Updates the linear GI resolution scale (`0.25..=1.0`); targets resize on next dispatch. */
  setGiScale(scale) {
    this.giScale = scale;
  }

  /** Records the latest CPU + upload refit duration in milliseconds for telemetry. */
  recordRefitMs(ms) {
    if (typeof ms === "number" && Number.isFinite(ms) && ms >= 0) {
      this._state.lastRefitMs = ms;
      if (this._state.lastStageMs) {
        this._state.lastStageMs = { ...this._state.lastStageMs, refitMs: ms };
      }
    }
  }

  /** Uploads a full `WGPT` scene or applies a compact `WGRF` BVH + light refit in-place. */
  uploadTraceScene(bufferOrView) {
    const bytes = toUint8Array(bufferOrView);
    if (!bytes || bytes.byteLength < 80) {
      throw new Error("uploadTraceScene requires a WGPT or WGRF buffer (>= 80 bytes)");
    }
    const magic = new DataView(bytes.buffer, bytes.byteOffset, 4).getUint32(0, true);
    if (magic === WGPT_REFIT_MAGIC && this._state.hasScene) {
      return applyRefitTracePacket(this._state, bytes);
    }
    if (magic !== SCENE_BIN_MAGIC) {
      throw new Error(`Unexpected trace scene magic 0x${magic.toString(16)} (upload WGPT before WGRF)`);
    }
    return applyFullTracePacket(this._state, bytes);
  }

  /** Resets temporal reservoir and SVGF accumulation history. */
  resetHistory() {
    resetGiHistory(this._state);
  }

  /**
   * Gracefully shortens temporal GI reservoir and SVGF history after a light
   * toggle without performing a full history reset that causes a flash.
   */
  invalidateLightingHistory(frames = 3) {
    const n = Math.max(1, Math.min(8, Math.round(Number(frames) || 3)));
    this._state.lightsChangedCountdown = Math.max(this._state.lightsChangedCountdown, n);
    this._state.stillFrames = 0;
  }

  /** Encodes GPU probes, ReSTIR GI, and 4-pass SVGF denoiser into `encoder`. */
  dispatch(encoder, params) {
    return encodeGiFrame(this._state, encoder, params);
  }

  /** Kicks off async GPU timestamp readback after the frame encoder is submitted. */
  startTimestampReadback(queryCount, probesActive, upsampleActive = false, passLabels = null) {
    startGiTimestampReadback(this._state, queryCount, probesActive, upsampleActive, passLabels);
  }

  /** Frees deferred GI resources once submitted GPU work completes. */
  flushPendingDestroy() {
    return flushPendingDestroy(this._state);
  }

  /** Releases every GPU buffer, texture, and query set owned by this GI engine. */
  destroy() {
    destroyGiEngineState(this._state);
  }
}

/** Lazily creates and caches `exec.giEngine` so zero-copy WASM views can upload synchronously. */
export async function ensureExecutorGiEngine(exec, options = {}) {
  const effectiveOpts =
    options.giScale === undefined && exec.rtGiScale !== undefined
      ? { ...options, giScale: exec.rtGiScale }
      : options;
  if (!exec.giEngine) {
    if (!exec.giEnginePromise) {
      exec.giEnginePromise = WebGpuGiEngine.create(exec.device, effectiveOpts).then((eng) => {
        exec.giEngine = eng;
        return eng;
      });
    }
    await exec.giEnginePromise;
  }
  if (effectiveOpts.giScale !== undefined) {
    exec.giEngine.setGiScale(effectiveOpts.giScale);
  }
  return exec.giEngine;
}

/** Lazily creates `exec.giEngine` and uploads a `WGPT` or `WGRF` trace scene packet. */
export async function uploadExecutorTraceScene(exec, bytes, options = {}) {
  const eng = await ensureExecutorGiEngine(exec, options);
  return eng.uploadTraceScene(bytes);
}

/** Updates the live WebGPU ReSTIR GI linear resolution scale (`0.25..=1.0`) on `exec`. */
export function setExecutorRtGiScale(exec, scale) {
  const next = clampGiScale(scale);
  exec.rtGiScale = next;
  exec.giEngine?.setGiScale?.(next);
}

/** Toggles live WebGPU ReSTIR GI on `exec`, resetting history when re-enabled. */
export function setExecutorRtGiEnabled(exec, enabled) {
  const next = Boolean(enabled);
  if (next && !exec.rtGiEnabled) exec.giEngine?.resetHistory();
  exec.rtGiEnabled = next;
}

/** Updates dynamic ReSTIR GI scale and sample multipliers (`[0.25, 1.0]`) on `exec`. */
export function setExecutorGiQuality(exec, quality = {}) {
  const giScale = Number.isFinite(quality?.giScale) ? Math.max(0.25, Math.min(1.0, quality.giScale)) : 1.0;
  const giSamples = Number.isFinite(quality?.giSamples) ? Math.max(0.25, Math.min(1.0, quality.giSamples)) : 1.0;
  exec.giQuality = { giScale, giSamples };
}
