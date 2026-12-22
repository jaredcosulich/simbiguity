// wgpu-restir-gi-targets.js — Ping-pong GI/SVGF target allocation, active
// sub-rect binding, probe atlas sizing, history reset, and deferred GPU
// resource destruction for `WebGpuGiEngine`.

import {
  RESERVOIR_STRIDE_BYTES,
  clampGiScale,
  createStorageTex,
  selectGiResolution,
} from "./wgpu-restir-gi-layout.js";

/** Resets temporal reservoir and SVGF accumulation counters. */
export function resetGiHistory(state) {
  state.frameIndex = 0;
  state.sampleSeq = 0;
  state.stillFrames = 0;
  state.amortiseMode = 0;
  state.amortisePhase = 0;
  state.gbufIdx = 0;
  state.resHistIdx = 0;
  state.hasPrevVp = false;
  state.probeSeeded = false;
  state.probeFrame = 0;
}

/** Queues resolution-dependent reservoir buffers and GI/SVGF textures for deferred destruction. */
export function destroyGiTargets(state) {
  if (!state.pendingDestroy) state.pendingDestroy = [];
  for (const b of [state.resInit, ...state.resHist]) {
    if (b) state.pendingDestroy.push(b);
  }
  for (const t of [
    ...state.gbuf, state.rawDiff, state.rawSpec,
    ...state.histDiff, ...state.histSpec, ...state.histMoments,
    ...state.atrousDiff, ...state.atrousSpec,
    state.upsampledDiff, state.upsampledSpec,
  ]) {
    if (t?.texture) state.pendingDestroy.push(t.texture);
  }
  state.resInit = null;
  state.resHist = [null, null];
  state.gbuf = [null, null];
  state.rawDiff = null;
  state.rawSpec = null;
  state.histDiff = [null, null];
  state.histSpec = [null, null];
  state.histMoments = [null, null];
  state.atrousDiff = [null, null];
  state.atrousSpec = [null, null];
  state.upsampledDiff = null;
  state.upsampledSpec = null;
  state.allocW = 0;
  state.allocH = 0;
}

/** Frees deferred GI GPU resources once submitted GPU work completes. */
export function flushPendingDestroy(state) {
  const list = state?.pendingDestroy;
  if (!list || list.length === 0) return Promise.resolve(0);
  const batch = list.splice(0, list.length);
  const release = () => {
    for (const r of batch) r?.destroy?.();
    return batch.length;
  };
  const done = state.device?.queue?.onSubmittedWorkDone;
  if (typeof done === "function") {
    let wait;
    try {
      wait = done.call(state.device.queue);
    } catch {
      wait = Promise.resolve();
    }
    return Promise.resolve(wait).catch(() => {}).then(release);
  }
  return Promise.resolve().then(release);
}

function syncDenoisedOutputBindings(state, needUpsample) {
  if (needUpsample && state.upsampledDiff && state.upsampledSpec) {
    state.denoisedDiffuseView = state.upsampledDiff.view;
    state.denoisedSpecView = state.upsampledSpec.view;
    state.denoisedDiffuseTexture = state.upsampledDiff.texture;
    state.denoisedSpecTexture = state.upsampledSpec.texture;
  } else {
    state.denoisedDiffuseView = state.atrousDiff[1].view;
    state.denoisedSpecView = state.atrousSpec[1].view;
    state.denoisedDiffuseTexture = state.atrousDiff[1].texture;
    state.denoisedSpecTexture = state.atrousSpec[1].texture;
  }
}

