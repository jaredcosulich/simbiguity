// wgpu-bundles.js — GPURenderBundle key-validated caching, live pass-uniform
// refresh, and replay for GPU-driven static geometry segments. Recording lives
// in `wgpu-bundle-record.js`.

import { CommandBufferError, UNIFORMS } from "./command-decode.js";
import { computeWgpuViewport } from "./wgpu-bindgroups.js";
import { recordSegmentFromWords } from "./wgpu-bundle-record.js";
import { dispatchSegmentCull } from "./wgpu-cull.js";
import { closePass, openPass, resetPassEncState } from "./wgpu-frame.js";
import {
  PASS_UNIFORM_STRIDE_FLOATS,
  SLOT_LAYOUT,
  stampPassUniformMeta,
} from "./wgpu-uniforms.js";

const PROBE_ORIGIN_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeOrigin")].localFloatOffset;
const PROBE_SPACING_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeSpacing")].localFloatOffset;
const PROBE_COUNTS_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeCounts")].localFloatOffset;

/** Builds the render-bundle invalidation key covering target formats, viewport, and cache generations. */
export function computeSegmentBundleKey(exec, id, hashLo, hashHi, spec, vp, rtGiFlag) {
  const g1Gen = exec.group1Generation ?? 0;
  const pipeGen = exec.pipelineGeneration ?? 0;
  const meshGen = exec.meshGeneration ?? 0;
  const sampleCount = spec.sampleCount ?? 1;
  return `${id}:${hashLo}:${hashHi}:${spec.colorFormat}:${spec.colorCount}:${spec.hasDepth ? 1 : 0}:${sampleCount}:${vp.x},${vp.y},${vp.width},${vp.height}:${g1Gen}:${pipeGen}:${meshGen}:${rtGiFlag}`;
}

/** Releases GPU buffers and bind groups owned by one cached segment (deferring `.destroy()` when `exec` is active). */
export function destroySegmentGpuResources(seg, exec = null) {
  if (!seg) return;
  const bufs = [
    seg.passUniformBuffer,
    seg.drawUniformBuffer,
    seg.instanceBuffer,
    seg.boundsBuffer,
    seg.indirectArgsBuffer,
    seg.cullParamsBuffer,
  ].filter(Boolean);
  if (exec && Array.isArray(exec.pendingSegmentDestroy)) {
    for (const buf of bufs) exec.pendingSegmentDestroy.push(buf);
  } else {
    for (const buf of bufs) buf.destroy?.();
  }
  seg.passUniformBuffer = null;
  seg.drawUniformBuffer = null;
  seg.instanceBuffer = null;
  seg.boundsBuffer = null;
  seg.indirectArgsBuffer = null;
  seg.cullParamsBuffer = null;
  seg.group0BindGroup = null;
  seg.cullBindGroup = null;
  seg.bundle = null;
}

/** Destroys segment GPU buffers deferred mid-frame once the submitted GPU queue work completes. */
export function flushPendingSegmentDestroy(exec) {
  const queue = exec?.pendingSegmentDestroy;
  if (!queue || queue.length === 0) return;
  const batch = queue.splice(0, queue.length);
  const done = exec.device?.queue?.onSubmittedWorkDone?.();
  if (done && typeof done.then === "function") {
    done.then(
      () => { for (const buf of batch) buf.destroy?.(); },
      () => { for (const buf of batch) buf.destroy?.(); },
    );
  } else {
    for (const buf of batch) buf.destroy?.();
  }
}

/** Releases all cached segment GPU buffers on `exec` and clears `exec.segments`. */
export function destroyAllSegments(exec) {
  if (exec?.pendingSegmentDestroy?.length) {
    for (const buf of exec.pendingSegmentDestroy.splice(0)) buf.destroy?.();
  }
  if (!exec?.segments) return;
  for (const seg of exec.segments.values()) {
    destroySegmentGpuResources(seg);
  }
  exec.segments.clear();
}

function snapshotSegmentDrawState(exec) {
  const s = exec.state;
  return {
    currentId: s.currentId,
    blendMode: s.blendMode,
    depthTest: s.depthTest,
    depthWrite: s.depthWrite,
    cullMode: s.cullMode,
    boundMesh: s.boundMesh,
    boundTextures: [s.boundTextures[0], s.boundTextures[1], s.boundTextures[2]],
    heightView: s.heightView,
    fresnelLutView: s.fresnelLutView,
  };
}

