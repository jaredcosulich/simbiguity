// wgpu-restir-gi-passes.js — WGPT/WGRF scene buffer upload and compute-pass
// encoding for GPU triangle probes, ReSTIR GI, and 4-pass SVGF denoising.

import { combineLutSections, parseSceneBinHeader } from "./webgpu-photo-layout.js";
import { computeAutoProbeGridFromBvh } from "./wgpu-probe-grid.js";
import {
  computeBytesHash,
  parseRefitHeader,
  uploadOrGrowStorageBuffer,
} from "./wgpu-restir-gi-layout.js";
import {
  MAX_TS_PASSES,
  PROBE_WARMUP_PASSES,
  ensureGiTargets,
  ensureProbeTargets,
  resetGiHistory,
  writeGiFrameUniforms,
} from "./wgpu-restir-gi-state.js";

/** Rebuilds the group-0 scene storage bind group after any buffer reallocation. */
export function rebuildSceneBindGroup(state) {
  const mkBg = (label, ubo) =>
    state.device.createBindGroup({
      label,
      layout: state.layouts.group0Scene,
      entries: [
        { binding: 0, resource: { buffer: ubo } },
        { binding: 1, resource: { buffer: state.sceneBufs.bvh.buffer } },
        { binding: 2, resource: { buffer: state.sceneBufs.tri.buffer } },
        { binding: 3, resource: { buffer: state.sceneBufs.mat.buffer } },
        { binding: 4, resource: { buffer: state.sceneBufs.light.buffer } },
        { binding: 5, resource: { buffer: state.sceneBufs.area.buffer } },
        { binding: 6, resource: { buffer: state.sceneBufs.luts.buffer } },
      ],
    });
  state.g0SceneBg = mkBg("gi-g0-scene-bg", state.giUniformBuf);
  state.probeWarmupBgs = (state.probeWarmupBufs ?? []).map((ubo, k) => mkBg(`gi-g0-warmup-bg-${k}`, ubo));
}

/** Uploads a full `WGPT` scene buffer into GPU storage buffers and resets temporal history. */
export function applyFullTracePacket(state, bytes) {
  const h = parseSceneBinHeader(bytes);
  const luts = combineLutSections(bytes, h);
  state.lutOffsets = {
    essOffF32: luts.essOffF32,
    fresnelOffF32: luts.fresnelOffF32,
    iesOffF32: luts.iesOffF32,
  };
  state.sceneBufs.bvh = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.bvh, bytes.subarray(h.bvhOff, h.triOff), "gi-bvh").entry;
  state.sceneBufs.tri = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.tri, bytes.subarray(h.triOff, h.matOff), "gi-tri").entry;
  state.sceneBufs.mat = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.mat, bytes.subarray(h.matOff, h.lightOff), "gi-mat").entry;
  state.sceneBufs.light = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.light, bytes.subarray(h.lightOff, h.areaOff), "gi-light").entry;
  state.sceneBufs.area = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.area, bytes.subarray(h.areaOff, h.fresnelOff), "gi-area").entry;
  state.sceneBufs.luts = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.luts, luts.bytes, "gi-luts").entry;
  state.sceneHeader = {
    bvhNodeCount: h.bvhNodeCount,
    triCount: h.triCount,
    matCount: h.matCount,
    lightCount: h.lightCount,
    areaLightCount: h.areaLightCount,
  };
  state.autoProbeGrid = h.bvhNodeCount > 0 ? computeAutoProbeGridFromBvh(bytes, h.bvhOff) : null;
  rebuildSceneBindGroup(state);
  state.hasScene = true;
  state.fullUploadCount += 1;
  state.lastLightsHash = computeBytesHash(bytes, h.lightOff, h.fresnelOff);
  state.lightsChangedCountdown = 0;
  resetGiHistory(state);
  return { kind: "full", triCount: h.triCount, bvhNodeCount: h.bvhNodeCount };
}