/** Ensures ping-pong reservoirs, max-scale GI targets, and full-res upsample targets fit `(fullW, fullH)` while tracking the active sub-rect `(giW, giH)`. */
export function ensureGiTargets(state, fullW, fullH, overrideScale = undefined, dpr = 1) {
  const fw = Math.max(1, fullW | 0);
  const fh = Math.max(1, fullH | 0);
  const effectiveScale = overrideScale !== undefined ? clampGiScale(overrideScale) : state.giScale;
  const { width, height } = selectGiResolution(fw, fh, effectiveScale, undefined, dpr);
  const needUpsample = width !== fw || height !== fh;

  if (
    state.resInit &&
    state.fullW === fw &&
    state.fullH === fh &&
    state.allocW >= width &&
    state.allocH >= height
  ) {
    if (state.giW !== width || state.giH !== height) {
      if (state.frameIndex === 0) {
        state.prevGiW = width;
        state.prevGiH = height;
      }
      state.giW = width;
      state.giH = height;
      state.stillFrames = 0;
    }
    syncDenoisedOutputBindings(state, needUpsample);
    return;
  }

  destroyGiTargets(state);
  const maxRes = selectGiResolution(fw, fh, 1.0);
  const allocW = Math.max(maxRes.width, width);
  const allocH = Math.max(maxRes.height, height);
  state.allocW = allocW;
  state.allocH = allocH;
  state.giW = width;
  state.giH = height;
  state.prevGiW = width;
  state.prevGiH = height;
  state.fullW = fw;
  state.fullH = fh;

  const U = globalThis.GPUBufferUsage;
  const resBytes = Math.max(64, allocW * allocH * RESERVOIR_STRIDE_BYTES);
  const mkRes = (label) => state.device.createBuffer({ label, size: resBytes, usage: U.STORAGE | U.COPY_DST });
  state.resInit = mkRes("gi-res-init");
  state.resHist = [mkRes("gi-res-hist-0"), mkRes("gi-res-hist-1")];
  state.gbuf = [createStorageTex(state.device, allocW, allocH, "gi-gbuf-0"), createStorageTex(state.device, allocW, allocH, "gi-gbuf-1")];
  state.rawDiff = createStorageTex(state.device, allocW, allocH, "gi-raw-diff");
  state.rawSpec = createStorageTex(state.device, allocW, allocH, "gi-raw-spec");
  state.histDiff = [createStorageTex(state.device, allocW, allocH, "dn-hist-diff-0"), createStorageTex(state.device, allocW, allocH, "dn-hist-diff-1")];
  state.histSpec = [createStorageTex(state.device, allocW, allocH, "dn-hist-spec-0"), createStorageTex(state.device, allocW, allocH, "dn-hist-spec-1")];
  state.histMoments = [createStorageTex(state.device, allocW, allocH, "dn-hist-mom-0"), createStorageTex(state.device, allocW, allocH, "dn-hist-mom-1")];
  state.atrousDiff = [createStorageTex(state.device, allocW, allocH, "dn-atrous-diff-0"), createStorageTex(state.device, allocW, allocH, "dn-atrous-diff-1")];
  state.atrousSpec = [createStorageTex(state.device, allocW, allocH, "dn-atrous-spec-0"), createStorageTex(state.device, allocW, allocH, "dn-atrous-spec-1")];
  state.upsampledDiff = createStorageTex(state.device, fw, fh, "dn-upsample-diff");
  state.upsampledSpec = createStorageTex(state.device, fw, fh, "dn-upsample-spec");
  syncDenoisedOutputBindings(state, needUpsample);
  resetGiHistory(state);
}

/** Ensures GPU ping-pong probe atlas textures match the CPU probe texture or active grid dimensions. */
export function ensureProbeTargets(state, probeEntry, probeCounts = null) {
  let w = probeEntry?.width ?? 0;
  let h = probeEntry?.height ?? 0;
  if ((w < 8 || h < 16) && probeCounts && probeCounts[3] > 0.5) {
    const nx = Math.max(1, Math.round(probeCounts[0]));
    const ny = Math.max(1, Math.round(probeCounts[1]));
    const nz = Math.max(1, Math.round(probeCounts[2]));
    w = nx * ny * 8;
    h = nz * 16;
  }
  if (w < 8 || h < 16) return false;
  if (!state.probeTex[0] || state.probeTex[0].width !== w || state.probeTex[0].height !== h) {
    if (!state.pendingDestroy) state.pendingDestroy = [];
    if (state.probeTex[0]?.texture) state.pendingDestroy.push(state.probeTex[0].texture);
    if (state.probeTex[1]?.texture) state.pendingDestroy.push(state.probeTex[1].texture);
    state.probeTex = [
      createStorageTex(state.device, w, h, "gi-probes-0"),
      createStorageTex(state.device, w, h, "gi-probes-1"),
    ];
    state.probePing = 0;
    state.probeSeeded = false;
    state.probeFrame = 0;
  }
  return true;
}
