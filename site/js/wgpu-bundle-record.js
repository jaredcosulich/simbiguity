// wgpu-bundle-record.js — segment command scanning, segment-owned GPU buffer
// allocation, and `GPURenderBundle` recording extracted from `wgpu-bundles.js`.

import { CommandBufferError, NO_TEXTURE } from "./command-decode.js";
import { buildGroup1BindGroup } from "./wgpu-bindgroups.js";
import {
  BOUNDS_ENTRY_FLOATS,
  INDIRECT_ARGS_U32S,
  createSegmentCullResources,
} from "./wgpu-cull.js";
import { requireUploadedTexture } from "./wgpu-dispatch-resources.js";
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
  isDrawUniformSlot,
  stampDrawUniform,
  writeUniformF32,
  writeUniformMat4At,
  writeUniformVec4At,
} from "./wgpu-uniforms.js";

const _u32View = new Uint32Array(1);
const _f32View = new Float32Array(_u32View.buffer);

/** Reinterprets a 32-bit unsigned integer bit pattern as an IEEE-754 float32. */
export function u32BitsAsF32(u) {
  _u32View[0] = u >>> 0;
  return _f32View[0];
}

/** Scans a segment's raw word slice to count draws, unique programs, bounds usage, and instance floats. */
export function scanSegmentWords(words, initialProgId) {
  let drawCount = 0;
  let instanceFloats = 0;
  let hasBounds = false;
  let curProg = initialProgId;
  const programOrder = [];
  const programToSlot = new Map();
  const noteProgram = (pid) => {
    if (pid < 0) return;
    if (!programToSlot.has(pid)) {
      programToSlot.set(pid, programOrder.length);
      programOrder.push(pid);
    }
  };
  let i = 0;
  const n = words.length;
  while (i < n) {
    const header = words[i];
    const op = header & 0xff;
    const len = header >>> 8;
    const p = i + 1;
    if (op === 3) {
      curProg = words[p];
    } else if (op === 47) {
      hasBounds = true;
    } else if (op === 8) {
      noteProgram(curProg);
      drawCount += 1;
    } else if (op === 9 || op === 30) {
      noteProgram(curProg);
      drawCount += 1;
      instanceFloats += Math.ceil((len - 1) / 4) * 4;
    }
    i = p + len;
  }
  return { drawCount, instanceFloats, hasBounds, programOrder, programToSlot };
}

/** Applies texture/binding resource opcodes inside a segment slice; returns true if handled. */
export function applySegmentResourceWord(exec, op, words, p) {
  const s = exec.state;
  const n = exec.neutral;
  switch (op) {
    case 14: { // textures
      const bt = s.boundTextures;
      bt[0] = words[p] === NO_TEXTURE ? n.neutral[0].view : requireUploadedTexture(exec, words[p]);
      bt[1] = words[p + 1] === NO_TEXTURE ? n.neutral[1].view : requireUploadedTexture(exec, words[p + 1]);
      bt[2] = words[p + 2] === NO_TEXTURE ? n.neutral[2].view : requireUploadedTexture(exec, words[p + 2]);
      return true;
    }
    case 17: { // bindTexture (e.g. SSS thickness target on unit 4)
      const unit = words[p];
      const tgt = exec.getTarget(words[p + 1]);
      const att = words[p + 2];
      s.passViews[unit] = att === 2 ? tgt.depthView : (tgt.colorViews[att] ?? n.zeroFloat2d.view);
      s.passTargetIds[unit] = words[p + 1];
      return true;
    }
    case 27: // fresnelLut
      s.fresnelLutView = requireUploadedTexture(exec, words[p]);
      return true;
    case 28: // heightMap
      s.heightView = requireUploadedTexture(exec, words[p]);
      return true;
    default:
      return false;
  }
}

