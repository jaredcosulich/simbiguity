// wgpu-restir-gi-state.js — State allocation, ping-pong targets, and
// timestamp-query telemetry for `WebGpuGiEngine`.

import {
  DEFAULT_GI_SCALE,
  DENOISE_PARAMS_BYTES,
  GI_PARAMS_BYTES,
  RESERVOIR_STRIDE_BYTES,
  clampGiScale,
  createStorageTex,
  selectGiResolution,
} from "./wgpu-restir-gi-layout.js";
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
  isCameraAndSceneStill,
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
    giW: 0,
    giH: 0,
    fullW: 0,
    fullH: 0,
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

/** Releases resolution-dependent reservoir buffers and GI/SVGF textures. */
export function destroyGiTargets(state) {
  for (const b of [state.resInit, ...state.resHist]) b?.destroy?.();
  for (const t of [
    ...state.gbuf, state.rawDiff, state.rawSpec,
    ...state.histDiff, ...state.histSpec, ...state.histMoments,
    ...state.atrousDiff, ...state.atrousSpec,
    state.upsampledDiff, state.upsampledSpec,
  ]) {
    t?.texture?.destroy?.();
  }
  state.resInit = null;
  state.resHist = [null, null];
  state.upsampledDiff = null;
  state.upsampledSpec = null;
}

/** Ensures ping-pong reservoirs, scaled GI targets, and full-res upsample targets match `selectGiResolution`. */
export function ensureGiTargets(state, fullW, fullH, overrideScale = undefined) {
  const fw = Math.max(1, fullW | 0);
  const fh = Math.max(1, fullH | 0);
  const effectiveScale = overrideScale !== undefined ? clampGiScale(overrideScale) : state.giScale;
  const { width, height } = selectGiResolution(fw, fh, effectiveScale);
  if (
    state.giW === width &&
    state.giH === height &&
    state.fullW === fw &&
    state.fullH === fh &&
    state.resInit
  ) {
    return;
  }
  destroyGiTargets(state);
  state.giW = width;
  state.giH = height;
  state.fullW = fw;
  state.fullH = fh;

  const U = globalThis.GPUBufferUsage;
  const resBytes = Math.max(64, width * height * RESERVOIR_STRIDE_BYTES);
  const mkRes = (label) => state.device.createBuffer({ label, size: resBytes, usage: U.STORAGE | U.COPY_DST });
  state.resInit = mkRes("gi-res-init");
  state.resHist = [mkRes("gi-res-hist-0"), mkRes("gi-res-hist-1")];
  state.gbuf = [createStorageTex(state.device, width, height, "gi-gbuf-0"), createStorageTex(state.device, width, height, "gi-gbuf-1")];
  state.rawDiff = createStorageTex(state.device, width, height, "gi-raw-diff");
  state.rawSpec = createStorageTex(state.device, width, height, "gi-raw-spec");
  state.histDiff = [createStorageTex(state.device, width, height, "dn-hist-diff-0"), createStorageTex(state.device, width, height, "dn-hist-diff-1")];
  state.histSpec = [createStorageTex(state.device, width, height, "dn-hist-spec-0"), createStorageTex(state.device, width, height, "dn-hist-spec-1")];
  state.histMoments = [createStorageTex(state.device, width, height, "dn-hist-mom-0"), createStorageTex(state.device, width, height, "dn-hist-mom-1")];
  state.atrousDiff = [createStorageTex(state.device, width, height, "dn-atrous-diff-0"), createStorageTex(state.device, width, height, "dn-atrous-diff-1")];
  state.atrousSpec = [createStorageTex(state.device, width, height, "dn-atrous-spec-0"), createStorageTex(state.device, width, height, "dn-atrous-spec-1")];
  if (width !== fw || height !== fh) {
    state.upsampledDiff = createStorageTex(state.device, fw, fh, "dn-upsample-diff");
    state.upsampledSpec = createStorageTex(state.device, fw, fh, "dn-upsample-spec");
    state.denoisedDiffuseView = state.upsampledDiff.view;
    state.denoisedSpecView = state.upsampledSpec.view;
    state.denoisedDiffuseTexture = state.upsampledDiff.texture;
    state.denoisedSpecTexture = state.upsampledSpec.texture;
  } else {
    state.upsampledDiff = null;
    state.upsampledSpec = null;
    state.denoisedDiffuseView = state.atrousDiff[1].view;
    state.denoisedSpecView = state.atrousSpec[1].view;
    state.denoisedDiffuseTexture = state.atrousDiff[1].texture;
    state.denoisedSpecTexture = state.atrousSpec[1].texture;
  }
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
    state.probeTex[0]?.texture?.destroy?.();
    state.probeTex[1]?.texture?.destroy?.();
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
  for (const p of state.probeTex) p?.texture?.destroy?.();
  for (const k of Object.keys(state.sceneBufs)) state.sceneBufs[k]?.buffer?.destroy?.();
  state.giUniformBuf?.destroy?.();
  for (const b of state.probeWarmupBufs ?? []) b?.destroy?.();
  for (const b of state.dnUniformBufs) b?.destroy?.();
  state.tsQuerySet?.destroy?.();
  state.tsResolveBuf?.destroy?.();
  state.tsReadBuf?.destroy?.();
}
