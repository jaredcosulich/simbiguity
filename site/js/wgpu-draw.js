// wgpu-draw.js — split pass/draw uniform slot stamping, redundant pass-state
// elision, and mesh/instanced/fullscreen draw-call encoding for `WebGPUExecutor`.

import { CommandBufferError, UNIFORMS } from "./command-decode.js";
import { buildGroup1BindGroup } from "./wgpu-bindgroups.js";
import {
  PROGRAM_LAYOUT_FAMILY,
  VERTEX_LAYOUT_KIND,
  WGSL_PROGRAMS,
  getOrCreatePipeline,
} from "./wgpu-pipelines.js";
import {
  DRAW_UNIFORM_BANK_OFFSET,
  DRAW_UNIFORM_STRIDE_BYTES,
  DRAW_UNIFORM_STRIDE_FLOATS,
  PASS_UNIFORM_STRIDE_BYTES,
  PASS_UNIFORM_STRIDE_FLOATS,
  SLOT_LAYOUT,
  stampDrawUniform,
  stampPassUniformMeta,
} from "./wgpu-uniforms.js";

const PROBE_ORIGIN_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeOrigin")].localFloatOffset;
const PROBE_SPACING_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeSpacing")].localFloatOffset;
const PROBE_COUNTS_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeCounts")].localFloatOffset;

function syncPassUniformSlot(exec, frame, progId, spec, vp, rtGiFlag) {
  const activeProbeGrid = rtGiFlag > 1.5 ? (exec.giEngine?.activeProbeGrid ?? null) : null;
  if (
    frame.passUniformCount > 0 &&
    !frame.passDirty &&
    frame.lastPassProgramId === progId &&
    frame.lastPassMetaW === spec.width &&
    frame.lastPassMetaH === spec.height &&
    frame.lastPassVpX === vp.x &&
    frame.lastPassVpY === vp.y &&
    frame.lastPassVpW === vp.width &&
    frame.lastPassVpH === vp.height &&
    frame.lastPassRtGi === rtGiFlag &&
    frame.lastPassProbeGrid === activeProbeGrid
  ) {
    return frame.lastPassSlot;
  }
  const passSlot = frame.passUniformCount++;
  const baseOff = passSlot * PASS_UNIFORM_STRIDE_FLOATS;
  const passView = exec.uniformPassViews
    ? exec.uniformPassViews[progId]
    : exec.uniformBank[progId].subarray(0, PASS_UNIFORM_STRIDE_FLOATS);
  stampPassUniformMeta(
    exec.passUniformCpu,
    baseOff,
    passView,
    spec.width,
    spec.height,
    vp,
    rtGiFlag,
  );
  if (activeProbeGrid && exec.passUniformCpu[baseOff + PROBE_COUNTS_OFF + 3] <= 0.5) {
    exec.passUniformCpu.set(activeProbeGrid.origin, baseOff + PROBE_ORIGIN_OFF);
    exec.passUniformCpu.set(activeProbeGrid.spacing, baseOff + PROBE_SPACING_OFF);
    exec.passUniformCpu.set(activeProbeGrid.counts, baseOff + PROBE_COUNTS_OFF);
  }
  frame.lastPassSlot = passSlot;
  frame.lastPassProgramId = progId;
  frame.lastPassMetaW = spec.width;
  frame.lastPassMetaH = spec.height;
  frame.lastPassVpX = vp.x;
  frame.lastPassVpY = vp.y;
  frame.lastPassVpW = vp.width;
  frame.lastPassVpH = vp.height;
  frame.lastPassRtGi = rtGiFlag;
  frame.lastPassProbeGrid = activeProbeGrid;
  frame.passDirty = false;
  return passSlot;
}

function syncDrawUniformSlot(exec, frame, progId) {
  if (
    frame.drawUniformCount > 0 &&
    !frame.drawDirty &&
    frame.lastDrawProgramId === progId
  ) {
    return frame.lastDrawSlot;
  }
  const drawSlot = frame.drawUniformCount++;
  const drawView = exec.uniformDrawViews
    ? exec.uniformDrawViews[progId]
    : exec.uniformBank[progId].subarray(
        DRAW_UNIFORM_BANK_OFFSET,
        DRAW_UNIFORM_BANK_OFFSET + DRAW_UNIFORM_STRIDE_FLOATS,
      );
  stampDrawUniform(
    exec.drawUniformCpu,
    drawSlot * DRAW_UNIFORM_STRIDE_FLOATS,
    drawView,
  );
  frame.lastDrawSlot = drawSlot;
  frame.lastDrawProgramId = progId;
  frame.drawDirty = false;
  return drawSlot;
}