/** Allocates segment-owned uniform, instance, group-0, and optional cull GPU buffers. */
export function allocateSegmentBuffers(exec, seg, scan) {
  const U = globalThis.GPUBufferUsage;
  const passBytes = Math.max(1, scan.programOrder.length) * PASS_UNIFORM_STRIDE_BYTES;
  const drawBytes = scan.drawCount * DRAW_UNIFORM_STRIDE_BYTES;

  seg.passUniformBuffer = exec.device.createBuffer({
    label: `simbiguity-seg-${seg.id}-pass-uniforms`,
    size: passBytes,
    usage: U.UNIFORM | U.COPY_DST,
  });
  seg.passUniformCpu = new Float32Array(passBytes / 4);

  seg.drawUniformBuffer = exec.device.createBuffer({
    label: `simbiguity-seg-${seg.id}-draw-uniforms`,
    size: drawBytes,
    usage: U.UNIFORM | U.COPY_DST,
  });
  const drawUniformCpu = new Float32Array(drawBytes / 4);

  let instCpu = null;
  if (scan.instanceFloats > 0) {
    seg.instanceBuffer = exec.device.createBuffer({
      label: `simbiguity-seg-${seg.id}-instances`,
      size: scan.instanceFloats * 4,
      usage: U.VERTEX | U.COPY_DST,
    });
    instCpu = new Float32Array(scan.instanceFloats);
  }

  seg.group0BindGroup = exec.device.createBindGroup({
    label: `simbiguity-seg-${seg.id}-group0`,
    layout: exec.layouts.group0Layout,
    entries: [
      { binding: 0, resource: { buffer: seg.passUniformBuffer, offset: 0, size: PASS_UNIFORM_STRIDE_BYTES } },
      { binding: 1, resource: exec.samplers.linearRepeat },
      { binding: 2, resource: exec.samplers.linearClamp },
      { binding: 3, resource: exec.samplers.nearestClamp },
      { binding: 4, resource: exec.samplers.linearRepeat3d },
      { binding: 5, resource: { buffer: seg.drawUniformBuffer, offset: 0, size: DRAW_UNIFORM_STRIDE_BYTES } },
    ],
  });

  let initIndirect = null;
  if (scan.hasBounds) {
    const cullRes = createSegmentCullResources(exec, scan.drawCount);
    Object.assign(seg, cullRes);
    initIndirect = new Uint32Array(scan.drawCount * INDIRECT_ARGS_U32S);
  }
  return { drawUniformCpu, instCpu, initIndirect };
}

function bindSegmentDrawState(exec, enc, seg, spec, progId, mesh, passOff, drawOff, rec) {
  const s = exec.state;
  const pipeline = getOrCreatePipeline(exec, progId, spec, s);
  const family = PROGRAM_LAYOUT_FAMILY[progId];
  if (rec.lastPipeline !== pipeline) {
    enc.setPipeline(pipeline);
    rec.lastPipeline = pipeline;
    if (rec.lastGroup1Family !== family) {
      rec.lastBg1 = null;
      rec.lastGroup1Family = family;
    }
  }
  if (rec.lastPassOff !== passOff || rec.lastDrawOff !== drawOff) {
    rec.dyn[0] = passOff;
    rec.dyn[1] = drawOff;
    enc.setBindGroup(0, seg.group0BindGroup, rec.dyn, 0, 2);
    rec.lastPassOff = passOff;
    rec.lastDrawOff = drawOff;
  }
  const bg1 = buildGroup1BindGroup(exec, progId, spec);
  if (bg1 && rec.lastBg1 !== bg1) {
    enc.setBindGroup(1, bg1);
    rec.lastBg1 = bg1;
  }
  const vsKind = VERTEX_LAYOUT_KIND[WGSL_PROGRAMS[progId][0]];
  if (rec.lastVbo0 !== mesh.vbo) {
    enc.setVertexBuffer(0, mesh.vbo);
    rec.lastVbo0 = mesh.vbo;
  }
  if (vsKind === "mesh") {
    if (rec.lastVbo1 !== mesh.sbo || rec.lastVbo1Off !== 0) {
      enc.setVertexBuffer(1, mesh.sbo);
      rec.lastVbo1 = mesh.sbo;
      rec.lastVbo1Off = 0;
    }
    if (rec.lastVbo2 !== mesh.lmbo || rec.lastVbo2Off !== 0) {
      enc.setVertexBuffer(2, mesh.lmbo);
      rec.lastVbo2 = mesh.lmbo;
      rec.lastVbo2Off = 0;
    }
    if (mesh.wearbo && rec.lastVbo3 !== mesh.wearbo) {
      enc.setVertexBuffer(3, mesh.wearbo);
      rec.lastVbo3 = mesh.wearbo;
    }
  } else if (vsKind === "instanced_xform" || vsKind === "impostor" || vsKind === "instanced_depth") {
    if (rec.lastVbo1 !== mesh.sbo || rec.lastVbo1Off !== 0) {
      enc.setVertexBuffer(1, mesh.sbo);
      rec.lastVbo1 = mesh.sbo;
      rec.lastVbo1Off = 0;
    }
  }
  if (rec.lastIbo !== mesh.ibo) {
    enc.setIndexBuffer(mesh.ibo, "uint32");
    rec.lastIbo = mesh.ibo;
  }
}

