// wgpu-dispatch.js — allocation-free word-stream scanning and command dispatch
// for `WebGPUExecutor`. Frame slab/pass lifecycle lives in `wgpu-frame.js`.

import { CommandBufferError, LIGHT_STRIDE, NO_TEXTURE, validateCommandStream } from "./command-decode.js";
import { computeWgpuViewport } from "./wgpu-bindgroups.js";
import {
  beginSegmentCapture,
  endSegmentCapture,
  handleCullSegmentWord,
  replaySegment,
} from "./wgpu-bundles.js";
import { recordWgpuDraw, recordWgpuDrawStream } from "./wgpu-draw.js";
import {
  dispatchAtlasUpload,
  dispatchAtlasWord,
  dispatchResourceCommand,
  dispatchResourceWord,
  requireUploadedTexture,
} from "./wgpu-dispatch-resources.js";
import {
  closePass,
  countFrameRequirements,
  ensureFrameSlabs,
  flushBeforeMidFrameUpload,
  flushFrameEncoder,
  openPass,
  resetWgpuFrameState,
} from "./wgpu-frame.js";
import { WGPU_PASS_PROGRAMS, WGSL_PROGRAMS } from "./wgpu-pipelines.js";
import { syncExecutorCausticSceneBuffers } from "./wgpu-caustic-map.js";
import { dispatchExecutorRtGi, dispatchExecutorRtGiForSss } from "./wgpu-restir-gi-dispatch.js";
import { replaceWgpuMesh, updateWgpuMesh } from "./wgpu-resources.js";
import {
  isDrawUniformSlot,
  writeUniformBones,
  writeUniformBonesAt,
  writeUniformF32,
  writeUniformLights,
  writeUniformLightsAt,
  writeUniformMat4,
  writeUniformMat4At,
  writeUniformVec4,
  writeUniformVec4At,
} from "./wgpu-uniforms.js";

export {
  computeWgpuViewport,
  countFrameRequirements,
  ensureFrameSlabs,
  flushFrameEncoder,
  resetWgpuFrameState,
};

/**
 * Validates `words`, ensures every `CreateTarget` (opcode 15) exists, and computes
 * upper bounds on pass-uniform slots, draw-uniform slots, and instance floats with
 * zero per-command object allocations.
 */
export function scanWgpuFrameStream(exec, words) {
  let draws = 0;
  let passSlots = 0;
  let passNeedSlot = true;
  let instanceFloats = 0;
  let inSegment = false;
  const f32 = validateCommandStream(words, (op, w, _f, p, len) => {
    if (op === 43) {
      inSegment = true;
      return;
    }
    if (op === 44) {
      inSegment = false;
      passNeedSlot = true;
      return;
    }
    if (op === 45) {
      passNeedSlot = true;
      return;
    }
    if (op === 46 || op === 47 || op === 48) return;
    if (op === 49) {
      passNeedSlot = true;
      return;
    }
    if (inSegment) return;
    switch (op) {
      case 15:
        exec.ensureTargetValues(w[p], w[p + 1], w[p + 2], w[p + 3]);
        break;
      case 1:
      case 2:
      case 3:
      case 13:
      case 16:
      case 19:
      case 36:
      case 37:
        passNeedSlot = true;
        break;
      case 4:
      case 5:
      case 6:
        if (!isDrawUniformSlot(w[p])) passNeedSlot = true;
        break;
      case 8:
        draws += 1;
        if (passNeedSlot) {
          passSlots += 1;
          passNeedSlot = false;
        }
        break;
      case 9:
        draws += 1;
        instanceFloats += Math.ceil((len - 1) / 4) * 4;
        if (passNeedSlot) {
          passSlots += 1;
          passNeedSlot = false;
        }
        break;
      case 30:
        draws += 1;
        instanceFloats += Math.ceil((len - 1) / 4) * 4;
        if (passNeedSlot) {
          passSlots += 1;
          passNeedSlot = false;
        }
        break;
      case 18:
        draws += 1;
        if (passNeedSlot || w[p] === 17) {
          passSlots += 1;
          passNeedSlot = false;
        }
        break;
    }
  });
  return {
    f32,
    draws: Math.max(1, draws),
    passSlots: Math.max(1, passSlots),
    instanceFloats: Math.max(16, instanceFloats),
  };
}