function bindDrawPipelineAndState(exec, frame, pass, progId, spec, vp, pipeline, passSlot, drawSlot) {
  const family = PROGRAM_LAYOUT_FAMILY[progId];
  if (frame.lastPipeline !== pipeline) {
    pass.setPipeline(pipeline);
    frame.lastPipeline = pipeline;
    if (frame.lastGroup1Family !== family) {
      frame.lastBg1 = null;
      frame.lastGroup1Family = family;
    }
  }

  const tw = Math.max(1, spec.width | 0);
  const th = Math.max(1, spec.height | 0);
  const vpX = Math.max(0, Math.min(tw - 1, vp.x | 0));
  const vpW = Math.max(1, Math.min(tw - vpX, vp.width | 0));
  const vpH = Math.max(1, Math.min(th, vp.height | 0));
  const vpY = Math.max(0, Math.min(th - vpH, th - (vp.y | 0) - vpH));
  if (
    frame.lastVpX !== vpX ||
    frame.lastVpY !== vpY ||
    frame.lastVpW !== vpW ||
    frame.lastVpH !== vpH
  ) {
    pass.setViewport(vpX, vpY, vpW, vpH, 0, 1);
    frame.lastVpX = vpX;
    frame.lastVpY = vpY;
    frame.lastVpW = vpW;
    frame.lastVpH = vpH;
  }

  const passByteOff = passSlot * PASS_UNIFORM_STRIDE_BYTES;
  const drawByteOff = drawSlot * DRAW_UNIFORM_STRIDE_BYTES;
  if (
    frame.lastGroup0Bg !== exec.group0BindGroup ||
    frame.lastPassUniformOff !== passByteOff ||
    frame.lastDrawUniformOff !== drawByteOff
  ) {
    const dyn = exec._dynOffsets || (exec._dynOffsets = new Uint32Array(2));
    dyn[0] = passByteOff;
    dyn[1] = drawByteOff;
    pass.setBindGroup(0, exec.group0BindGroup, dyn, 0, 2);
    frame.lastGroup0Bg = exec.group0BindGroup;
    frame.lastPassUniformOff = passByteOff;
    frame.lastDrawUniformOff = drawByteOff;
  }

  const bg1 = buildGroup1BindGroup(exec, progId, spec);
  if (bg1 && frame.lastBg1 !== bg1) {
    pass.setBindGroup(1, bg1);
    frame.lastBg1 = bg1;
  }
}

function bindMeshVertexBuffers(frame, pass, mesh, vsKind) {
  if (frame.lastVbo0 !== mesh.vbo) {
    pass.setVertexBuffer(0, mesh.vbo);
    frame.lastVbo0 = mesh.vbo;
  }
  if (vsKind === "mesh" || vsKind === "mesh_skinned") {
    if (frame.lastVbo1 !== mesh.sbo || frame.lastVbo1Off !== 0) {
      pass.setVertexBuffer(1, mesh.sbo);
      frame.lastVbo1 = mesh.sbo;
      frame.lastVbo1Off = 0;
    }
    if (frame.lastVbo2 !== mesh.lmbo || frame.lastVbo2Off !== 0) {
      pass.setVertexBuffer(2, mesh.lmbo);
      frame.lastVbo2 = mesh.lmbo;
      frame.lastVbo2Off = 0;
    }
    if (vsKind === "mesh_skinned" && mesh.skbo) {
      if (frame.lastVbo3 !== mesh.skbo) {
        pass.setVertexBuffer(3, mesh.skbo);
        frame.lastVbo3 = mesh.skbo;
      }
    } else if (vsKind === "mesh" && mesh.wearbo) {
      if (frame.lastVbo3 !== mesh.wearbo) {
        pass.setVertexBuffer(3, mesh.wearbo);
        frame.lastVbo3 = mesh.wearbo;
      }
    }
  } else if (vsKind === "instanced_xform" || vsKind === "impostor" || vsKind === "instanced_depth") {
    if (frame.lastVbo1 !== mesh.sbo || frame.lastVbo1Off !== 0) {
      pass.setVertexBuffer(1, mesh.sbo);
      frame.lastVbo1 = mesh.sbo;
      frame.lastVbo1Off = 0;
    }
  }
  if (frame.lastIbo !== mesh.ibo) {
    pass.setIndexBuffer(mesh.ibo, "uint32");
    frame.lastIbo = mesh.ibo;
  }
}