function recordIndexedSegmentDraw(enc, seg, scan, initIndirect, rec, words, p) {
  const indexCount = words[p];
  const firstIndex = words[p + 1];
  if (scan.hasBounds) {
    const bOff = rec.drawIndex * BOUNDS_ENTRY_FLOATS;
    if (rec.hasPendingBounds) {
      seg.boundsCpu[bOff] = rec.bMinX;
      seg.boundsCpu[bOff + 1] = rec.bMinY;
      seg.boundsCpu[bOff + 2] = rec.bMinZ;
      seg.boundsCpu[bOff + 3] = u32BitsAsF32(indexCount);
      seg.boundsCpu[bOff + 4] = rec.bMaxX;
      seg.boundsCpu[bOff + 5] = rec.bMaxY;
      seg.boundsCpu[bOff + 6] = rec.bMaxZ;
      seg.boundsCpu[bOff + 7] = u32BitsAsF32(firstIndex);
    } else {
      // No DrawBounds before this draw: set huge box so GPU keeps it.
      seg.boundsCpu[bOff] = -1e9;
      seg.boundsCpu[bOff + 1] = -1e9;
      seg.boundsCpu[bOff + 2] = -1e9;
      seg.boundsCpu[bOff + 3] = u32BitsAsF32(indexCount);
      seg.boundsCpu[bOff + 4] = 1e9;
      seg.boundsCpu[bOff + 5] = 1e9;
      seg.boundsCpu[bOff + 6] = 1e9;
      seg.boundsCpu[bOff + 7] = u32BitsAsF32(firstIndex);
    }
    const iOff = rec.drawIndex * INDIRECT_ARGS_U32S;
    initIndirect[iOff] = indexCount;
    initIndirect[iOff + 1] = 1;
    initIndirect[iOff + 2] = firstIndex;
    initIndirect[iOff + 3] = 0;
    initIndirect[iOff + 4] = 0;
  }
  rec.hasPendingBounds = false;
  if (enc) {
    if (scan.hasBounds && typeof enc.drawIndexedIndirect === "function") {
      enc.drawIndexedIndirect(seg.indirectArgsBuffer, rec.drawIndex * INDIRECT_ARGS_U32S * 4);
    } else {
      enc.drawIndexed(indexCount, 1, firstIndex, 0, 0);
    }
  }
}

function recordInstancedSegmentDraw(enc, seg, instCpu, rec, op, words, f32, p, len) {
  const indexCount = words[p];
  const floatsPerInst = op === 9 ? 3 : 12;
  const vboSlot = op === 9 ? 1 : 2;
  const instLen = len - 1;
  const instCount = Math.floor(instLen / floatsPerInst);
  if (instCount <= 0 || !instCpu) return;
  for (let k = 0; k < instLen; k++) instCpu[rec.instCursor + k] = f32[p + 1 + k];
  const byteOff = rec.instCursor * 4;
  rec.instCursor += Math.ceil(instLen / 4) * 4;
  if (enc) {
    enc.setVertexBuffer(vboSlot, seg.instanceBuffer, byteOff);
    if (vboSlot === 1) {
      rec.lastVbo1 = seg.instanceBuffer;
      rec.lastVbo1Off = byteOff;
    } else {
      rec.lastVbo2 = seg.instanceBuffer;
      rec.lastVbo2Off = byteOff;
    }
    enc.drawIndexed(indexCount, instCount, 0, 0, 0);
  }
}

