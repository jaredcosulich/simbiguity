// wgpu-restir-gi-state.js — State allocation, uniform packing, ping-pong
// targets, and timestamp-query telemetry for `WebGpuGiEngine`.

import {
  DENOISE_PARAMS_BYTES,
  GI_PARAMS_BYTES,
  RESERVOIR_STRIDE_BYTES,
  createStorageTex,
  selectGiResolution,
} from "./wgpu-restir-gi-layout.js";

/** À-trous wavelet step sizes across the 4 SVGF denoising passes. */
export const ATROUS_STEPS = [1, 2, 4, 8];
/** Maximum compute passes timed per frame via WebGPU `timestamp-query`. */
export const MAX_TS_PASSES = 10;
/** Number of rapid multi-bounce GPU probe warmup passes run once on frame 0. */
export const PROBE_WARMUP_PASSES = 4;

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
  const dnUniformBufs = [0, 1, 2, 3, 4].map((k) =>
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
    giW: 0,
    giH: 0,
    frameIndex: 0,
    stillFrames: 0,
    probeFrame: 0,
    prevVp: new Float32Array(16),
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
    denoisedDiffuseView: null,
    denoisedSpecView: null,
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
  };
}

/** Resets temporal reservoir and SVGF accumulation counters. */
export function resetGiHistory(state) {
  state.frameIndex = 0;
  state.stillFrames = 0;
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
  ]) {
    t?.texture?.destroy?.();
  }
  state.resInit = null;
  state.resHist = [null, null];
}

