// wgpu-frame.js — split pass/draw uniform slab sizing, per-frame state
// initialization/reset, render-pass open/close, and encoder submission for
// `WebGPUExecutor` and `wgpu-dispatch.js`.

import { flushPendingSegmentDestroy } from "./wgpu-bundles.js";
import { resolveCullTimestamps, startCullTimestampReadback } from "./wgpu-cull.js";
import { ensureCanvasSnapTexture } from "./wgpu-readback.js";
import { flushExecutorGiPendingDestroy } from "./wgpu-restir-gi-dispatch.js";
import {
  DRAW_UNIFORM_STRIDE_BYTES,
  DRAW_UNIFORM_STRIDE_FLOATS,
  PASS_UNIFORM_STRIDE_BYTES,
  PASS_UNIFORM_STRIDE_FLOATS,
  writeUniformVec4At,
} from "./wgpu-uniforms.js";

const ZERO4 = new Float32Array(4);

/** Counts total draw calls and padded instance floats needed for one frame's decoded commands. */
export function countFrameRequirements(cmds) {
  let draws = 0;
  let instanceFloats = 0;
  for (const c of cmds) {
    if (c.op === "draw" || c.op === "pass") {
      draws += 1;
    } else if (c.op === "instanced") {
      draws += 1;
      instanceFloats += Math.ceil(c.offsets.length / 4) * 4;
    } else if (c.op === "instancedXform") {
      draws += 1;
      instanceFloats += Math.ceil(c.transforms.length / 4) * 4;
    }
  }
  return { draws: Math.max(1, draws), instanceFloats: Math.max(16, instanceFloats) };
}

/** Allocates one fresh per-frame command encoder and pass-state tracking record for `exec`. */
export function createWgpuFrameState(exec) {
  return {
    encoder: exec.device.createCommandEncoder(),
    pass: null,
    passSpec: null,
    screenTexture: null,
    screenView: null,
    drawCount: 0,
    passUniformCount: 0,
    drawUniformCount: 0,
    lastPassSlot: 0,
    lastDrawSlot: 0,
    lastPassProgramId: -1,
    lastDrawProgramId: -1,
    lastPassMetaW: -1,
    lastPassMetaH: -1,
    lastPassVpX: -1,
    lastPassVpY: -1,
    lastPassVpW: -1,
    lastPassVpH: -1,
    lastPassRtGi: -1,
    lastPassProbeGrid: null,
    passDirty: true,
    drawDirty: true,
    lastPipeline: null,
    lastGroup1Family: null,
    lastVpX: -1,
    lastVpY: -1,
    lastVpW: -1,
    lastVpH: -1,
    lastGroup0Bg: null,
    lastPassUniformOff: -1,
    lastDrawUniformOff: -1,
    lastBg1: null,
    lastVbo0: null,
    lastVbo1: null,
    lastVbo1Off: -1,
    lastVbo2: null,
    lastVbo2Off: -1,
    lastVbo3: null,
    lastIbo: null,
    instanceFloatCursor: 0,
    hasOps: false,
    timestampWritten: false,
    velocityRendered: false,
    screenDepthReady: false,
    giTs: null,
    causticDispatched: false,
    capturingSegment: null,
    pendingCullPlanes: new Map(),
    culledSegments: new Set(),
    cullDispatchCount: 0,
    cullTimestampCount: 0,
  };
}