/** Applies a compact `WGRF` delta packet in-place and triggers fast light-change adaptation. */
export function applyRefitTracePacket(state, bytes) {
  const h = parseRefitHeader(bytes);
  const rBvh = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.bvh, bytes.subarray(h.bvhOff, h.triOff), "gi-bvh");
  const rTri = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.tri, bytes.subarray(h.triOff, h.lightOff), "gi-tri");
  const rLight = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.light, bytes.subarray(h.lightOff, h.areaOff), "gi-light");
  const rArea = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.area, bytes.subarray(h.areaOff, h.totalBytes), "gi-area");
  state.sceneBufs.bvh = rBvh.entry;
  state.sceneBufs.tri = rTri.entry;
  state.sceneBufs.light = rLight.entry;
  state.sceneBufs.area = rArea.entry;
  state.sceneHeader = {
    ...state.sceneHeader,
    bvhNodeCount: h.bvhNodeCount,
    triCount: h.triCount,
    lightCount: h.lightCount,
    areaLightCount: h.areaLightCount,
  };
  if (rBvh.reallocated || rTri.reallocated || rLight.reallocated || rArea.reallocated) {
    rebuildSceneBindGroup(state);
  }
  state.refitCount += 1;
  const lightsHash = computeBytesHash(bytes, h.lightOff, h.totalBytes);
  if (state.lastLightsHash !== lightsHash) {
    state.lastLightsHash = lightsHash;
    state.lightsChangedCountdown = 3;
  } else {
    state.lightsChangedCountdown = Math.max(state.lightsChangedCountdown, 2);
  }
  return { kind: "refit", triCount: h.triCount, bvhNodeCount: h.bvhNodeCount };
}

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
) {
  runPass("gi-restir-initial", state.pipelines.restirInitial, state.g0SceneBg, state.device.createBindGroup({
    layout: state.layouts.g1Initial,
    entries: [
      { binding: 0, resource: probeReadView },
      { binding: 1, resource: state.linearSampler },
      { binding: 3, resource: depthView },
      { binding: 4, resource: surfaceView },
      { binding: 5, resource: { buffer: state.resInit } },
      { binding: 6, resource: state.gbuf[curIdx].view },
      { binding: 7, resource: state.rawSpec.view },
    ],
  }), wgX, wgY);

  runPass("gi-restir-temporal", state.pipelines.restirTemporal, state.g0UniformBg, state.device.createBindGroup({
    layout: state.layouts.g1Temporal,
    entries: [
      { binding: 5, resource: { buffer: state.resHist[curIdx] } },
      { binding: 8, resource: { buffer: state.resInit } },
      { binding: 9, resource: { buffer: state.resHist[prevIdx] } },
      { binding: 10, resource: velocityView },
      { binding: 11, resource: state.gbuf[curIdx].view },
      { binding: 12, resource: state.gbuf[prevIdx].view },
    ],
  }), wgX, wgY);

  runPass("gi-restir-spatial", state.pipelines.restirSpatial, state.g0SceneBg, state.device.createBindGroup({
    layout: state.layouts.g1Spatial,
    entries: [
      { binding: 8, resource: { buffer: state.resHist[curIdx] } },
      { binding: 11, resource: state.gbuf[curIdx].view },
      { binding: 13, resource: state.rawDiff.view },
    ],
  }), wgX, wgY);
}

