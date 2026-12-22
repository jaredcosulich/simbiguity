// wgpu-restir-gi-state.js — State allocation, ping-pong targets, and
// timestamp-query telemetry for `WebGpuGiEngine`.

import {
  DEFAULT_GI_SCALE,
  DENOISE_PARAMS_BYTES,
  GI_PARAMS_BYTES,
  clampGiScale,
} from "./wgpu-restir-gi-layout.js";
import {
  destroyGiTargets,
  ensureGiTargets,
  ensureProbeTargets,
  flushPendingDestroy,
  resetGiHistory,
} from "./wgpu-restir-gi-targets.js";
import {
  ATROUS_STEPS,
  PROBE_STILL_STRIDE,
  PROBE_WARMUP_PASSES,
  STILL_HALF_RATE_FRAMES,
  STILL_QUARTER_RATE_FRAMES,
  isCameraAndSceneStill,
  selectStillAmortisation,
  writeDenoiseUniforms,
  writeGiFrameUniforms,
} from "./wgpu-restir-gi-uniforms.js";

/** Maximum compute passes timed per frame via WebGPU `timestamp-query`. */
export const MAX_TS_PASSES = 10;

export {
  ATROUS_STEPS,
  PROBE_STILL_STRIDE,
  PROBE_WARMUP_PASSES,
  STILL_HALF_RATE_FRAMES,
  STILL_QUARTER_RATE_FRAMES,
  destroyGiTargets,
  ensureGiTargets,
  ensureProbeTargets,
  flushPendingDestroy,
  isCameraAndSceneStill,
  resetGiHistory,
  selectStillAmortisation,
  writeDenoiseUniforms,
  writeGiFrameUniforms,
};

/** Allocates uniform buffers, default bind groups, and optional timestamp queries. */
export function createGiEngineState(device, built, options = {}) {
  const U = globalThis.GPUBufferUsage;
  const linearSampler = device.createSampler({
    magFilter: "linear",
    minFilter: "linear",
    mipmapFilter: "nearest",
    addressModeU: "clamp-to-edge",
    addressModeV: "clamp-to-edge",
  });
  const giUniformBuf = device.createBuffer({
    label: "gi-params-ubo",
    size: GI_PARAMS_BYTES,
    usage: U.UNIFORM | U.COPY_DST,
  });
  const giUniformRaw = new ArrayBuffer(GI_PARAMS_BYTES);
  const probeWarmupBufs = Array.from({ length: PROBE_WARMUP_PASSES }, (_, k) =>
    device.createBuffer({
      label: `gi-probe-warmup-ubo-${k}`,
      size: GI_PARAMS_BYTES,
      usage: U.UNIFORM | U.COPY_DST,
    }),
  );
  const dnUniformBufs = [0, 1, 2, 3, 4, 5].map((k) =>
    device.createBuffer({
      label: `dn-params-ubo-${k}`,
      size: DENOISE_PARAMS_BYTES,
      usage: U.UNIFORM | U.COPY_DST,
    }),
  );
  const dnUniformRaw = new ArrayBuffer(DENOISE_PARAMS_BYTES);
  const g0UniformBg = device.createBindGroup({
    layout: built.layouts.group0Uniform,
    entries: [{ binding: 0, resource: { buffer: giUniformBuf } }],
  });
  const dnG0Bgs = dnUniformBufs.map((buffer) =>
    device.createBindGroup({
      layout: built.layouts.group0Uniform,
      entries: [{ binding: 0, resource: { buffer } }],
    }),
  );

  const hasTimestampQuery = Boolean(device.features?.has?.("timestamp-query"));
  let tsQuerySet = null;
  let tsResolveBuf = null;
  let tsReadBuf = null;
  if (hasTimestampQuery && typeof device.createQuerySet === "function") {
    const count = MAX_TS_PASSES * 2;
    tsQuerySet = device.createQuerySet({ type: "timestamp", count });
    tsResolveBuf = device.createBuffer({ size: count * 8, usage: U.QUERY_RESOLVE | U.COPY_SRC });
    tsReadBuf = device.createBuffer({ size: count * 8, usage: U.COPY_DST | U.MAP_READ });
  }

  return {
    device,
    layouts: built.layouts,
    pipelines: built.pipelines,
    linearSampler,
    giUniformBuf,
    giUniformRaw,
    giU32: new Uint32Array(giUniformRaw),
    giF32: new Float32Array(giUniformRaw),
    probeWarmupBufs,
    probeWarmupBgs: [],
    dnUniformBufs,
    dnUniformRaw,
    dnU32: new Uint32Array(dnUniformRaw),
    dnF32: new Float32Array(dnUniformRaw),
    g0UniformBg,
    dnG0Bgs,
    sceneBufs: { bvh: null, tri: null, mat: null, light: null, area: null, luts: null },
    sceneHeader: null,
    lutOffsets: { essOffF32: 0, fresnelOffF32: 0, iesOffF32: 0 },
    g0SceneBg: null,
    hasScene: false,
    refitCount: 0,
    fullUploadCount: 0,
    lastLightsHash: null,
    lightsChangedCountdown: 0,
    sceneChangedCountdown: 0,
    giScale: clampGiScale(options.giScale ?? DEFAULT_GI_SCALE),
    amortiseEnabled: options.amortise !== false,
    allocW: 0,
    allocH: 0,
    giW: 0,
    giH: 0,
    prevGiW: 0,
    prevGiH: 0,
    fullW: 0,
    fullH: 0,
    pendingDestroy: [],
    frameIndex: 0,
    sampleSeq: 0,
    stillFrames: 0,
    amortiseMode: 0,
    amortisePhase: 0,
    gbufIdx: 0,
    resHistIdx: 0,
    probeFrame: 0,
    prevVp: new Float32Array(16),
    prevEye: new Float32Array(3),
    hasPrevVp: false,
    seed: options.seed ?? 0,
    resInit: null,
    resHist: [null, null],
    gbuf: [null, null],
    rawDiff: null,
    rawSpec: null,
    histDiff: [null, null],
    histSpec: [null, null],
    histMoments: [null, null],
    atrousDiff: [null, null],
    atrousSpec: [null, null],
    upsampledDiff: null,
    upsampledSpec: null,
    denoisedDiffuseView: null,
    denoisedSpecView: null,
    denoisedDiffuseTexture: null,
    denoisedSpecTexture: null,
    probeTex: [null, null],
    probePing: 0,
    probeSeeded: false,
    activeProbeEntry: null,
    autoProbeGrid: null,
    activeProbeGrid: null,
    hasTimestampQuery,
    tsQuerySet,
    tsResolveBuf,
    tsReadBuf,
    tsPending: false,
    lastGiGpuMs: null,
    lastStageMs: null,
    lastRefitMs: null,
  };
}