function selectWgpuProgram(exec, id) {
  if (id < 0 || id >= WGSL_PROGRAMS.length) {
    throw new CommandBufferError(`unknown program ${id}`);
  }
  exec.state.currentId = id;
  if ((id === 4 || id === 21 || id === 22 || id === 24 || id === 25 || id === 30) && exec.lightLut) {
    exec.state.essLutView = exec.lightLut.view;
  }
}

function setWgpuTextures(exec, id0, id1, id2) {
  const bt = exec.state.boundTextures;
  const n = exec.neutral.neutral;
  bt[0] = id0 === NO_TEXTURE ? n[0].view : requireUploadedTexture(exec, id0);
  bt[1] = id1 === NO_TEXTURE ? n[1].view : requireUploadedTexture(exec, id1);
  bt[2] = id2 === NO_TEXTURE ? n[2].view : requireUploadedTexture(exec, id2);
}

function markUniformDirty(frame, slot, changed) {
  if (!changed) return;
  if (isDrawUniformSlot(slot)) frame.drawDirty = true;
  else frame.passDirty = true;
}

function updateWgpuMeshOp(exec, frame, id, verts) {
  const m = exec.meshes.get(id);
  if (!m) throw new CommandBufferError(`mesh ${id} was never uploaded`);
  flushBeforeMidFrameUpload(exec, frame);
  if (!updateWgpuMesh(exec.device, m, verts)) {
    throw new CommandBufferError(`mesh ${id} has ${m.floats} vertex floats, update has ${verts.length}`);
  }
}

function replaceWgpuMeshOp(exec, frame, id, verts, indices) {
  const m = exec.meshes.get(id);
  if (!m) throw new CommandBufferError(`mesh ${id} was never uploaded`);
  flushBeforeMidFrameUpload(exec, frame);
  if (!replaceWgpuMesh(exec.device, m, verts, indices)) {
    throw new CommandBufferError(
      `mesh ${id} replace has invalid counts (${verts.length} floats, ${indices.length} indices)`,
    );
  }
}

function dispatchFullscreenPassOp(exec, frame, passId) {
  const s = exec.state;
  if (!WGPU_PASS_PROGRAMS.has(passId)) {
    throw new CommandBufferError(`program ${passId} is not a full-screen pass`);
  }
  if (passId !== s.currentId) {
    throw new CommandBufferError(`pass ${passId} drawn while program ${s.currentId} is bound`);
  }
  if (passId === 26 && s.passTargetIds && exec.lastLitHdrTargetId === null) {
    exec.lastLitHdrTargetId = s.passTargetIds[0] ?? null;
  }
  if (passId === 7 && s.passTargetIds) {
    exec.lastPreTonemapTargetId = s.passTargetIds[0] ?? null;
    if (exec.lastLitHdrTargetId === null) {
      exec.lastLitHdrTargetId = s.passTargetIds[0] ?? null;
    }
  }
  if (passId === 15 && exec.isRtGiFrameActive?.()) {
    dispatchExecutorRtGi(exec, frame, closePass);
  } else if (passId === 17 && exec.isRtGiFrameActive?.()) {
    dispatchExecutorRtGiForSss(exec, frame, closePass);
  }
  recordWgpuDrawStream(exec, frame, openPass, "pass", 0, 0);
}

function dispatchBuildCausticMapOp(exec, frame, frameParams) {
  closePass(frame);
  syncExecutorCausticSceneBuffers(exec);
  const eng = exec.causticEngine;
  if (eng?.hasScene) {
    const dispatched = eng.dispatch(frame.encoder, frameParams);
    if (dispatched) {
      exec.causticView = eng.ratioView;
      exec.causticPendingFrame = null;
      frame.hasOps = true;
      frame.causticDispatched = true;
      return;
    }
  }
  exec.causticPendingFrame = frameParams;
}

const CLEAR_SCRATCH = [0, 0, 0, 1];

