// wgpu-restir-gi-uniforms.js — Still-frame temporal amortisation selection and
// `GiParams` / `DenoiseParams` uniform buffer packing for `WebGpuGiEngine`.

/** À-trous wavelet step sizes across the 4 SVGF denoising passes. */
export const ATROUS_STEPS = [1, 2, 4, 8];
/** Number of rapid multi-bounce GPU probe warmup passes run once on frame 0. */
export const PROBE_WARMUP_PASSES = 4;
/** Consecutive still frames before ReSTIR drops to 1-in-2 checkerboard tracing. */
export const STILL_HALF_RATE_FRAMES = 16;
/** Consecutive still frames before ReSTIR drops to 1-in-4 quad tracing. */
export const STILL_QUARTER_RATE_FRAMES = 32;
/** Frame stride between GPU probe trace updates once the scene is still and warmed up. */
export const PROBE_STILL_STRIDE = 4;
/** Frame stride between GPU probe trace updates while walking or on reduced GI samples. */
export const PROBE_WALK_STRIDE = 3;

/**
 * Returns `true` when GPU irradiance probes should trace on this frame rather
 * than reusing the previous frame's atlas (amortised 1-in-3 while walking and
 * 1-in-4 once still-frame amortisation activates).
 */
export function shouldTraceProbesThisFrame({
  reducedSamples = false,
  stillFrames = 0,
  walking = undefined,
  probeFrame = 0,
  frameIndex = 0,
  hasActiveProbeView = false,
  amortMode = 0,
} = {}) {
  const isWalking = walking !== undefined ? Boolean(walking) : (reducedSamples || stillFrames === 0);
  const amortiseWalking =
    isWalking &&
    probeFrame > 0 &&
    (frameIndex % PROBE_WALK_STRIDE) !== 0 &&
    hasActiveProbeView;
  if (amortiseWalking) return false;
  return amortMode === 0 || probeFrame < 8 || (frameIndex % PROBE_STILL_STRIDE) === 0;
}

/** Computes the active still-frame temporal amortisation mode (`0`=full, `1`=1-in-2, `2`=1-in-4). */
export function selectStillAmortisation(stillFrames, enabled = true) {
  if (!enabled || stillFrames < STILL_HALF_RATE_FRAMES) {
    return { mode: 0, phase: 0, div: 1 };
  }
  if (stillFrames < STILL_QUARTER_RATE_FRAMES) {
    return { mode: 1, phase: (stillFrames - STILL_HALF_RATE_FRAMES) & 1, div: 2 };
  }
  return { mode: 2, phase: (stillFrames - STILL_QUARTER_RATE_FRAMES) & 3, div: 4 };
}

function hasCameraOrSceneMoved(state, params) {
  if (!state.hasPrevVp) return false;
  if (params.sceneMoving) return true;
  for (let i = 0; i < 16; i++) {
    if (Math.abs(state.prevVp[i] - params.viewProj[i]) > 1e-6) {
      return true;
    }
  }
  if (params.eye) {
    for (let i = 0; i < 3; i++) {
      if (Math.abs(state.prevEye[i] - params.eye[i]) > 1e-5) {
        return true;
      }
    }
  }
  return false;
}

/** Returns `true` when camera pose, lights, and scene geometry are all unchanged from the prior frame. */
export function isCameraAndSceneStill(state, params, lightsChanged, geomChanged) {
  if (!state.hasPrevVp || lightsChanged || geomChanged) {
    return false;
  }
  if (state.prevGiW > 0 && state.prevGiH > 0 && (state.prevGiW !== state.giW || state.prevGiH !== state.giH)) {
    return false;
  }
  return !hasCameraOrSceneMoved(state, params);
}