function emitInstancedDraw(exec, frame, pass, indexCount, instSrc, instSrcOffset, instSrcLen, floatsPerInstance, vboSlot) {
  const instCount = Math.floor(instSrcLen / floatsPerInstance);
  if (instCount <= 0) return;
  const floatOff = frame.instanceFloatCursor;
  const dst = exec.instanceCpu;
  for (let k = 0; k < instSrcLen; k++) dst[floatOff + k] = instSrc[instSrcOffset + k];
  frame.instanceFloatCursor += Math.ceil(instSrcLen / 4) * 4;
  const byteOff = floatOff * 4;
  pass.setVertexBuffer(vboSlot, exec.instanceBuffer, byteOff);
  if (vboSlot === 1) {
    frame.lastVbo1 = exec.instanceBuffer;
    frame.lastVbo1Off = byteOff;
  } else {
    frame.lastVbo2 = exec.instanceBuffer;
    frame.lastVbo2Off = byteOff;
  }
  pass.drawIndexed(indexCount, instCount, 0, 0, 0);
}

/** Encodes one mesh, instanced, or fullscreen draw call directly from scalar/stream arguments. */
export function recordWgpuDrawStream(
  exec,
  frame,
  openPassFn,
  mode,
  indexCount,
  firstIndex,
  instSrc = null,
  instSrcOffset = 0,
  instSrcLen = 0,
) {
  const s = exec.state;
  const progId = s.currentId;
  if (progId < 0) throw new CommandBufferError("draw issued before any program");
  if (!frame.pass) openPassFn(exec, frame, null);
  const spec = frame.passSpec;
  const pass = frame.pass;
  const pipeline = getOrCreatePipeline(exec, progId, spec, s);

  if (frame.passUniformCount === undefined) frame.passUniformCount = 0;
  if (frame.drawUniformCount === undefined) frame.drawUniformCount = 0;
  frame.drawCount += 1;

  const vp = s.viewport;
  const rtGiFlag = exec.isRtGiFrameActive?.() ? 2.0 : 1.0;
  const passSlot = syncPassUniformSlot(exec, frame, progId, spec, vp, rtGiFlag);
  const drawSlot = syncDrawUniformSlot(exec, frame, progId);
  bindDrawPipelineAndState(exec, frame, pass, progId, spec, vp, pipeline, passSlot, drawSlot);

  if (mode === "pass") {
    pass.draw(3, 1, 0, 0);
    frame.hasOps = true;
    return;
  }

  const mesh = s.boundMesh;
  if (!mesh) throw new CommandBufferError("draw issued before any mesh");
  bindMeshVertexBuffers(frame, pass, mesh, VERTEX_LAYOUT_KIND[WGSL_PROGRAMS[progId][0]]);

  if (mode === "draw") {
    pass.drawIndexed(indexCount, 1, firstIndex, 0, 0);
  } else if (mode === "instanced") {
    emitInstancedDraw(exec, frame, pass, indexCount, instSrc, instSrcOffset, instSrcLen, 3, 1);
  } else if (mode === "instancedXform") {
    emitInstancedDraw(exec, frame, pass, indexCount, instSrc, instSrcOffset, instSrcLen, 12, 2);
  }
  frame.hasOps = true;
}

/** Encodes one mesh, instanced, or fullscreen draw call from a decoded command object. */
export function recordWgpuDraw(exec, frame, openPassFn, mode, cmd) {
  if (mode === "pass") {
    recordWgpuDrawStream(exec, frame, openPassFn, "pass", 0, 0);
  } else if (mode === "draw") {
    recordWgpuDrawStream(exec, frame, openPassFn, "draw", cmd.count, cmd.first);
  } else if (mode === "instanced") {
    recordWgpuDrawStream(exec, frame, openPassFn, "instanced", cmd.count, 0, cmd.offsets, 0, cmd.offsets.length);
  } else if (mode === "instancedXform") {
    recordWgpuDrawStream(exec, frame, openPassFn, "instancedXform", cmd.count, 0, cmd.transforms, 0, cmd.transforms.length);
  }
}