function restoreSegmentDrawState(exec, snap) {
  const s = exec.state;
  s.currentId = snap.currentId;
  s.blendMode = snap.blendMode;
  s.depthTest = snap.depthTest;
  s.depthWrite = snap.depthWrite;
  s.cullMode = snap.cullMode;
  s.boundMesh = snap.boundMesh;
  s.boundTextures[0] = snap.boundTextures[0];
  s.boundTextures[1] = snap.boundTextures[1];
  s.boundTextures[2] = snap.boundTextures[2];
  s.heightView = snap.heightView;
  s.fresnelLutView = snap.fresnelLutView;
}

/** Refreshes `seg.passUniformBuffer` from live per-program pass uniforms with one `queue.writeBuffer`. */
export function refreshSegmentPassUniforms(exec, seg, spec, vp, rtGiFlag) {
  const activeProbeGrid = rtGiFlag > 1.5 ? (exec.giEngine?.activeProbeGrid ?? null) : null;
  const progs = seg.programOrder;
  const cpu = seg.passUniformCpu;
  for (let slot = 0; slot < progs.length; slot++) {
    const progId = progs[slot];
    const baseOff = slot * PASS_UNIFORM_STRIDE_FLOATS;
    const passView = exec.uniformPassViews
      ? exec.uniformPassViews[progId]
      : exec.uniformBank[progId].subarray(0, PASS_UNIFORM_STRIDE_FLOATS);
    stampPassUniformMeta(cpu, baseOff, passView, spec.width, spec.height, vp, rtGiFlag);
    if (activeProbeGrid && cpu[baseOff + PROBE_COUNTS_OFF + 3] <= 0.5) {
      cpu.set(activeProbeGrid.origin, baseOff + PROBE_ORIGIN_OFF);
      cpu.set(activeProbeGrid.spacing, baseOff + PROBE_SPACING_OFF);
      cpu.set(activeProbeGrid.counts, baseOff + PROBE_COUNTS_OFF);
    }
  }
  exec.device.queue.writeBuffer(seg.passUniformBuffer, 0, cpu, 0, progs.length * PASS_UNIFORM_STRIDE_FLOATS);
}

const RECORD_HOOKS = Object.freeze({
  computeBundleKey: computeSegmentBundleKey,
  destroyGpuResources: destroySegmentGpuResources,
  restoreDrawState: restoreSegmentDrawState,
  refreshPassUniforms: refreshSegmentPassUniforms,
});

function setSegmentViewportOnPass(frame, spec, vp) {
  const wvp = computeWgpuViewport(vp, spec.width, spec.height);
  if (
    frame.lastVpX !== wvp.x ||
    frame.lastVpY !== wvp.y ||
    frame.lastVpW !== wvp.width ||
    frame.lastVpH !== wvp.height
  ) {
    frame.pass.setViewport(wvp.x, wvp.y, wvp.width, wvp.height, 0, 1);
    frame.lastVpX = wvp.x;
    frame.lastVpY = wvp.y;
    frame.lastVpW = wvp.width;
    frame.lastVpH = wvp.height;
  }
}

/** Handles opcode 46 (`CullSegment`): dispatches GPU cull immediately if segment exists and no pass is open, else stashes planes. */
export function handleCullSegmentWord(exec, frame, id, f32, planesOffset) {
  const seg = exec.segments.get(id);
  if (seg && seg.hasBounds && seg.drawCount > 0 && !frame.pass) {
    dispatchSegmentCull(exec, frame, seg, f32, planesOffset);
    frame.culledSegments.add(id);
    return;
  }
  const copy = new Float32Array(24);
  for (let k = 0; k < 24; k++) copy[k] = f32[planesOffset + k];
  frame.pendingCullPlanes.set(id, copy);
}

/** Handles opcode 43 (`BeginSegment`): begins capturing the raw command slice until `EndSegment`. */
export function beginSegmentCapture(exec, frame, id, hashLo, hashHi, startWordIdx) {
  if (frame.capturingSegment) {
    throw new CommandBufferError(`nested BeginSegment ${id} inside segment ${frame.capturingSegment.id}`);
  }
  frame.capturingSegment = {
    id,
    hashLo,
    hashHi,
    startWordIdx,
    initialState: snapshotSegmentDrawState(exec),
  };
}

