// wgpu-restir-gi-passes.js — Compute-pass encoding for GPU triangle probes,
// ReSTIR GI, 4-pass SVGF denoising, and joint-bilateral upsampling.

import {
  MAX_TS_PASSES,
  PROBE_WARMUP_PASSES,
  ensureGiTargets,
  ensureProbeTargets,
  shouldTraceProbesThisFrame,
  writeGiFrameUniforms,
} from "./wgpu-restir-gi-state.js";
export {
  applyFullTracePacket,
  applyRefitTracePacket,
  applySparseRefitRuns,
  rebuildSceneBindGroup,
} from "./wgpu-restir-gi-upload.js";

/** Encodes the GPU triangle-traced irradiance probe pass when a probe grid is active. */
export function encodeProbeTracePass(state, encoder, runPass, params) {
  const pCnt = params.probeCounts;
  const totalProbes = Math.max(1, Math.round(pCnt[0]) * Math.round(pCnt[1]) * Math.round(pCnt[2]));
  const targetTex = state.probeTex[state.probePing];
  if (
    !state.probeSeeded &&
    params.cpuProbes?.texture &&
    params.cpuProbes.width === targetTex.width &&
    params.cpuProbes.height === targetTex.height
  ) {
    encoder.copyTextureToTexture(
      { texture: params.cpuProbes.texture },
      { texture: targetTex.texture },
      [targetTex.width, targetTex.height, 1],
    );
    state.probeSeeded = true;
  }
  const mkProbeBg = (srcIdx, dstIdx) =>
    state.device.createBindGroup({
      layout: state.layouts.g1Probe,
      entries: [
        { binding: 0, resource: state.probeTex[srcIdx].view },
        { binding: 1, resource: state.linearSampler },
        { binding: 2, resource: state.probeTex[dstIdx].view },
      ],
    });
  if (state.probeFrame === 0 && state.probeWarmupBgs?.length === PROBE_WARMUP_PASSES) {
    for (let k = 0; k < PROBE_WARMUP_PASSES; k++) {
      const s = state.probePing;
      const d = 1 - s;
      const pass = encoder.beginComputePass({ label: `gi-probe-warmup-${k}` });
      pass.setPipeline(state.pipelines.probeTrace);
      pass.setBindGroup(0, state.probeWarmupBgs[k]);
      pass.setBindGroup(1, mkProbeBg(s, d));
      pass.dispatchWorkgroups(totalProbes, 1, 1);
      pass.end();
      state.probePing = d;
      state.probeFrame += 1;
    }
  }
  const srcIdx = state.probePing;
  const dstIdx = 1 - state.probePing;
  runPass("gi-probe-trace", state.pipelines.probeTrace, state.g0SceneBg, mkProbeBg(srcIdx, dstIdx), totalProbes, 1);
  state.probePing = dstIdx;
  state.probeFrame += 1;
  state.activeProbeEntry = state.probeTex[dstIdx];
  return state.probeTex[dstIdx].view;
}