/** Writes all 6 `DenoiseParams` uniform buffers (temporal, 4 à-trous passes, and bilateral upsample). */
export function writeDenoiseUniforms(
  state,
  params,
  { hasVelocity, lightsChanged, geomChanged, stillSettled = false, walkingMode = false, amort, indirectCap },
) {
  const w = state.giW;
  const h = state.giH;
  const prevW = state.prevGiW > 0 ? state.prevGiW : w;
  const prevH = state.prevGiH > 0 ? state.prevGiH : h;
  const prevPacked = ((prevW & 0xffff) | ((prevH & 0xffff) << 16)) >>> 0;
  const dnFlags =
    (hasVelocity ? 1 : 0) |
    (lightsChanged ? 2 : 0) |
    (params.sssSurfaceMode ? 8 : 0) |
    (params.standalone ? 16 : 0) |
    (stillSettled ? 32 : 0) |
    ((amort.mode & 3) << 6) |
    ((amort.phase & 3) << 8) |
    (geomChanged ? 1024 : 0) |
    (walkingMode ? 2048 : 0);
  const resScale = Math.min(1, w / Math.max(1, state.fullW || w));
  const dnSteps = [0, ...ATROUS_STEPS.map((s) => Math.max(1, Math.round(s * resScale)))];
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
    state.dnU32[15] = prevPacked;
    state.dnF32.set(params.invViewProj, 16);
    state.dnF32.set(state.hasPrevVp ? state.prevVp : params.viewProj, 32);
    state.device.queue.writeBuffer(state.dnUniformBufs[k], 0, state.dnUniformRaw);
  }
  if (state.dnUniformBufs[5]) {
    state.dnU32[0] = (state.fullW || w) >>> 0;
    state.dnU32[1] = (state.fullH || h) >>> 0;
    state.dnU32[2] = state.frameIndex >>> 0;
    state.dnU32[3] = dnFlags >>> 0;
    state.dnF32[4] = w;
    state.dnF32[5] = h;
    state.dnU32[15] = prevPacked;
    state.device.queue.writeBuffer(state.dnUniformBufs[5], 0, state.dnUniformRaw);
  }
}

/** Writes `GiParams` and all 6 `DenoiseParams` uniform buffers for the active frame. */
export function writeGiFrameUniforms(state, params, probesActive, hasVelocity, lightsChanged) {
  const w = state.giW;
  const h = state.giH;
  const geomChanged = state.sceneChangedCountdown > 0;
  const camStill = isCameraAndSceneStill(state, params, lightsChanged, geomChanged);
  state.stillFrames = camStill ? state.stillFrames + 1 : 0;
  const amort = selectStillAmortisation(
    state.stillFrames,
    state.amortiseEnabled && params.amortise !== false,
  );
  state.amortiseMode = amort.mode;
  state.amortisePhase = amort.phase;
  const reducedGiSamples = Number.isFinite(params.giSamples) && params.giSamples < 0.75;
  const walkingMode = reducedGiSamples || hasCameraOrSceneMoved(state, params);
  state.walkingMode = walkingMode;
  const giFlags =
    (hasVelocity ? 1 : 0) |
    (probesActive ? 2 : 0) |
    (lightsChanged ? 4 : 0) |
    (params.standalone ? 8 : 0) |
    (params.sssSurfaceMode ? 16 : 0) |
    (state.stillFrames >= 8 ? 32 : 0) |
    (reducedGiSamples ? 64 : 0) |
    ((amort.mode & 3) << 7) |
    ((amort.phase & 3) << 9) |
    (walkingMode ? 2048 : 0);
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
  f32[36] = state.sampleSeq;
  const prevW = state.prevGiW > 0 ? state.prevGiW : w;
  const prevH = state.prevGiH > 0 ? state.prevGiH : h;
  u32[37] = ((prevW & 0xffff) | ((prevH & 0xffff) << 16)) >>> 0;
  const defaultSpatialRadius = Math.max(4.0, 10.0 * (w / Math.max(1, params.width || w)));
  f32[38] = params.spatialRadiusPx ?? defaultSpatialRadius;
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

  const stillSettled = state.stillFrames >= 8 && !walkingMode;
  writeDenoiseUniforms(state, params, {
    hasVelocity,
    lightsChanged,
    geomChanged,
    stillSettled,
    walkingMode,
    amort,
    indirectCap,
  });
  return amort;
}