function emitSegmentDrawWord(exec, enc, seg, spec, scan, bufs, rec, op, words, f32, p, len) {
  const s = exec.state;
  const progId = s.currentId;
  if (progId < 0) throw new CommandBufferError("draw issued before any program");
  const mesh = s.boundMesh;
  if (!mesh) throw new CommandBufferError("draw issued before any mesh");

  let drawSlot;
  if (rec.drawSlotCursor > 0 && !rec.drawDirty && rec.lastDrawProg === progId) {
    drawSlot = rec.lastDrawSlot;
  } else {
    drawSlot = rec.drawSlotCursor++;
    const drawView = exec.uniformDrawViews
      ? exec.uniformDrawViews[progId]
      : exec.uniformBank[progId].subarray(
          DRAW_UNIFORM_BANK_OFFSET,
          DRAW_UNIFORM_BANK_OFFSET + DRAW_UNIFORM_STRIDE_FLOATS,
        );
    stampDrawUniform(bufs.drawUniformCpu, drawSlot * DRAW_UNIFORM_STRIDE_FLOATS, drawView);
    rec.lastDrawSlot = drawSlot;
    rec.lastDrawProg = progId;
    rec.drawDirty = false;
  }

  const passSlot = scan.programToSlot.get(progId) ?? 0;
  const passOff = passSlot * PASS_UNIFORM_STRIDE_BYTES;
  const drawOff = drawSlot * DRAW_UNIFORM_STRIDE_BYTES;

  if (enc) {
    bindSegmentDrawState(exec, enc, seg, spec, progId, mesh, passOff, drawOff, rec);
  }
  if (op === 8) {
    recordIndexedSegmentDraw(enc, seg, scan, bufs.initIndirect, rec, words, p);
  } else {
    recordInstancedSegmentDraw(enc, seg, bufs.instCpu, rec, op, words, f32, p, len);
  }
  rec.drawIndex += 1;
}

function createRecordTracker() {
  return {
    dyn: new Uint32Array(2),
    lastPipeline: null,
    lastGroup1Family: null,
    lastBg1: null,
    lastPassOff: -1,
    lastDrawOff: -1,
    lastVbo0: null,
    lastVbo1: null,
    lastVbo1Off: -1,
    lastVbo2: null,
    lastVbo2Off: -1,
    lastVbo3: null,
    lastIbo: null,
    drawSlotCursor: 0,
    drawDirty: true,
    lastDrawProg: -1,
    lastDrawSlot: 0,
    drawIndex: 0,
    instCursor: 0,
    hasPendingBounds: false,
    bMinX: 0,
    bMinY: 0,
    bMinZ: 0,
    bMaxX: 0,
    bMaxY: 0,
    bMaxZ: 0,
  };
}

/**
 * Allocates segment-owned GPU buffers (never touching `ensureFrameSlabs`),
 * records `seg.words` into a `GPURenderBundle`, uploads draw uniforms / bounds /
 * default indirect args once, and invokes `refreshPassUniforms` for this frame.
 */