/** Ensures ping-pong reservoirs and denoising textures match `selectGiResolution(fullW, fullH, _, giScale)`. */
export function ensureGiTargets(state, fullW, fullH, giScale = 1.0) {
  const { width, height } = selectGiResolution(fullW, fullH, undefined, giScale);
  if (state.giW === width && state.giH === height && state.resInit) return;
  destroyGiTargets(state);
  state.giW = width;
  state.giH = height;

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
  state.denoisedDiffuseView = state.atrousDiff[1].view;
  state.denoisedSpecView = state.atrousSpec[1].view;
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

/** Writes `GiParams` and all 5 `DenoiseParams` uniform buffers for the active frame. */
export function writeGiFrameUniforms(state, params, probesActive, hasVelocity, lightsChanged) {
  const w = state.giW;
  const h = state.giH;
  let camStill = state.hasPrevVp && !lightsChanged;
  if (camStill) {
    for (let i = 0; i < 16; i++) {
      if (Math.abs(state.prevVp[i] - params.viewProj[i]) > 1e-6) {
        camStill = false;
        break;
      }
    }
  }
  state.stillFrames = camStill ? state.stillFrames + 1 : 0;
  const reducedGiSamples = Number.isFinite(params.giSamples) && params.giSamples < 0.75;
  const giFlags =
    (hasVelocity ? 1 : 0) |
    (probesActive ? 2 : 0) |
    (lightsChanged ? 4 : 0) |
    (params.standalone ? 8 : 0) |
    (params.sssSurfaceMode ? 16 : 0) |
    (state.stillFrames >= 8 ? 32 : 0) |
    (reducedGiSamples ? 64 : 0);
  const expVal = Math.max(params.exposure ?? 1e-3, 1e-12);
  // Demodulated indirect radiance (pre-albedo) uses a 4x wider firefly cap than
  // pathtrace.wgsl's post-albedo 6.0/exp clamp so dark surfaces (~0.25 albedo)
  // are never darkened while still suppressing extreme grazing fireflies.
  const indirectCap = params.indirectCap ?? (24.0 / expVal);
  const sky = params.sky ?? [params.ambientLux / Math.PI, params.ambientLux / Math.PI, params.ambientLux / Math.PI];

  const u32 = state.giU32;
  const f32 = state.giF32;
  u32[0] = w >>> 0;
  u32[1] = h >>> 0;
  u32[2] = state.frameIndex >>> 0;
  u32[3] = giFlags >>> 0;
  u32[4] = state.sceneHeader.triCount >>> 0;
  u32[5] = state.sceneHeader.bvhNodeCount >>> 0;
  u32[6] = state.sceneHeader.lightCount >>> 0;
  u32[7] = state.sceneHeader.areaLightCount >>> 0;
  u32[8] = state.lutOffsets.essOffF32 >>> 0;
  u32[9] = state.lutOffsets.fresnelOffF32 >>> 0;
  u32[10] = state.lutOffsets.iesOffF32 >>> 0;
  u32[11] = state.seed >>> 0;
  f32[12] = params.eye[0]; f32[13] = params.eye[1]; f32[14] = params.eye[2]; f32[15] = expVal;
  f32[16] = sky[0]; f32[17] = sky[1]; f32[18] = sky[2]; f32[19] = indirectCap;

  const pOrig = params.probeOrigin ?? [0, 0, 0, 0.05];
  const pSpac = params.probeSpacing ?? [1, 1, 1, 1];
  const pCnt = params.probeCounts ?? [0, 0, 0, 0];
  for (let i = 0; i < 4; i++) {
    f32[20 + i] = pOrig[i];
    f32[24 + i] = pSpac[i];
    f32[28 + i] = probesActive ? pCnt[i] : 0;
  }
  const maxProbeDist = probesActive
    ? Math.max(pSpac[0] * pCnt[0], pSpac[1] * pCnt[1], pSpac[2] * pCnt[2], 4.0) * 1.5
    : 16.0;
  f32[32] = 0.85;
  f32[33] = maxProbeDist;
  f32[34] = reducedGiSamples ? 32.0 : 64.0;
  f32[36] = 0.0;
  f32[37] = 0.0;
  f32[38] = params.spatialRadiusPx ?? 10.0;
  f32[39] = params.width / w;
  f32.set(params.invViewProj, 40);
  f32.set(state.hasPrevVp ? state.prevVp : params.viewProj, 56);
  f32.set(params.reproject ?? params.viewProj, 72);
  if (probesActive && state.probeFrame === 0) {
    for (let k = 0; k < PROBE_WARMUP_PASSES; k++) {
      f32[35] = k;
      state.device.queue.writeBuffer(state.probeWarmupBufs[k], 0, state.giUniformRaw);
    }
    f32[35] = PROBE_WARMUP_PASSES;
  } else {
    f32[35] = state.probeFrame;
  }
  state.device.queue.writeBuffer(state.giUniformBuf, 0, state.giUniformRaw);

  const dnFlags = (hasVelocity ? 1 : 0) | (lightsChanged ? 2 : 0) | (params.sssSurfaceMode ? 8 : 0);
  const dnSteps = [0, ...ATROUS_STEPS];
  for (let k = 0; k < dnSteps.length; k++) {
    state.dnU32[0] = w >>> 0;
    state.dnU32[1] = h >>> 0;
    state.dnU32[2] = state.frameIndex >>> 0;
    state.dnU32[3] = (dnFlags | (k === 1 ? 4 : 0)) >>> 0;
    state.dnF32[4] = dnSteps[k];
    state.dnF32[5] = params.alphaMin ?? 0.015;
    state.dnF32[6] = params.phiColor ?? 6.0;
    state.dnF32[7] = params.phiNormal ?? 64.0;
    state.dnF32[8] = params.phiDepth ?? 1.5;
    state.dnF32[9] = params.maxHistory ?? 128.0;
    state.dnF32[10] = indirectCap;
    state.dnF32[11] = params.specPhiColor ?? 3.0;
    state.dnF32[12] = params.eye[0];
    state.dnF32[13] = params.eye[1];
    state.dnF32[14] = params.eye[2];
    state.dnF32[15] = 0;
    state.dnF32.set(params.invViewProj, 16);
    state.dnF32.set(state.hasPrevVp ? state.prevVp : params.viewProj, 32);
    state.device.queue.writeBuffer(state.dnUniformBufs[k], 0, state.dnUniformRaw);
  }
}

/** Maps resolved GPU timestamp queries into per-stage millisecond telemetry. */
export function startGiTimestampReadback(state, queryCount, probesActive) {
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
        let denoiseMs = 0;
        for (let i = off + 3; i < perPassMs.length; i++) denoiseMs += perPassMs[i];
        state.lastStageMs = {
          probesMs: probesActive ? (perPassMs[0] ?? 0) : 0,
          restirMs: (perPassMs[off] ?? 0) + (perPassMs[off + 1] ?? 0) + (perPassMs[off + 2] ?? 0),
          denoiseMs,
          totalMs: state.lastGiGpuMs,
        };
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