/** Handles opcode 44 (`EndSegment`): compiles the captured words into a `GPURenderBundle`, runs any pending cull, and executes it. */
export function endSegmentCapture(exec, frame, words, endWordIdx) {
  const cap = frame.capturingSegment;
  if (!cap) throw new CommandBufferError("EndSegment without matching BeginSegment");
  frame.capturingSegment = null;

  if (!frame.pass) openPass(exec, frame, null);
  const spec = frame.passSpec;
  const vp = exec.state.viewport;
  const rtGiFlag = exec.isRtGiFrameActive?.() ? 2.0 : 1.0;

  const prev = exec.segments.get(cap.id);
  if (prev) destroySegmentGpuResources(prev, exec);

  const segWords = words.slice(cap.startWordIdx, endWordIdx);
  const seg = {
    id: cap.id,
    hashLo: cap.hashLo,
    hashHi: cap.hashHi,
    words: segWords,
    f32: new Float32Array(segWords.buffer, segWords.byteOffset, segWords.length),
    initialState: cap.initialState,
    key: "",
    drawCount: 0,
    hasBounds: false,
    programOrder: [],
    passUniformBuffer: null,
    passUniformCpu: null,
    drawUniformBuffer: null,
    instanceBuffer: null,
    group0BindGroup: null,
    boundsBuffer: null,
    boundsCpu: null,
    indirectArgsBuffer: null,
    cullParamsBuffer: null,
    cullParamsBuf: null,
    cullParamsF32: null,
    cullParamsU32: null,
    cullBindGroup: null,
    lastCullPlanes: new Float32Array(24),
    hasLastCullPlanes: false,
    bundle: null,
  };

  recordSegmentFromWords(exec, seg, spec, vp, rtGiFlag, RECORD_HOOKS);
  exec.segments.set(cap.id, seg);
  exec.segmentStats.recorded += 1;

  if (seg.drawCount === 0 || !seg.bundle) return;

  const pendingPlanes = frame.pendingCullPlanes.get(cap.id);
  if (pendingPlanes && seg.hasBounds) {
    frame.pendingCullPlanes.delete(cap.id);
    closePass(frame);
    dispatchSegmentCull(exec, frame, seg, pendingPlanes, 0);
    frame.culledSegments.add(cap.id);
    openPass(exec, frame, null);
  }

  setSegmentViewportOnPass(frame, frame.passSpec, vp);
  frame.pass.executeBundles([seg.bundle]);
  frame.hasOps = true;
  resetPassEncState(frame);
}

/** Handles opcode 45 (`ReplaySegment`): refreshes pass uniforms, re-records on key mismatch, and calls `executeBundles`. */
export function replaySegment(exec, frame, id, hashLo, hashHi) {
  const seg = exec.segments.get(id);
  if (!seg || seg.hashLo !== hashLo || seg.hashHi !== hashHi) {
    if (exec.throwOnSegmentMiss !== false) {
      throw new CommandBufferError(
        `unknown segment (${id}, 0x${hashHi.toString(16)}_${hashLo.toString(16)}) on ReplaySegment`,
      );
    }
    exec.segmentMiss = true;
    return;
  }

  if (!frame.pass) openPass(exec, frame, null);
  const spec = frame.passSpec;
  const vp = exec.state.viewport;
  const rtGiFlag = exec.isRtGiFrameActive?.() ? 2.0 : 1.0;

  const wantKey = computeSegmentBundleKey(exec, id, hashLo, hashHi, spec, vp, rtGiFlag);
  if (seg.key !== wantKey) {
    recordSegmentFromWords(exec, seg, spec, vp, rtGiFlag, RECORD_HOOKS);
    exec.segmentStats.rerecorded += 1;
    // After re-recording, boundsBuffer & indirectArgsBuffer were recreated; if we
    // already culled the OLD buffer earlier in this frame, re-dispatch cull on the new one.
    const planes =
      frame.pendingCullPlanes.get(id) ?? (seg.hasLastCullPlanes ? seg.lastCullPlanes : null);
    if (planes && seg.hasBounds && seg.drawCount > 0) {
      frame.pendingCullPlanes.delete(id);
      closePass(frame);
      dispatchSegmentCull(exec, frame, seg, planes, 0);
      openPass(exec, frame, null);
    }
  } else {
    const pendingPlanes = frame.pendingCullPlanes.get(id);
    if (pendingPlanes && seg.hasBounds && seg.drawCount > 0) {
      frame.pendingCullPlanes.delete(id);
      closePass(frame);
      dispatchSegmentCull(exec, frame, seg, pendingPlanes, 0);
      openPass(exec, frame, null);
    }
    refreshSegmentPassUniforms(exec, seg, spec, vp, rtGiFlag);
  }

  if (seg.drawCount === 0 || !seg.bundle) return;

  setSegmentViewportOnPass(frame, frame.passSpec, vp);
  frame.pass.executeBundles([seg.bundle]);
  frame.hasOps = true;
  exec.segmentStats.replayed += 1;
  resetPassEncState(frame);
}