/** Dispatches one validated command word directly from `(words, f32)` with zero per-command allocations. */
export function dispatchWgpuWord(exec, frame, op, words, f32, p, len) {
  if (frame.capturingSegment) {
    if (op === 44) {
      endSegmentCapture(exec, frame, words, p - 1);
    } else if (op === 43) {
      beginSegmentCapture(exec, frame, words[p], words[p + 1], words[p + 2], p + len);
    }
    return;
  }
  if (op === 43) {
    beginSegmentCapture(exec, frame, words[p], words[p + 1], words[p + 2], p + len);
    return;
  }
  if (op === 44) {
    endSegmentCapture(exec, frame, words, p - 1);
    return;
  }
  if (op === 45) {
    replaySegment(exec, frame, words[p], words[p + 1], words[p + 2]);
    return;
  }
  if (op === 46) {
    handleCullSegmentWord(exec, frame, words[p], f32, p + 1);
    return;
  }
  if (op === 47) {
    return;
  }
  if (op === 48) {
    dispatchBuildCausticMapOp(exec, frame, {
      target: words[p],
      resolution: words[p + 1],
      photonsPerTexel: words[p + 2],
      seed: words[p + 3],
      revisionKey: `${words[p + 4]}:${words[p + 5]}`,
      frameMat: f32.slice(p + 6, p + 22),
      clear: true,
      passIndex: 0,
      totalPasses: Math.max(1, words[p + 2]),
    });
    return;
  }
  if (exec.causticPendingFrame && exec.causticEngine?.hasScene) {
    dispatchBuildCausticMapOp(exec, frame, exec.causticPendingFrame);
  }
  if (
    dispatchResourceWord(exec, frame, op, words, p, closePass) ||
    dispatchAtlasWord(exec, frame, op, words, f32, p, len, flushBeforeMidFrameUpload)
  ) {
    return;
  }
  const s = exec.state;
  switch (op) {
    case 1: // clear
      s.depthWrite = true;
      CLEAR_SCRATCH[0] = f32[p];
      CLEAR_SCRATCH[1] = f32[p + 1];
      CLEAR_SCRATCH[2] = f32[p + 2];
      CLEAR_SCRATCH[3] = f32[p + 3];
      openPass(exec, frame, CLEAR_SCRATCH);
      frame.hasOps = true;
      break;
    case 2: // viewport
      s.viewport.x = 0;
      s.viewport.y = 0;
      s.viewport.width = words[p];
      s.viewport.height = words[p + 1];
      break;
    case 36: // viewportRect
      s.viewport.x = words[p];
      s.viewport.y = words[p + 1];
      s.viewport.width = words[p + 2];
      s.viewport.height = words[p + 3];
      break;
    case 3: // program
      selectWgpuProgram(exec, words[p]);
      break;
    case 4: // mat4
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, words[p], writeUniformMat4At(exec.uniformBank[s.currentId], words[p], f32, p + 1));
      break;
    case 5: // vec4
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, words[p], writeUniformVec4At(exec.uniformBank[s.currentId], words[p], f32, p + 1));
      break;
    case 6: // f32
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, words[p], writeUniformF32(exec.uniformBank[s.currentId], words[p], f32[p + 1]));
      break;
    case 13: // lights
      if (s.currentId < 0) throw new CommandBufferError("lights set before any program");
      if (writeUniformLightsAt(exec.uniformBank[s.currentId], len / LIGHT_STRIDE, f32, p)) {
        frame.passDirty = true;
      }
      break;
    case 42: // bonePalette
      if (s.currentId < 0) throw new CommandBufferError("bone palette set before any program");
      exec.state.bonePalette = f32.subarray(p, p + len);
      if (writeUniformBonesAt(exec.uniformBank[s.currentId], len / 16, f32, p)) {
        frame.passDirty = true;
      }
      break;
    case 7: { // mesh
      const m = exec.meshes.get(words[p]);
      if (!m) throw new CommandBufferError(`mesh ${words[p]} was never uploaded`);
      s.boundMesh = m;
      break;
    }
    case 21: // updateMesh
      updateWgpuMeshOp(exec, frame, words[p], f32.subarray(p + 1, p + len));
      break;
    case 50: { // replaceMesh
      const vlen = words[p + 1];
      replaceWgpuMeshOp(
        exec,
        frame,
        words[p],
        f32.subarray(p + 2, p + 2 + vlen),
        words.subarray(p + 2 + vlen, p + len),
      );
      break;
    }
    case 14: // textures
      setWgpuTextures(exec, words[p], words[p + 1], words[p + 2]);
      break;
    case 8: // draw
      recordWgpuDrawStream(exec, frame, openPass, "draw", words[p], words[p + 1]);
      break;
    case 9: // instanced
      recordWgpuDrawStream(exec, frame, openPass, "instanced", words[p], 0, f32, p + 1, len - 1);
      break;
    case 30: // instancedXform
      recordWgpuDrawStream(exec, frame, openPass, "instancedXform", words[p], 0, f32, p + 1, len - 1);
      break;
    case 18: // pass
      dispatchFullscreenPassOp(exec, frame, words[p]);
      break;
    case 10: // blend
      s.blendMode = words[p];
      break;
    case 11: // depth
      s.depthTest = words[p] !== 0;
      s.depthWrite = words[p + 1] !== 0;
      break;
    case 25: // cull
      s.cullMode = words[p];
      break;
  }
}

