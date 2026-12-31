// wgpu-executor-methods.js — prototype method installation for WebGPUExecutor
// (GI engine, static segments, readback, external attachments, and targets).

import { CommandBufferError } from "./command-decode.js";
import { invalidateGroup1BindGroupCache } from "./wgpu-bindgroups.js";
import { readSegmentIndirectArgs } from "./wgpu-cull.js";
import {
  evaluateSegmentCullAndHiz,
  readWgpuCanvasRgba,
  readWgpuLuminanceReduction,
  readWgpuPreTonemapHdr,
} from "./wgpu-readback.js";
import {
  ensureExecutorCausticEngine,
  getExecutorCausticStats,
  syncExecutorCausticSceneBuffers,
} from "./wgpu-caustic-map.js";
import {
  ensureExecutorGiEngine,
  setExecutorGiQuality,
  setExecutorRtGiEnabled,
  setExecutorRtGiScale,
  uploadExecutorTraceScene,
} from "./wgpu-restir-gi.js";
import { createWgpuTarget, deleteWgpuTarget } from "./wgpu-resources.js";

/** Starts an async readback of the latest GPU frame timestamp pair when idle. */
export function startExecutorTimestampReadback(exec) {
  if (!exec.timestampReadBuf || exec.timestampPending) return;
  exec.timestampPending = true;
  exec.timestampReadBuf
    .mapAsync(globalThis.GPUMapMode.READ)
    .then(() => {
      const ts = new BigUint64Array(exec.timestampReadBuf.getMappedRange());
      const dtNs = ts[1] >= ts[0] ? Number(ts[1] - ts[0]) : 0;
      exec.timestampReadBuf.unmap();
      if (dtNs > 0) exec.lastMeasuredGpuMs = dtNs / 1e6;
    })
    .catch(() => {})
    .finally(() => {
      exec.timestampPending = false;
    });
}

/** Ensures the default screen depth attachment matches `width × height`. */
export function ensureExecutorScreenDepth(exec, width, height) {
  if (exec.screenDepthTex && exec.screenDepthW === width && exec.screenDepthH === height) return;
  exec.screenDepthTex?.destroy?.();
  exec.screenDepthTex = exec.device.createTexture({
    size: [width, height, 1],
    format: "depth32float",
    usage: globalThis.GPUTextureUsage.RENDER_ATTACHMENT,
  });
  exec.screenDepthView = exec.screenDepthTex.createView();
  exec.screenDepthW = width;
  exec.screenDepthH = height;
}

/** Ensures offscreen render target `id` exists with the given size and format. */
export function ensureExecutorTarget(exec, id, width, height, format) {
  const old = exec.targets.get(id);
  if (old && old.width === width && old.height === height && old.format === format) return;
  if (old) {
    deleteWgpuTarget(old);
    invalidateGroup1BindGroupCache(exec);
  }
  exec.targets.set(id, createWgpuTarget(exec.device, width, height, format));
}

/** Attaches a GPU-resident 2D `GPUTexture` directly to slot `id`. */
export function attachExecutorExternalTexture(exec, id, texture, view, width, height, srgb) {
  const old = exec.textures.get(id);
  if (old && !old.external) old.texture?.destroy?.();
  exec.textures.set(id, {
    texture,
    view: view ?? texture.createView(),
    width: width || texture.width || 0,
    height: height || texture.height || 0,
    srgb: Boolean(srgb),
    external: true,
  });
  invalidateGroup1BindGroupCache(exec);
}

/** Detaches an external 2D `GPUTexture` from slot `id`. */
export function detachExecutorExternalTexture(exec, id) {
  const old = exec.textures.get(id);
  if (old?.external) {
    exec.textures.delete(id);
    invalidateGroup1BindGroupCache(exec);
  }
}

/** Attaches a GPU-resident 3D `GPUTexture` directly to volume slot `id`. */
export function attachExecutorExternalVolume(exec, id, texture, view, width, height, depth) {
  const old = exec.volumes.get(id);
  const resolvedView = view ?? texture.createView({ dimension: "3d" });
  const w = width || texture.width || 0;
  const h = height || texture.height || 0;
  const d = depth || texture.depthOrArrayLayers || 0;
  if (
    old?.external &&
    old.texture === texture &&
    old.view === resolvedView &&
    old.width === w &&
    old.height === h &&
    old.depth === d
  ) {
    return;
  }
  if (old && !old.external) old.texture?.destroy?.();
  exec.volumes.set(id, {
    texture,
    view: resolvedView,
    width: w,
    height: h,
    depth: d,
    repeat: false,
    external: true,
  });
  invalidateGroup1BindGroupCache(exec);
}