/** Encodes ReSTIR GI initial sampling, decoupled temporal reuse, and spatial reuse passes. */
export function encodeRestirGiPasses(
  state,
  runPass,
  probeReadView,
  depthView,
  surfaceView,
  velocityView,
  prevIdx,
  curIdx,
  wgX,
  wgY,
  extra = {},
) {
  const prevGbufIdx = extra.prevGbufIdx ?? prevIdx;
  const curGbufIdx = extra.curGbufIdx ?? curIdx;
  const prevResIdx = extra.prevResIdx ?? prevIdx;
  const curResIdx = extra.curResIdx ?? curIdx;
  runPass("gi-restir-initial", state.pipelines.restirInitial, state.g0SceneBg, state.device.createBindGroup({
    layout: state.layouts.g1Initial,
    entries: [
      { binding: 0, resource: probeReadView },
      { binding: 1, resource: state.linearSampler },
      { binding: 3, resource: depthView },
      { binding: 4, resource: surfaceView },
      { binding: 5, resource: { buffer: state.resInit } },
      { binding: 6, resource: state.gbuf[curGbufIdx].view },
      { binding: 7, resource: state.rawSpec.view },
    ],
  }), wgX, wgY);

  const readResIdx = prevResIdx === curResIdx ? 1 - curResIdx : prevResIdx;
  runPass("gi-restir-temporal", state.pipelines.restirTemporal, state.g0UniformBg, state.device.createBindGroup({
    layout: state.layouts.g1Temporal,
    entries: [
      { binding: 5, resource: { buffer: state.resHist[curResIdx] } },
      { binding: 8, resource: { buffer: state.resInit } },
      { binding: 9, resource: { buffer: state.resHist[readResIdx] } },
      { binding: 10, resource: velocityView },
      { binding: 11, resource: state.gbuf[curGbufIdx].view },
      { binding: 12, resource: state.gbuf[prevGbufIdx].view },
    ],
  }), wgX, wgY);

  runPass("gi-restir-spatial", state.pipelines.restirSpatial, state.g0SceneBg, state.device.createBindGroup({
    layout: state.layouts.g1Spatial,
    entries: [
      { binding: 8, resource: { buffer: state.resHist[curResIdx] } },
      { binding: 11, resource: state.gbuf[curGbufIdx].view },
      { binding: 12, resource: state.histMoments[prevIdx].view },
      { binding: 13, resource: state.rawDiff.view },
    ],
  }), wgX, wgY);
}

/** Encodes SVGF temporal accumulation, 2 (reduced) or 4 à-trous passes, and optional bilateral upsample. */
export function encodeDenoisePasses(
  state,
  runPass,
  surfaceView,
  velocityView,
  prevIdx,
  curIdx,
  wgX,
  wgY,
  extra = {},
) {
  const opts = typeof extra === "boolean" ? { reducedSamples: extra } : extra;
  const prevGbufIdx = opts.prevGbufIdx ?? prevIdx;
  const curGbufIdx = opts.curGbufIdx ?? curIdx;
  const reducedSamples = Boolean(opts.reducedSamples);
  runPass("dn-temporal", state.pipelines.denoiseTemporal, state.dnG0Bgs[0], state.device.createBindGroup({
    layout: state.layouts.g1DnTemporal,
    entries: [
      { binding: 0, resource: state.rawDiff.view },
      { binding: 1, resource: state.rawSpec.view },
      { binding: 2, resource: state.histDiff[prevIdx].view },
      { binding: 3, resource: state.histSpec[prevIdx].view },
      { binding: 4, resource: state.histMoments[prevIdx].view },
      { binding: 5, resource: state.gbuf[curGbufIdx].view },
      { binding: 6, resource: state.gbuf[prevGbufIdx].view },
      { binding: 7, resource: velocityView },
      { binding: 9, resource: state.histDiff[curIdx].view },
      { binding: 10, resource: state.histSpec[curIdx].view },
      { binding: 11, resource: state.histMoments[curIdx].view },
    ],
  }), wgX, wgY);

  // Always run all 4 à-trous wavelet passes (~0.8% of total GI time) so no walking
  // or reduced-samples rung ever outputs under-filtered firefly speckle.
  const pairs = [
    [state.histDiff[curIdx].view, state.histSpec[curIdx].view, state.atrousDiff[0].view, state.atrousSpec[0].view],
    [state.atrousDiff[0].view, state.atrousSpec[0].view, state.atrousDiff[1].view, state.atrousSpec[1].view],
    [state.atrousDiff[1].view, state.atrousSpec[1].view, state.atrousDiff[0].view, state.atrousSpec[0].view],
    [state.atrousDiff[0].view, state.atrousSpec[0].view, state.atrousDiff[1].view, state.atrousSpec[1].view],
  ];
  for (let k = 0; k < pairs.length; k++) {
    const [inD, inS, outD, outS] = pairs[k];
    runPass(`dn-atrous-${k}`, state.pipelines.denoiseAtrous, state.dnG0Bgs[k + 1], state.device.createBindGroup({
      layout: state.layouts.g1DnAtrous,
      entries: [
        { binding: 0, resource: inD },
        { binding: 1, resource: inS },
        { binding: 4, resource: state.histMoments[curIdx].view },
        { binding: 5, resource: state.gbuf[curGbufIdx].view },
        { binding: 8, resource: surfaceView },
        { binding: 9, resource: outD },
        { binding: 10, resource: outS },
      ],
    }), wgX, wgY);
  }

  const needUpsample =
    state.giW !== (state.fullW || state.giW) || state.giH !== (state.fullH || state.giH);
  if (needUpsample && state.upsampledDiff && state.upsampledSpec && state.pipelines.denoiseUpsample && opts.depthView) {
    const fullWgX = Math.ceil((state.fullW || state.giW) / 8);
    const fullWgY = Math.ceil((state.fullH || state.giH) / 8);
    runPass("dn-upsample", state.pipelines.denoiseUpsample, state.dnG0Bgs[5], state.device.createBindGroup({
      layout: state.layouts.g1DnUpsample,
      entries: [
        { binding: 0, resource: state.atrousDiff[1].view },
        { binding: 1, resource: state.atrousSpec[1].view },
        { binding: 2, resource: opts.depthView },
        { binding: 5, resource: state.gbuf[curGbufIdx].view },
        { binding: 9, resource: state.upsampledDiff.view },
        { binding: 10, resource: state.upsampledSpec.view },
      ],
    }), fullWgX, fullWgY);
    state.denoisedDiffuseView = state.upsampledDiff.view;
    state.denoisedSpecView = state.upsampledSpec.view;
    state.denoisedDiffuseTexture = state.upsampledDiff.texture;
    state.denoisedSpecTexture = state.upsampledSpec.texture;
    return true;
  }

  state.denoisedDiffuseView = state.atrousDiff[1].view;
  state.denoisedSpecView = state.atrousSpec[1].view;
  state.denoisedDiffuseTexture = state.atrousDiff[1].texture;
  state.denoisedSpecTexture = state.atrousSpec[1].texture;
  return false;
}