/** Maps resolved GPU timestamp queries into per-stage millisecond telemetry. */
export function startGiTimestampReadback(state, queryCount, probesActive, upsampleActive = false) {
  if (!state.tsReadBuf || state.tsPending || queryCount < 2) return;
  state.tsPending = true;
  state.tsReadBuf
    .mapAsync(globalThis.GPUMapMode.READ)
    .then(() => {
      const ts = new BigUint64Array(state.tsReadBuf.getMappedRange(0, queryCount * 8));
      const pairs = Math.floor(queryCount / 2);
      let totalNs = 0;
      const perPassMs = [];
      for (let i = 0; i < pairs; i++) {
        const dt = ts[i * 2 + 1] >= ts[i * 2] ? Number(ts[i * 2 + 1] - ts[i * 2]) : 0;
        totalNs += dt;
        perPassMs.push(dt / 1e6);
      }
      state.tsReadBuf.unmap();
      if (totalNs > 0) {
        state.lastGiGpuMs = totalNs / 1e6;
        const off = probesActive ? 1 : 0;
        const hasUpsample = upsampleActive && perPassMs.length > off + 3;
        const dnEnd = hasUpsample ? perPassMs.length - 1 : perPassMs.length;
        let denoiseMs = 0;
        for (let i = off + 3; i < dnEnd; i++) denoiseMs += perPassMs[i];
        const upsampleMs = hasUpsample ? (perPassMs[perPassMs.length - 1] ?? 0) : 0;
        state.lastStageMs = {
          probesMs: probesActive ? (perPassMs[0] ?? 0) : 0,
          restirMs: (perPassMs[off] ?? 0) + (perPassMs[off + 1] ?? 0) + (perPassMs[off + 2] ?? 0),
          denoiseMs,
          upsampleMs,
          totalMs: state.lastGiGpuMs,
          refitMs: state.lastRefitMs,
        };
        globalThis.__browserBenchProbe?.recordGiSample?.(
          state.lastGiGpuMs,
          state.lastStageMs,
          state.lastRefitMs,
        );
      }
    })
    .catch(() => {})
    .finally(() => {
      state.tsPending = false;
    });
}

/** Releases every GPU buffer, texture, and query set owned by `state`. */
export function destroyGiEngineState(state) {
  destroyGiTargets(state);
  for (const r of state.pendingDestroy?.splice?.(0) ?? []) r?.destroy?.();
  for (const p of state.probeTex) p?.texture?.destroy?.();
  for (const k of Object.keys(state.sceneBufs)) state.sceneBufs[k]?.buffer?.destroy?.();
  state.giUniformBuf?.destroy?.();
  for (const b of state.probeWarmupBufs ?? []) b?.destroy?.();
  for (const b of state.dnUniformBufs) b?.destroy?.();
  state.tsQuerySet?.destroy?.();
  state.tsResolveBuf?.destroy?.();
  state.tsReadBuf?.destroy?.();
}