/** Ensures the executor's split pass/draw uniform slabs and instance vertex slab fit `reqs`. */
export function ensureFrameSlabs(exec, reqs) {
  const U = globalThis.GPUBufferUsage;
  const needPassBytes = Math.max(1, reqs.passSlots ?? reqs.draws) * PASS_UNIFORM_STRIDE_BYTES;
  const needDrawBytes = Math.max(1, reqs.draws) * DRAW_UNIFORM_STRIDE_BYTES;
  let rebuildGroup0 = !exec.group0BindGroup;

  if (!exec.passUniformBuffer || exec.passUniformCapacityBytes < needPassBytes) {
    exec.passUniformBuffer?.destroy?.();
    const cap = Math.max(PASS_UNIFORM_STRIDE_BYTES * 16, needPassBytes);
    exec.passUniformBuffer = exec.device.createBuffer({
      label: "simbiguity-pass-uniform-slab",
      size: cap,
      usage: U.UNIFORM | U.COPY_DST,
    });
    exec.passUniformCapacityBytes = cap;
    exec.passUniformCpu = new Float32Array(cap / 4);
    exec.uniformCpu = exec.passUniformCpu;
    rebuildGroup0 = true;
  }

  if (!exec.drawUniformBuffer || exec.drawUniformCapacityBytes < needDrawBytes) {
    exec.drawUniformBuffer?.destroy?.();
    const cap = Math.max(DRAW_UNIFORM_STRIDE_BYTES * 16, needDrawBytes);
    exec.drawUniformBuffer = exec.device.createBuffer({
      label: "simbiguity-draw-uniform-slab",
      size: cap,
      usage: U.UNIFORM | U.COPY_DST,
    });
    exec.drawUniformCapacityBytes = cap;
    exec.drawUniformCpu = new Float32Array(cap / 4);
    rebuildGroup0 = true;
  }

  if (rebuildGroup0) {
    exec.group0BindGroup = exec.device.createBindGroup({
      label: "simbiguity-group0-bg",
      layout: exec.layouts.group0Layout,
      entries: [
        { binding: 0, resource: { buffer: exec.passUniformBuffer, offset: 0, size: PASS_UNIFORM_STRIDE_BYTES } },
        { binding: 1, resource: exec.samplers.linearRepeat },
        { binding: 2, resource: exec.samplers.linearClamp },
        { binding: 3, resource: exec.samplers.nearestClamp },
        { binding: 4, resource: exec.samplers.linearRepeat3d },
        { binding: 5, resource: { buffer: exec.drawUniformBuffer, offset: 0, size: DRAW_UNIFORM_STRIDE_BYTES } },
      ],
    });
  }

  const needInstBytes = reqs.instanceFloats * 4;
  if (!exec.instanceBuffer || exec.instanceCapacityBytes < needInstBytes) {
    exec.instanceBuffer?.destroy?.();
    const cap = Math.max(4096, needInstBytes);
    exec.instanceBuffer = exec.device.createBuffer({
      label: "simbiguity-instance-slab",
      size: cap,
      usage: U.VERTEX | U.COPY_DST,
    });
    exec.instanceCapacityBytes = cap;
    exec.instanceCpu = new Float32Array(cap / 4);
  }
}

/** Resets per-frame texture and pass bindings without disturbing persistent atlases. */
export function resetWgpuFrameState(exec) {
  const n = exec.neutral;
  const s = exec.state;
  exec.lastLitHdrTargetId = null;
  s.boundTarget = null;
  s.boundSlice = 0;
  s.depthWrite = true;
  s.cullMode = 0;
  s.boundMesh = null;
  s.boundTextures[0] = n.neutral[0].view;
  s.boundTextures[1] = n.neutral[1].view;
  s.boundTextures[2] = n.neutral[2].view;
  for (let i = 0; i < 5; i++) {
    s.passViews[i] = null;
    s.passTargetIds[i] = null;
  }
  s.shadowArrayView = n.shadowArray.view;
  for (let i = 0; i < 4; i++) s.shadowCubeViews[i] = n.shadowCube.view;
  s.volumeEntry = n.zeroVolume3d;
  s.heightView = n.whiteLin.view;
  s.projView = n.whiteLin.view;
  s.causticDedicatedView = null;
  s.essLutView = n.whiteLin.view;
  s.fresnelLutView = n.whiteLin.view;
  s.viewport.x = 0;
  s.viewport.y = 0;
  s.viewport.width = Math.max(1, exec.canvas.width | 0);
  s.viewport.height = Math.max(1, exec.canvas.height | 0);
  for (let i = 0; i < exec.uniformBank.length; i++) {
    const progState = exec.uniformBank[i];
    writeUniformVec4At(progState, 103, ZERO4, 0);
    for (let ws = 116; ws <= 119; ws++) {
      writeUniformVec4At(progState, ws, ZERO4, 0);
    }
  }
}