export function recordSegmentFromWords(exec, seg, spec, vp, rtGiFlag, hooks) {
  hooks.destroyGpuResources(seg, exec);
  hooks.restoreDrawState(exec, seg.initialState);

  const words = seg.words;
  const f32 = seg.f32;
  const scan = scanSegmentWords(words, exec.state.currentId);
  seg.drawCount = scan.drawCount;
  seg.hasBounds = scan.hasBounds;
  seg.programOrder = scan.programOrder;
  seg.key = hooks.computeBundleKey(exec, seg.id, seg.hashLo, seg.hashHi, spec, vp, rtGiFlag);

  if (scan.drawCount === 0) {
    seg.bundle = null;
    return;
  }

  const bufs = allocateSegmentBuffers(exec, seg, scan);
  const canBundle = typeof exec.device.createRenderBundleEncoder === "function";
  const enc = canBundle
    ? exec.device.createRenderBundleEncoder({
        label: `simbiguity-seg-${seg.id}-bundle`,
        colorFormats: Array.from({ length: spec.colorCount }, () => spec.colorFormat),
        ...(spec.hasDepth ? { depthStencilFormat: "depth32float" } : {}),
        sampleCount: spec.sampleCount ?? 1,
      })
    : null;

  const s = exec.state;
  const rec = createRecordTracker();
  let i = 0;
  const n = words.length;
  while (i < n) {
    const header = words[i];
    const op = header & 0xff;
    const len = header >>> 8;
    const p = i + 1;
    i = p + len;

    if (applySegmentResourceWord(exec, op, words, p)) continue;
    switch (op) {
      case 3: { // program
        const pid = words[p];
        if (pid < 0 || pid >= WGSL_PROGRAMS.length) {
          throw new CommandBufferError(`unknown program ${pid}`);
        }
        s.currentId = pid;
        if ((pid === 4 || pid === 21 || pid === 22 || pid === 24 || pid === 25) && exec.lightLut) {
          s.essLutView = exec.lightLut.view;
        }
        break;
      }
      case 4: // mat4
        if (writeUniformMat4At(exec.uniformBank[s.currentId], words[p], f32, p + 1) && isDrawUniformSlot(words[p])) {
          rec.drawDirty = true;
        }
        break;
      case 5: // vec4
        if (writeUniformVec4At(exec.uniformBank[s.currentId], words[p], f32, p + 1) && isDrawUniformSlot(words[p])) {
          rec.drawDirty = true;
        }
        break;
      case 6: // f32
        if (writeUniformF32(exec.uniformBank[s.currentId], words[p], f32[p + 1]) && isDrawUniformSlot(words[p])) {
          rec.drawDirty = true;
        }
        break;
      case 7: { // mesh
        const m = exec.meshes.get(words[p]);
        if (!m) throw new CommandBufferError(`mesh ${words[p]} was never uploaded`);
        s.boundMesh = m;
        break;
      }
      case 10:
        s.blendMode = words[p];
        break;
      case 11:
        s.depthTest = words[p] !== 0;
        s.depthWrite = words[p + 1] !== 0;
        break;
      case 25:
        s.cullMode = words[p];
        break;
      case 47: // drawBounds
        rec.bMinX = f32[p];
        rec.bMinY = f32[p + 1];
        rec.bMinZ = f32[p + 2];
        rec.bMaxX = f32[p + 3];
        rec.bMaxY = f32[p + 4];
        rec.bMaxZ = f32[p + 5];
        rec.hasPendingBounds = true;
        break;
      case 8:
      case 9:
      case 30:
        emitSegmentDrawWord(exec, enc, seg, spec, scan, bufs, rec, op, words, f32, p, len);
        break;
    }
  }

  if (rec.drawSlotCursor > 0) {
    exec.device.queue.writeBuffer(
      seg.drawUniformBuffer,
      0,
      bufs.drawUniformCpu,
      0,
      rec.drawSlotCursor * DRAW_UNIFORM_STRIDE_FLOATS,
    );
  }
  if (bufs.instCpu && rec.instCursor > 0) {
    exec.device.queue.writeBuffer(seg.instanceBuffer, 0, bufs.instCpu, 0, rec.instCursor);
  }
  if (scan.hasBounds && seg.boundsBuffer && seg.indirectArgsBuffer) {
    exec.device.queue.writeBuffer(seg.boundsBuffer, 0, seg.boundsCpu);
    exec.device.queue.writeBuffer(seg.indirectArgsBuffer, 0, bufs.initIndirect);
  }

  seg.bundle = enc ? enc.finish() : null;
  hooks.refreshPassUniforms(exec, seg, spec, vp, rtGiFlag);
}