/** Dispatches one decoded draw-command buffer opcode object onto the WebGPU executor. */
export function dispatchWgpuCommand(exec, frame, c) {
  if (c.op === "buildCausticMap") {
    dispatchBuildCausticMapOp(exec, frame, {
      target: c.target,
      resolution: c.resolution,
      photonsPerTexel: c.photonsPerTexel,
      seed: c.seed,
      revisionKey: `${c.revisionLo}:${c.revisionHi}`,
      frameMat: c.frameMat,
      clear: true,
      passIndex: 0,
      totalPasses: Math.max(1, c.photonsPerTexel),
    });
    return;
  }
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
      s.viewport.x = 0;
      s.viewport.y = 0;
      s.viewport.width = c.width;
      s.viewport.height = c.height;
      break;
    case "viewportRect":
      s.viewport.x = c.x;
      s.viewport.y = c.y;
      s.viewport.width = c.width;
      s.viewport.height = c.height;
      break;
    case "program":
      selectWgpuProgram(exec, c.id);
      break;
    case "mat4":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, c.slot, writeUniformMat4(exec.uniformBank[s.currentId], c.slot, c.value));
      break;
    case "vec4":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, c.slot, writeUniformVec4(exec.uniformBank[s.currentId], c.slot, c.value));
      break;
    case "f32":
      if (s.currentId < 0) throw new CommandBufferError("uniform set before any program");
      markUniformDirty(frame, c.slot, writeUniformF32(exec.uniformBank[s.currentId], c.slot, c.value));
      break;
    case "lights":
      if (s.currentId < 0) throw new CommandBufferError("lights set before any program");
      if (writeUniformLights(exec.uniformBank[s.currentId], c.count, c.value)) {
        frame.passDirty = true;
      }
      break;
    case "bonePalette":
      if (s.currentId < 0) throw new CommandBufferError("bone palette set before any program");
      exec.state.bonePalette = c.matrices;
      if (writeUniformBones(exec.uniformBank[s.currentId], c.matrices)) {
        frame.passDirty = true;
      }
      break;
    case "mesh": {
      const m = exec.meshes.get(c.id);
      if (!m) throw new CommandBufferError(`mesh ${c.id} was never uploaded`);
      s.boundMesh = m;
      break;
    }
    case "updateMesh":
      updateWgpuMeshOp(exec, frame, c.id, c.vertices);
      break;
    case "replaceMesh":
      replaceWgpuMeshOp(exec, frame, c.id, c.vertices, c.indices);
      break;
    case "textures":
      setWgpuTextures(exec, c.ids[0], c.ids[1], c.ids[2]);
      break;
    case "draw":
    case "instanced":
    case "instancedXform":
      recordWgpuDraw(exec, frame, openPass, c.op, c);
      break;
    case "pass":
      dispatchFullscreenPassOp(exec, frame, c.id);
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
