// wgpu-restir-gi-dispatch.js — WebGPUExecutor uniform-bank extraction and
// ReSTIR GI frame dispatch hooks for SSR and SSS combine pipelines.

import { UNIFORMS } from "./command-decode.js";
import { invalidateGroup1BindGroupCache } from "./wgpu-bindgroups.js";
import { DEFAULT_GI_SCALE, clampGiScale, invertMat4 } from "./wgpu-restir-gi-layout.js";
import { SLOT_LAYOUT } from "./wgpu-uniforms.js";

const SLOT_VIEW_PROJ = UNIFORMS.indexOf("u_viewProj");
const SLOT_EYE = UNIFORMS.indexOf("u_eye");
const SLOT_EXPOSURE = UNIFORMS.indexOf("u_exposure");
const SLOT_AMBIENT = UNIFORMS.indexOf("u_ambient");
const SLOT_REPROJECT = UNIFORMS.indexOf("u_reproject");
const SLOT_INV_VIEW_PROJ = UNIFORMS.indexOf("u_invViewProj");
const SLOT_PROBE_ORIGIN = UNIFORMS.indexOf("u_probeOrigin");
const SLOT_PROBE_SPACING = UNIFORMS.indexOf("u_probeSpacing");
const SLOT_PROBE_COUNTS = UNIFORMS.indexOf("u_probeCounts");
const SLOT_SUBSURFACE = UNIFORMS.indexOf("u_subsurface");
const SLOT_BAKED_PARAMS = UNIFORMS.indexOf("u_bakedParams");

/** Reads a typed-array subarray of length `len` from uniform `bank` at `slot`. */
export function readBankSlice(bank, slot, len) {
  const off = SLOT_LAYOUT[slot].floatOffset;
  return bank.subarray(off, off + len);
}

function resolveCanvasDpr(exec) {
  const cw = exec?.canvas?.clientWidth;
  const bw = exec?.canvas?.width;
  if (typeof cw === "number" && cw > 0 && typeof bw === "number" && bw > cw) {
    return Math.max(1, Math.min(4, bw / cw));
  }
  return 1;
}

function resolveDispatchQuality(exec) {
  const govScale = exec.giQuality?.giScale ?? 1.0;
  const giSamples = exec.giQuality?.giSamples ?? 1.0;
  const dpr = resolveCanvasDpr(exec);
  if (Number.isFinite(govScale) && govScale < 0.999) {
    const baseScale = exec.rtGiScale ?? exec.giEngine?.giScale ?? DEFAULT_GI_SCALE;
    return { giScale: clampGiScale(baseScale * govScale), giSamples, dpr };
  }
  return { giSamples, dpr };
}

/** Dispatches `exec.giEngine` right before `Program::Ssr` using the active frame's uniforms/views. */
export function dispatchExecutorRtGi(exec, frame, closePassFn) {
  const ssrBank = exec.uniformBank[15];
  if (ssrBank[SLOT_LAYOUT[SLOT_BAKED_PARAMS].floatOffset] > 0.5) return;
  closePassFn(frame);
  const s = exec.state;
  const tgt = s.boundTarget;
  const width = tgt ? tgt.width : Math.max(1, exec.canvas.width | 0);
  const height = tgt ? tgt.height : Math.max(1, exec.canvas.height | 0);
  const prevDiffView = exec.giEngine.denoisedDiffuseView;
  const prevSpecView = exec.giEngine.denoisedSpecView;
  const velTarget = frame.velocityRendered ? exec.targets.get(35) : null;
  frame.giTs = exec.giEngine.dispatch(frame.encoder, {
    width,
    height,
    viewProj: readBankSlice(ssrBank, SLOT_VIEW_PROJ, 16),
    invViewProj: readBankSlice(ssrBank, SLOT_INV_VIEW_PROJ, 16),
    reproject: readBankSlice(ssrBank, SLOT_REPROJECT, 16),
    eye: readBankSlice(ssrBank, SLOT_EYE, 3),
    exposure: ssrBank[SLOT_LAYOUT[SLOT_EXPOSURE].floatOffset],
    ambientLux: ssrBank[SLOT_LAYOUT[SLOT_AMBIENT].floatOffset],
    probeOrigin: readBankSlice(ssrBank, SLOT_PROBE_ORIGIN, 4),
    probeSpacing: readBankSlice(ssrBank, SLOT_PROBE_SPACING, 4),
    probeCounts: readBankSlice(ssrBank, SLOT_PROBE_COUNTS, 4),
    cpuProbes: exec.probes,
    depthView: s.passViews[2],
    surfaceView: s.passViews[1],
    velocityView: velTarget?.attachments?.[0] ?? null,
    fallbackFloatView: exec.neutral.zeroFloat2d.view,
    fallbackDepthView: exec.neutral.depthOne.view,
    sssSurfaceMode: false,
    ...resolveDispatchQuality(exec),
  });
  if (
    (prevDiffView && exec.giEngine.denoisedDiffuseView !== prevDiffView) ||
    (prevSpecView && exec.giEngine.denoisedSpecView !== prevSpecView)
  ) {
    invalidateGroup1BindGroupCache(exec);
  }
  frame.giDispatched = true;
  frame.hasOps = true;
}