/** Encodes SVGF temporal accumulation followed by 2 (reduced) or 4 edge-stopping à-trous wavelet passes. */
export function encodeDenoisePasses(state, runPass, surfaceView, velocityView, prevIdx, curIdx, wgX, wgY, reducedSamples = false) {
  runPass("dn-temporal", state.pipelines.denoiseTemporal, state.dnG0Bgs[0], state.device.createBindGroup({
    layout: state.layouts.g1DnTemporal,
    entries: [
      { binding: 0, resource: state.rawDiff.view },
      { binding: 1, resource: state.rawSpec.view },
      { binding: 2, resource: state.histDiff[prevIdx].view },
      { binding: 3, resource: state.histSpec[prevIdx].view },
      { binding: 4, resource: state.histMoments[prevIdx].view },
      { binding: 5, resource: state.gbuf[curIdx].view },
      { binding: 6, resource: state.gbuf[prevIdx].view },
      { binding: 7, resource: velocityView },
      { binding: 9, resource: state.histDiff[curIdx].view },
      { binding: 10, resource: state.histSpec[curIdx].view },
      { binding: 11, resource: state.histMoments[curIdx].view },
    ],
  }), wgX, wgY);

  const pairs = reducedSamples
    ? [
        [state.histDiff[curIdx].view, state.histSpec[curIdx].view, state.atrousDiff[0].view, state.atrousSpec[0].view],
        [state.atrousDiff[0].view, state.atrousSpec[0].view, state.atrousDiff[1].view, state.atrousSpec[1].view],
      ]
    : [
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
        { binding: 5, resource: state.gbuf[curIdx].view },
        { binding: 8, resource: surfaceView },
        { binding: 9, resource: outD },
        { binding: 10, resource: outS },
      ],
    }), wgX, wgY);
  }
  state.denoisedDiffuseView = state.atrousDiff[1].view;
  state.denoisedSpecView = state.atrousSpec[1].view;
}

/** Encodes a full GI frame (probes -> ReSTIR GI -> 4-pass SVGF denoiser) into `encoder`. */
export function encodeGiFrame(state, encoder, params) {
  if (!state.hasScene || !state.g0SceneBg) {
    return { hasTimestamps: false, queryCount: 0, probesActive: false };
  }
  const reducedSamples = Number.isFinite(params.giSamples) && params.giSamples < 0.75;
  ensureGiTargets(state, params.width, params.height, params.giScale ?? 1.0);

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
  writeGiFrameUniforms(state, effParams, probesActive, hasVelocity, lightsChanged);

  const recordTs = Boolean(state.tsQuerySet && !state.tsPending);
  let passIdx = 0;
  const runPass = (label, pipe, g0, g1, dx, dy = 1) => {
    const desc = { label };
    if (recordTs && passIdx < MAX_TS_PASSES) {
      desc.timestampWrites = {
        querySet: state.tsQuerySet,
        beginningOfPassWriteIndex: passIdx * 2,
        endOfPassWriteIndex: passIdx * 2 + 1,
      };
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
  let probeDispatched = false;
  if (probesActive) {
    const amortiseProbe = reducedSamples && state.probeFrame > 0 && (state.frameIndex & 1) === 1 && state.activeProbeEntry?.view;
    if (amortiseProbe) {
      probeReadView = state.activeProbeEntry.view;
    } else {
      probeReadView = encodeProbeTracePass(state, encoder, runPass, effParams);
      probeDispatched = true;
    }
  } else {
    state.activeProbeEntry = null;
  }

  const depthView = params.depthView ?? params.fallbackDepthView;
  const surfaceView = params.surfaceView ?? params.fallbackFloatView;
  const velocityView = params.velocityView ?? params.fallbackFloatView;

  encodeRestirGiPasses(state, runPass, probeReadView, depthView, surfaceView, velocityView, prevIdx, curIdx, wgX, wgY);
  encodeDenoisePasses(state, runPass, surfaceView, velocityView, prevIdx, curIdx, wgX, wgY, reducedSamples);

  const queryCount = recordTs ? Math.min(passIdx * 2, MAX_TS_PASSES * 2) : 0;
  if (queryCount > 0) {
    encoder.resolveQuerySet(state.tsQuerySet, 0, queryCount, state.tsResolveBuf, 0);
    encoder.copyBufferToBuffer(state.tsResolveBuf, 0, state.tsReadBuf, 0, queryCount * 8);
  }

  state.prevVp.set(params.viewProj);
  state.hasPrevVp = true;
  state.frameIndex += 1;
  if (state.lightsChangedCountdown > 0) state.lightsChangedCountdown -= 1;
  return { hasTimestamps: queryCount > 0, queryCount, probesActive: probeDispatched };
}
