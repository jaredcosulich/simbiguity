// wgpu-dispatch.js — frame slab sizing, render-pass batching, and full
// command dispatch for WebGPUExecutor.

import { CommandBufferError, NO_TEXTURE } from "./command-decode.js";
import { computeWgpuViewport, recordWgpuDraw } from "./wgpu-bindgroups.js";
import {
  dispatchAtlasUpload,
  dispatchResourceCommand,
  requireUploadedTexture,
} from "./wgpu-dispatch-resources.js";
import { WGPU_PASS_PROGRAMS, WGSL_PROGRAMS } from "./wgpu-pipelines.js";
import { ensureCanvasSnapTexture } from "./wgpu-readback.js";
import { dispatchExecutorRtGi, dispatchExecutorRtGiForSss } from "./wgpu-restir-gi-layout.js";
import { updateWgpuMesh } from "./wgpu-resources.js";
import {
  UNIFORM_STRIDE_BYTES,
  UNIFORM_STRIDE_FLOATS,
  writeUniformF32,
  writeUniformLights,
  writeUniformMat4,
  writeUniformVec4,
} from "./wgpu-uniforms.js";

export { computeWgpuViewport };

/** Counts total draw calls and padded instance floats needed for one frame's commands. */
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

/** Ensures the executor's dynamic uniform slab and instance vertex slab fit `reqs`. */
export function ensureFrameSlabs(exec, reqs) {
  const U = globalThis.GPUBufferUsage;
  const needUniformBytes = reqs.draws * UNIFORM_STRIDE_BYTES;
  if (!exec.uniformBuffer || exec.uniformCapacityBytes < needUniformBytes) {
    exec.uniformBuffer?.destroy?.();
    const cap = Math.max(UNIFORM_STRIDE_BYTES * 16, needUniformBytes);
    exec.uniformBuffer = exec.device.createBuffer({
      label: "simbiguity-uniform-slab",
      size: cap,
      usage: U.UNIFORM | U.COPY_DST,
    });
    exec.uniformCapacityBytes = cap;
    exec.uniformCpu = new Float32Array(cap / 4);
    exec.group0BindGroup = exec.device.createBindGroup({
      label: "simbiguity-group0-bg",
      layout: exec.layouts.group0Layout,
      entries: [
        { binding: 0, resource: { buffer: exec.uniformBuffer, offset: 0, size: UNIFORM_STRIDE_BYTES } },
        { binding: 1, resource: exec.samplers.linearRepeat },
        { binding: 2, resource: exec.samplers.linearClamp },
        { binding: 3, resource: exec.samplers.nearestClamp },
        { binding: 4, resource: exec.samplers.linearRepeat3d },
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
  s.boundTextures = [n.neutral[0].view, n.neutral[1].view, n.neutral[2].view];
  s.passViews = [null, null, null, null, null];
  s.passTargetIds = [null, null, null, null, null];
  s.shadowArrayView = n.shadowArray.view;
  s.shadowCubeViews = [n.shadowCube.view, n.shadowCube.view, n.shadowCube.view, n.shadowCube.view];
  s.volumeEntry = n.zeroVolume3d;
  s.heightView = n.whiteLin.view;
  s.projView = n.whiteLin.view;
  s.essLutView = n.whiteLin.view;
  s.fresnelLutView = n.whiteLin.view;
  s.viewport = {
    x: 0,
    y: 0,
    width: Math.max(1, exec.canvas.width | 0),
    height: Math.max(1, exec.canvas.height | 0),
  };
  const zero4 = [0, 0, 0, 0];
  for (const progState of exec.uniformBank) {
    writeUniformVec4(progState, 103, zero4);
    for (let ws = 116; ws <= 119; ws++) {
      writeUniformVec4(progState, ws, zero4);
    }
  }
}

function activeTargetSpec(exec, frame) {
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

function closePass(frame) {
  if (frame.pass) {
    frame.pass.end();
    frame.pass = null;
  }
}

function openPass(exec, frame, clearRgba) {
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
    desc.depthStencilAttachment = {
      view: spec.depthView,
      depthLoadOp: isClear ? "clear" : "load",
      depthStoreOp: "store",
      depthClearValue: 1.0,
    };
  }
  if (exec.timestampQuerySet && !frame.timestampWritten && !exec.timestampPending) {
    desc.timestampWrites = {
      querySet: exec.timestampQuerySet,
      beginningOfPassWriteIndex: 0,
      endOfPassWriteIndex: 1,
    };
    frame.timestampWritten = true;
  }
  frame.pass = frame.encoder.beginRenderPass(desc);
  frame.passSpec = spec;
  return spec;
}

/** Submits any recorded work in `frame.encoder` and uploads the CPU uniform/instance slabs. */
export function flushFrameEncoder(exec, frame, reopen = false) {
  closePass(frame);
  if (frame.drawCount > 0) {
    exec.device.queue.writeBuffer(
      exec.uniformBuffer,
      0,
      exec.uniformCpu,
      0,
      frame.drawCount * UNIFORM_STRIDE_FLOATS,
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
  exec.device.queue.submit([frame.encoder.finish()]);
  if (!reopen && frame.timestampWritten && exec.timestampQuerySet) {
    exec.startTimestampReadback();
  }
  if (!reopen && frame.giTs?.hasTimestamps && exec.giEngine) {
    exec.giEngine.startTimestampReadback(frame.giTs.queryCount, frame.giTs.probesActive);
    frame.giTs = null;
  }
  frame.drawCount = 0;
  frame.instanceFloatCursor = 0;
  frame.hasOps = false;
  if (reopen) {
    frame.encoder = exec.device.createCommandEncoder();
  }
}

function flushBeforeMidFrameUpload(exec, frame) {
  if (frame.hasOps) flushFrameEncoder(exec, frame, true);
  else closePass(frame);
}

/** Dispatches one decoded draw-command buffer opcode onto the WebGPU executor. */
export function dispatchWgpuCommand(exec, frame, c) {
  if (
    dispatchResourceCommand(exec, frame, c, closePass) ||
    dispatchAtlasUpload(exec, frame, c, flushBeforeMidFrameUpload)
  ) {
    return;
  }
  const s = exec.state;
  switch (c.op) {
    case "clear":
      s.depthWrite = true;
      openPass(exec, frame, c.rgba);
      frame.hasOps = true;
      break;
    case "viewport":
      s.viewport = { x: 0, y: 0, width: c.width, height: c.height };
      break;
    case "viewportRect":
      s.viewport = { x: c.x, y: c.y, width: c.width, height: c.height };
      break;
    case "program":
      if (c.id < 0 || c.id >= WGSL_PROGRAMS.length) {
        throw new CommandBufferError(`unknown program ${c.id}`);
      }
      s.currentId = c.id;
      if ((c.id === 4 || c.id === 21 || c.id === 22 || c.id === 24 || c.id === 25) && exec.lightLut) {
        s.essLutView = exec.lightLut.view;
      }
      break;
    case "mat4":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      writeUniformMat4(exec.uniformBank[s.currentId], c.slot, c.value);
      break;
    case "vec4":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      writeUniformVec4(exec.uniformBank[s.currentId], c.slot, c.value);
      break;
    case "f32":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      writeUniformF32(exec.uniformBank[s.currentId], c.slot, c.value);
      break;
    case "lights":
      if (s.currentId < 0) throw new CommandBufferError("lights set before any program");
      writeUniformLights(exec.uniformBank[s.currentId], c.count, c.value);
      break;
    case "mesh": {
      const m = exec.meshes.get(c.id);
      if (!m) throw new CommandBufferError(`mesh ${c.id} was never uploaded`);
      s.boundMesh = m;
      break;
    }
    case "updateMesh": {
      const m = exec.meshes.get(c.id);
      if (!m) throw new CommandBufferError(`mesh ${c.id} was never uploaded`);
      flushBeforeMidFrameUpload(exec, frame);
      if (!updateWgpuMesh(exec.device, m, c.vertices)) {
        throw new CommandBufferError(`mesh ${c.id} has ${m.floats} vertex floats, update has ${c.vertices.length}`);
      }
      break;
    }
    case "textures":
      s.boundTextures = c.ids.map((id, unit) =>
        id === NO_TEXTURE ? exec.neutral.neutral[unit].view : requireUploadedTexture(exec, id),
      );
      break;
    case "draw":
    case "instanced":
    case "instancedXform":
      recordWgpuDraw(exec, frame, openPass, c.op, c);
      break;
    case "pass":
      if (!WGPU_PASS_PROGRAMS.has(c.id)) {
        throw new CommandBufferError(`program ${c.id} is not a full-screen pass`);
      }
      if (c.id !== s.currentId) {
        throw new CommandBufferError(`pass ${c.id} drawn while program ${s.currentId} is bound`);
      }
      if (c.id === 26 && s.passTargetIds && exec.lastLitHdrTargetId === null) {
        exec.lastLitHdrTargetId = s.passTargetIds[0] ?? null;
      }
      if (c.id === 7 && s.passTargetIds) {
        exec.lastPreTonemapTargetId = s.passTargetIds[0] ?? null;
        if (exec.lastLitHdrTargetId === null) {
          exec.lastLitHdrTargetId = s.passTargetIds[0] ?? null;
        }
      }
      if (c.id === 15 && exec.isRtGiFrameActive?.()) {
        dispatchExecutorRtGi(exec, frame, closePass);
      } else if (c.id === 17 && exec.isRtGiFrameActive?.()) {
        dispatchExecutorRtGiForSss(exec, frame, closePass);
      }
      recordWgpuDraw(exec, frame, openPass, "pass", c);
      break;
    case "blend":
      s.blendMode = c.mode;
      break;
    case "depth":
      s.depthTest = c.test;
      s.depthWrite = c.write;
      break;
    case "cull":
      s.cullMode = c.mode;
      break;
  }
}