/** Dispatches `exec.giEngine` on SSS-enabled scenes (e.g. `flagship-room`) right before `Program::Sss` combine. */
export function dispatchExecutorRtGiForSss(exec, frame, closePassFn) {
  const sssBank = exec.uniformBank[17];
  if (sssBank[SLOT_LAYOUT[SLOT_SUBSURFACE].floatOffset + 1] <= 0.5) return;
  const pbrBank = exec.uniformBank[4];
  const expOff = SLOT_LAYOUT[SLOT_EXPOSURE].floatOffset;
  const bakedOff = SLOT_LAYOUT[SLOT_BAKED_PARAMS].floatOffset;
  sssBank[expOff] = pbrBank[expOff];
  for (let i = 0; i < 4; i++) sssBank[bakedOff + i] = pbrBank[bakedOff + i];
  frame.passDirty = true;
  frame.drawDirty = true;
  if (pbrBank[bakedOff] > 0.5) return;
  const sceneTgt = exec.targets.get(0);
  if (!sceneTgt || sceneTgt.attachments.length < 5) return;
  // Expose SCENE_TARGET attachment 3 (o_surface = spec.rgb) on t_src4 for sss.wgsl combine.
  exec.state.passViews[4] = sceneTgt.attachments[3];
  if (frame.giDispatched) return;
  closePassFn(frame);
  const vp = readBankSlice(pbrBank, SLOT_VIEW_PROJ, 16);
  const invVp = invertMat4(vp);
  const prevDiffView = exec.giEngine.denoisedDiffuseView;
  const prevSpecView = exec.giEngine.denoisedSpecView;
  const velTarget = frame.velocityRendered ? exec.targets.get(35) : null;
  frame.giTs = exec.giEngine.dispatch(frame.encoder, {
    width: sceneTgt.width,
    height: sceneTgt.height,
    viewProj: vp,
    invViewProj: invVp,
    reproject: vp,
    eye: readBankSlice(pbrBank, SLOT_EYE, 3),
    exposure: pbrBank[expOff],
    ambientLux: pbrBank[SLOT_LAYOUT[SLOT_AMBIENT].floatOffset],
    probeOrigin: readBankSlice(pbrBank, SLOT_PROBE_ORIGIN, 4),
    probeSpacing: readBankSlice(pbrBank, SLOT_PROBE_SPACING, 4),
    probeCounts: readBankSlice(pbrBank, SLOT_PROBE_COUNTS, 4),
    cpuProbes: exec.probes,
    depthView: sceneTgt.attachments[2],
    surfaceView: sceneTgt.attachments[3],
    velocityView: velTarget?.attachments?.[0] ?? null,
    fallbackFloatView: exec.neutral.zeroFloat2d.view,
    fallbackDepthView: exec.neutral.depthOne.view,
    sssSurfaceMode: true,
    ...resolveDispatchQuality(exec),
  });
  if (
    (prevDiffView && exec.giEngine.denoisedDiffuseView !== prevDiffView) ||
    (prevSpecView && exec.giEngine.denoisedSpecView !== prevSpecView)
  ) {
    invalidateGroup1BindGroupCache(exec);
  }
  frame.giDispatched = true;
  frame.hasOps = true;
}

/** Flushes deferred GI GPU resource destruction after the executor submits a frame. */
export function flushExecutorGiPendingDestroy(exec) {
  return exec?.giEngine?.flushPendingDestroy?.() ?? Promise.resolve(0);
}