/** Detaches an external 3D `GPUTexture` from volume slot `id`. */
export function detachExecutorExternalVolume(exec, id) {
  const old = exec.volumes.get(id);
  if (old?.external) {
    exec.volumes.delete(id);
    invalidateGroup1BindGroupCache(exec);
  }
}

/** Installs GI, segment, readback, external-attachment and target methods on `proto`. */
export function installWgpuExecutorMethods(proto) {
  Object.assign(proto, {
    attachExternalTexture(id, texture, view = null, width = 0, height = 0, srgb = false) {
      attachExecutorExternalTexture(this, id, texture, view, width, height, srgb);
    },
    detachExternalTexture(id) { detachExecutorExternalTexture(this, id); },
    hasExternalTexture(id) { return Boolean(this.textures.get(id)?.external); },
    attachExternalVolume(id, texture, view = null, width = 0, height = 0, depth = 0) {
      attachExecutorExternalVolume(this, id, texture, view, width, height, depth);
    },
    detachExternalVolume(id) { detachExecutorExternalVolume(this, id); },
    hasExternalVolume(id) { return Boolean(this.volumes.get(id)?.external); },
    lastGpuMs() { return this.lastMeasuredGpuMs; },
    lastCullGpuMsValue() { return this.lastCullGpuMs; },
    readSegmentIndirectArgs(segmentId) { return readSegmentIndirectArgs(this, segmentId); },
    evaluateSegmentCullAndHiz(segmentId = 0, opts = {}) { return evaluateSegmentCullAndHiz(this, segmentId, opts); },
    consumeSegmentMiss() {
      const miss = Boolean(this.segmentMiss);
      this.segmentMiss = false;
      return miss;
    },
    getSegmentStats() { return { ...this.segmentStats }; },
    resetSegmentStats() { this.segmentStats = { recorded: 0, replayed: 0, rerecorded: 0, cullDispatches: 0 }; },
    ensureGiEngine(options = {}) { return ensureExecutorGiEngine(this, options); },
    ensureCausticEngine(options = {}) { return ensureExecutorCausticEngine(this, options); },
    async uploadTraceScene(bytes, options = {}) {
      const res = await uploadExecutorTraceScene(this, bytes, options);
      syncExecutorCausticSceneBuffers(this);
      return res;
    },
    causticStats() { return getExecutorCausticStats(this); },
    setRtGiEnabled(enabled) { setExecutorRtGiEnabled(this, enabled); },
    setGiQuality(quality = {}) { setExecutorGiQuality(this, quality); },
    setRtGiScale(scale) { setExecutorRtGiScale(this, scale); },
    invalidateGiLighting(frames = 3) { this.giEngine?.invalidateLightingHistory?.(frames); },
    isRtGiFrameActive() { return Boolean(this.rtGiEnabled && this.giEngine?.hasScene); },
    lastGiGpuMs() { return this.giEngine?.lastGiGpuMs ?? null; },
    lastGiStageMs() { return this.giEngine?.lastStageMs ?? null; },
    lastGiPerPassMs() { return this.giEngine?.lastPerPassMs ?? this.giEngine?.lastStageMs?.perPassMs ?? null; },
    lastGiRefitMs() { return this.giEngine?.lastRefitMs ?? null; },
    enableReadback(enabled = true) { this._canvasReadback = Boolean(enabled); },
    readLuminanceReduction() { return readWgpuLuminanceReduction(this); },
    readPreTonemapHdr(targetId = this.lastPreTonemapTargetId) { return readWgpuPreTonemapHdr(this, targetId); },
    readCanvasRgba() { return readWgpuCanvasRgba(this); },
    startTimestampReadback() { startExecutorTimestampReadback(this); },
    ensureScreenDepth(width, height) { ensureExecutorScreenDepth(this, width, height); },
    ensureTargetValues(id, width, height, format) { ensureExecutorTarget(this, id, width, height, format); },
    ensureTarget(c) { ensureExecutorTarget(this, c.id, c.width, c.height, c.format); },
    getTarget(id) {
      const t = this.targets.get(id);
      if (!t) throw new CommandBufferError(`render target ${id} was never created`);
      return t;
    },
  });
}