/** Clears cached render-pass encoder bindings whenever a pass opens or ends. */
export function resetPassEncState(frame) {
  frame.lastPipeline = null;
  frame.lastGroup1Family = null;
  frame.lastVpX = -1;
  frame.lastVpY = -1;
  frame.lastVpW = -1;
  frame.lastVpH = -1;
  frame.lastGroup0Bg = null;
  frame.lastPassUniformOff = -1;
  frame.lastDrawUniformOff = -1;
  frame.lastBg1 = null;
  frame.lastVbo0 = null;
  frame.lastVbo1 = null;
  frame.lastVbo1Off = -1;
  frame.lastVbo2 = null;
  frame.lastVbo2Off = -1;
  frame.lastVbo3 = null;
  frame.lastIbo = null;
}

/** Resolves the active render-target attachment descriptor (screen or offscreen target). */
export function activeTargetSpec(exec, frame) {
  const t = exec.state.boundTarget;
  if (!t) {
    const w = Math.max(1, exec.canvas.width | 0);
    const h = Math.max(1, exec.canvas.height | 0);
    if (!frame.screenView) {
      const tex = exec.context.getCurrentTexture();
      frame.screenTexture = tex;
      frame.screenView = tex.createView();
    }
    exec.ensureScreenDepth(w, h);
    return {
      width: w,
      height: h,
      colorFormat: exec.format,
      colorCount: 1,
      hasDepth: true,
      colorViews: [frame.screenView],
      depthView: exec.screenDepthView,
    };
  }
  const colorViews = t.sliceViews ? [t.sliceViews[exec.state.boundSlice]] : t.colorViews;
  return {
    width: t.width,
    height: t.height,
    colorFormat: t.colorFormat,
    colorCount: t.colorCount,
    hasDepth: t.hasDepth,
    colorViews,
    depthView: t.depthView,
  };
}

/** Ends any active WebGPU render pass and resets pass-scoped encoder caches. */
export function closePass(frame) {
  if (frame.pass) {
    frame.pass.end();
    frame.pass = null;
  }
  resetPassEncState(frame);
}

/** Opens a new WebGPU render pass on the currently bound target, optionally clearing it. */
export function openPass(exec, frame, clearRgba) {
  closePass(frame);
  const spec = activeTargetSpec(exec, frame);
  const isClear = clearRgba !== null;
  const colorAttachments = spec.colorViews.map((view, k) => ({
    view,
    loadOp: isClear ? "clear" : "load",
    storeOp: "store",
    clearValue: isClear
      ? (k === 0
          ? { r: clearRgba[0], g: clearRgba[1], b: clearRgba[2], a: clearRgba[3] }
          : { r: 0, g: 0, b: 0, a: 0 })
      : undefined,
  }));
  const desc = { colorAttachments };
  if (spec.hasDepth) {
    const clearFreshScreenDepth = !isClear && !exec.state.boundTarget && !frame.screenDepthReady;
    desc.depthStencilAttachment = {
      view: spec.depthView,
      depthLoadOp: isClear || clearFreshScreenDepth ? "clear" : "load",
      depthStoreOp: "store",
      depthClearValue: 1.0,
    };
    if (!exec.state.boundTarget) frame.screenDepthReady = true;
  }
  if (exec.timestampQuerySet && !exec.timestampPending) {
    if (!frame.timestampWritten) {
      desc.timestampWrites = {
        querySet: exec.timestampQuerySet,
        beginningOfPassWriteIndex: 0,
        endOfPassWriteIndex: 1,
      };
      frame.timestampWritten = true;
    } else {
      desc.timestampWrites = {
        querySet: exec.timestampQuerySet,
        endOfPassWriteIndex: 1,
      };
    }
  }
  frame.pass = frame.encoder.beginRenderPass(desc);
  frame.passSpec = spec;
  resetPassEncState(frame);
  return spec;
}

