// wgpu-restir-gi-upload.js — WGPT full trace-scene upload, sparse/full WGRF
// incremental BVH/triangle patching, and group-0 scene bind-group management.

import { combineLutSections, parseSceneBinHeader } from "./webgpu-photo-layout.js";
import { computeAutoProbeGridFromBvh } from "./wgpu-probe-grid.js";
import {
  computeBytesHash,
  parseRefitHeader,
  uploadOrGrowStorageBuffer,
} from "./wgpu-restir-gi-layout.js";
import { resetGiHistory } from "./wgpu-restir-gi-state.js";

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
  state.sceneChangedCountdown = 0;
  resetGiHistory(state);
  return { kind: "full", triCount: h.triCount, bvhNodeCount: h.bvhNodeCount };
}

/** Uploads run-encoded sparse BVH or triangle runs into `dstBuf` at exact byte offsets. */
export function applySparseRefitRuns(queue, dstBuf, bytes, sectionOff, runCount, strideBytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let off = sectionOff;
  let written = 0;
  for (let r = 0; r < runCount; r++) {
    const startIdx = dv.getUint32(off, true);
    const count = dv.getUint32(off + 4, true);
    off += 16;
    const runBytes = count * strideBytes;
    if (runBytes > 0 && dstBuf) {
      queue.writeBuffer(dstBuf, startIdx * strideBytes, bytes.subarray(off, off + runBytes));
      written += count;
    }
    off += runBytes;
  }
  return written;
}

/** Applies a compact `WGRF` delta packet (sparse dirty-run or full) in-place. */
export function applyRefitTracePacket(state, bytes) {
  const h = parseRefitHeader(bytes);
  let reallocated = false;
  if (h.sparse) {
    applySparseRefitRuns(state.device.queue, state.sceneBufs.bvh?.buffer, bytes, h.bvhOff, h.bvhRunCount, 32);
    applySparseRefitRuns(state.device.queue, state.sceneBufs.tri?.buffer, bytes, h.triOff, h.triRunCount, 112);
  } else {
    const rBvh = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.bvh, bytes.subarray(h.bvhOff, h.triOff), "gi-bvh");
    const rTri = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.tri, bytes.subarray(h.triOff, h.lightOff), "gi-tri");
    state.sceneBufs.bvh = rBvh.entry;
    state.sceneBufs.tri = rTri.entry;
    reallocated = rBvh.reallocated || rTri.reallocated;
  }
  const rLight = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.light, bytes.subarray(h.lightOff, h.areaOff), "gi-light");
  const rArea = uploadOrGrowStorageBuffer(state.device, state.sceneBufs.area, bytes.subarray(h.areaOff, h.totalBytes), "gi-area");
  state.sceneBufs.light = rLight.entry;
  state.sceneBufs.area = rArea.entry;
  state.sceneHeader = {
    ...state.sceneHeader,
    bvhNodeCount: h.bvhNodeCount,
    triCount: h.triCount,
    lightCount: h.lightCount,
    areaLightCount: h.areaLightCount,
  };
  if (reallocated || rLight.reallocated || rArea.reallocated) {
    rebuildSceneBindGroup(state);
  }
  state.refitCount += 1;
  const lightsHash = computeBytesHash(bytes, h.lightOff, h.totalBytes);
  const geomMoved = !h.sparse || h.bvhRunCount > 0 || h.triRunCount > 0;
  if (state.lastLightsHash !== lightsHash) {
    state.lastLightsHash = lightsHash;
    state.lightsChangedCountdown = 3;
    state.stillFrames = 0;
  } else if (geomMoved) {
    state.sceneChangedCountdown = Math.max(state.sceneChangedCountdown, 2);
    state.stillFrames = 0;
  }
  return {
    kind: "refit",
    sparse: h.sparse,
    triCount: h.triCount,
    bvhNodeCount: h.bvhNodeCount,
    dirtyBvhCount: h.dirtyBvhCount,
    dirtyTriCount: h.dirtyTriCount,
  };
}