/** Encodes a full GI frame (probes -> ReSTIR GI -> 4-pass SVGF denoiser -> optional bilateral upsample). */
export function encodeGiFrame(state, encoder, params) {
  if (!state.hasScene || !state.g0SceneBg) {
    return { hasTimestamps: false, queryCount: 0, probesActive: false, upsampleActive: false };
  }
  const reducedSamples = Number.isFinite(params.giSamples) && params.giSamples < 0.75;
  ensureGiTargets(state, params.width, params.height, params.giScale, params.dpr ?? 1);

  const wgX = Math.ceil(state.giW / 8);
  const wgY = Math.ceil(state.giH / 8);
  const prevIdx = state.frameIndex & 1;
  const curIdx = 1 - prevIdx;
  const hasCpuGrid = Boolean(params.probeCounts && params.probeCounts[3] > 0.5);
  const autoGrid = !hasCpuGrid ? state.autoProbeGrid : null;
  const effParams = autoGrid
    ? {
        ...params,
        probeOrigin: autoGrid.origin,
        probeSpacing: autoGrid.spacing,
        probeCounts: autoGrid.counts,
      }
    : params;
  const probesActive =
    Boolean(effParams.probeCounts && effParams.probeCounts[3] > 0.5) &&
    ensureProbeTargets(state, effParams.cpuProbes, effParams.probeCounts);
  state.activeProbeGrid = probesActive
    ? {
        origin: effParams.probeOrigin,
        spacing: effParams.probeSpacing,
        counts: effParams.probeCounts,
      }
    : null;
  const hasVelocity = Boolean(effParams.velocityView);
  const lightsChanged = state.lightsChangedCountdown > 0;
  const amort = writeGiFrameUniforms(state, effParams, probesActive, hasVelocity, lightsChanged);

  const activeWgX = amort.mode === 0 ? wgX : Math.ceil(Math.ceil(state.giW / 2) / 8);
  const activeWgY = amort.mode === 2 ? Math.ceil(Math.ceil(state.giH / 2) / 8) : wgY;
  const prevGbufIdx = state.gbufIdx;
  const curGbufIdx = amort.mode === 0 ? 1 - state.gbufIdx : state.gbufIdx;
  const prevResIdx = state.resHistIdx;
  const curResIdx = amort.mode === 0 ? 1 - state.resHistIdx : state.resHistIdx;

  const recordTs = Boolean(state.tsQuerySet && !state.tsPending);
  let passIdx = 0;
  const passLabels = [];
  const runPass = (label, pipe, g0, g1, dx, dy = 1) => {
    const desc = { label };
    if (recordTs && passIdx < MAX_TS_PASSES) {
      desc.timestampWrites = {
        querySet: state.tsQuerySet,
        beginningOfPassWriteIndex: passIdx * 2,
        endOfPassWriteIndex: passIdx * 2 + 1,
      };
      passLabels.push(label);
    }
    passIdx += 1;
    const pass = encoder.beginComputePass(desc);
    pass.setPipeline(pipe);
    pass.setBindGroup(0, g0);
    pass.setBindGroup(1, g1);
    pass.dispatchWorkgroups(dx, dy, 1);
    pass.end();
  };

  let probeReadView = effParams.fallbackFloatView;
  let probePassRan = false;
  if (probesActive) {
    const shouldTraceProbes = shouldTraceProbesThisFrame({
      reducedSamples,
      stillFrames: state.stillFrames,
      walking: Boolean(state.walkingMode),
      probeFrame: state.probeFrame,
      frameIndex: state.frameIndex,
      hasActiveProbeView: Boolean(state.activeProbeEntry?.view),
      amortMode: amort.mode,
    });
    if (shouldTraceProbes) {
      probeReadView = encodeProbeTracePass(state, encoder, runPass, effParams);
      probePassRan = true;
    } else {
      probeReadView = state.probeTex[state.probePing].view;
      state.activeProbeEntry = state.probeTex[state.probePing];
    }
  } else {
    state.activeProbeEntry = null;
  }

  const depthView = effParams.depthView ?? effParams.fallbackDepthView;
  const surfaceView = effParams.surfaceView ?? effParams.fallbackFloatView;
  const velocityView = effParams.velocityView ?? effParams.fallbackFloatView;

  encodeRestirGiPasses(
    state,
    runPass,
    probeReadView,
    depthView,
    surfaceView,
    velocityView,
    prevIdx,
    curIdx,
    activeWgX,
    activeWgY,
    { prevGbufIdx, curGbufIdx, prevResIdx, curResIdx },
  );
  const upsampleActive = encodeDenoisePasses(
    state,
    runPass,
    surfaceView,
    velocityView,
    prevIdx,
    curIdx,
    wgX,
    wgY,
    { prevGbufIdx, curGbufIdx, depthView, reducedSamples },
  );

  const queryCount = recordTs ? Math.min(passIdx * 2, MAX_TS_PASSES * 2) : 0;
  if (queryCount > 0) {
    encoder.resolveQuerySet(state.tsQuerySet, 0, queryCount, state.tsResolveBuf, 0);
    encoder.copyBufferToBuffer(state.tsResolveBuf, 0, state.tsReadBuf, 0, queryCount * 8);
  }

  state.gbufIdx = curGbufIdx;
  state.resHistIdx = curResIdx;
  if (amort.mode === 0 || amort.phase === amort.div - 1) {
    state.sampleSeq += 1;
  }
  state.prevVp.set(params.viewProj);
  if (params.eye) state.prevEye.set(params.eye);
  state.hasPrevVp = true;
  state.prevGiW = state.giW;
  state.prevGiH = state.giH;
  state.frameIndex += 1;
  if (state.lightsChangedCountdown > 0) state.lightsChangedCountdown -= 1;
  if (state.sceneChangedCountdown > 0) state.sceneChangedCountdown -= 1;
  return {
    hasTimestamps: queryCount > 0,
    queryCount,
    probesActive: probePassRan,
    upsampleActive,
    passLabels,
    amortiseMode: amort.mode,
    amortiseDiv: amort.div,
  };
}