/** Submits any recorded work in `frame.encoder` and uploads the CPU pass/draw uniform and instance slabs. */
export function flushFrameEncoder(exec, frame, reopen = false) {
  closePass(frame);
  if (frame.passUniformCount > 0) {
    exec.device.queue.writeBuffer(
      exec.passUniformBuffer,
      0,
      exec.passUniformCpu,
      0,
      frame.passUniformCount * PASS_UNIFORM_STRIDE_FLOATS,
    );
  }
  if (frame.drawUniformCount > 0) {
    exec.device.queue.writeBuffer(
      exec.drawUniformBuffer,
      0,
      exec.drawUniformCpu,
      0,
      frame.drawUniformCount * DRAW_UNIFORM_STRIDE_FLOATS,
    );
  }
  if (frame.instanceFloatCursor > 0) {
    exec.device.queue.writeBuffer(
      exec.instanceBuffer,
      0,
      exec.instanceCpu,
      0,
      frame.instanceFloatCursor,
    );
  }
  if (!reopen && frame.screenTexture && exec._canvasReadback && typeof frame.encoder.copyTextureToTexture === "function") {
    const w = Math.max(1, exec.canvas.width | 0);
    const h = Math.max(1, exec.canvas.height | 0);
    const snap = ensureCanvasSnapTexture(exec, w, h);
    frame.encoder.copyTextureToTexture({ texture: frame.screenTexture }, { texture: snap }, [w, h, 1]);
  }
  if (!reopen && frame.timestampWritten && exec.timestampQuerySet) {
    frame.encoder.resolveQuerySet(exec.timestampQuerySet, 0, 2, exec.timestampResolveBuf, 0);
    frame.encoder.copyBufferToBuffer(exec.timestampResolveBuf, 0, exec.timestampReadBuf, 0, 16);
  }
  const cullTsCount = !reopen ? (frame.cullTimestampCount ?? 0) : 0;
  if (cullTsCount > 0) {
    resolveCullTimestamps(exec, frame);
  }
  exec.device.queue.submit([frame.encoder.finish()]);
  flushExecutorGiPendingDestroy(exec);
  flushPendingSegmentDestroy(exec);
  if (!reopen && frame.timestampWritten && exec.timestampQuerySet) {
    exec.startTimestampReadback();
  }
  if (cullTsCount > 0) {
    startCullTimestampReadback(exec, cullTsCount);
    frame.cullTimestampCount = 0;
    frame.cullDispatchCount = 0;
  }
  if (!reopen && frame.causticDispatched && exec.causticEngine) {
    exec.causticEngine.startTimestampReadback();
    frame.causticDispatched = false;
  }
  if (!reopen && frame.giTs?.hasTimestamps && exec.giEngine) {
    exec.giEngine.startTimestampReadback(
      frame.giTs.queryCount,
      frame.giTs.probesActive,
      Boolean(frame.giTs.upsampleActive),
      frame.giTs.passLabels ?? null,
    );
    frame.giTs = null;
  }
  frame.drawCount = 0;
  frame.passUniformCount = 0;
  frame.drawUniformCount = 0;
  frame.lastPassSlot = 0;
  frame.lastDrawSlot = 0;
  frame.lastPassProgramId = -1;
  frame.lastPassProbeGrid = null;
  frame.lastDrawProgramId = -1;
  frame.passDirty = true;
  frame.drawDirty = true;
  frame.instanceFloatCursor = 0;
  frame.hasOps = false;
  if (reopen) {
    frame.encoder = exec.device.createCommandEncoder();
  }
}

/** Submits any pending work before a mid-frame GPU texture/mesh overwrite, or closes the open pass. */
export function flushBeforeMidFrameUpload(exec, frame) {
  if (frame.hasOps) flushFrameEncoder(exec, frame, true);
  else closePass(frame);
}
