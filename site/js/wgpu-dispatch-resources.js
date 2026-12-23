// wgpu-dispatch-resources.js — render-target binding, resource lookup, and
// mid-frame atlas/texture upload dispatch helpers for `wgpu-dispatch.js`.

import {
  CommandBufferError,
  SCREEN,
  TARGET_SHADOW,
  TARGET_SHADOW_CUBE,
} from "./command-decode.js";
import { invalidateGroup1BindGroupCache } from "./wgpu-bindgroups.js";
import { computeBytesHash } from "./wgpu-restir-gi-layout.js";
import {
  uploadWgpuFloat2d,
  uploadWgpuFloat2dArray,
  uploadWgpuGradingLut3d,
  uploadWgpuPacked2d,
} from "./wgpu-resources.js";

/** Returns the `GPUTextureView` for uploaded texture `id`, throwing if absent. */
export function requireUploadedTexture(exec, id) {
  const t = exec.textures.get(id);
  if (!t) throw new CommandBufferError(`texture ${id} was never uploaded`);
  return t.view;
}

function bindTargetOp(exec, frame, id, closePass) {
  closePass(frame);
  exec.state.boundTarget = id === null ? null : exec.getTarget(id);
  exec.state.boundSlice = 0;
  if (id === 35) frame.velocityRendered = true;
}

function bindTextureOp(exec, unit, targetId, attachment) {
  const s = exec.state;
  const t = exec.getTarget(targetId);
  const view = t.attachments[attachment];
  if (!view) throw new CommandBufferError(`target ${targetId} has no image ${attachment}`);
  if (unit >= 5) throw new CommandBufferError(`no pass texture unit ${unit}`);
  s.passViews[unit] = view;
  if (s.passTargetIds) s.passTargetIds[unit] = targetId;
  if (unit === 3) s.essLutView = view;
  if (unit === 4) s.fresnelLutView = view;
}

function cubeFaceOp(exec, frame, targetId, face, closePass) {
  const t = exec.getTarget(targetId);
  if (!t.cube) throw new CommandBufferError(`target ${targetId} is not a cube`);
  closePass(frame);
  exec.state.boundTarget = t;
  exec.state.boundSlice = face;
}

function shadowLayerOp(exec, frame, targetId, layer, closePass) {
  const t = exec.getTarget(targetId);
  if (!t.array) throw new CommandBufferError(`target ${targetId} is not a shadow array`);
  closePass(frame);
  exec.state.boundTarget = t;
  exec.state.boundSlice = layer;
}

function shadowOp(exec, slot, targetId) {
  const t = exec.getTarget(targetId);
  if (t.format !== TARGET_SHADOW && t.format !== TARGET_SHADOW_CUBE) {
    throw new CommandBufferError(`target ${targetId} is not a shadow map`);
  }
  if (t.cube) exec.state.shadowCubeViews[slot] = t.sampleView;
  else exec.state.shadowArrayView = t.sampleView;
}

function uploadProbesOp(exec, frame, width, height, texels, flushBeforeMidFrameUpload) {
  const probeBytes = new Uint8Array(texels.buffer, texels.byteOffset, texels.byteLength);
  const probeHash = computeBytesHash(probeBytes, 0, probeBytes.byteLength);
  if (exec.probes && exec.probes.width === width && exec.probes.height === height && exec._lastProbeHash === probeHash) {
    return;
  }
  flushBeforeMidFrameUpload(exec, frame);
  const prev = exec.probes;
  exec.probes = uploadWgpuFloat2d(exec.device, width, height, texels, prev);
  if (exec.probes !== prev) invalidateGroup1BindGroupCache(exec);
  exec._lastProbeHash = probeHash;
  if (exec.giEngine) exec.giEngine.probeSeeded = false;
}

/** Dispatches render-target, shadow, volume, and auxiliary texture opcodes directly from the word stream. */
export function dispatchResourceWord(exec, frame, op, words, p, closePass) {
  const s = exec.state;
  switch (op) {
    case 15: // target
      exec.ensureTargetValues(words[p], words[p + 1], words[p + 2], words[p + 3]);
      return true;
    case 16: // bindTarget
      bindTargetOp(exec, frame, words[p] === SCREEN ? null : words[p], closePass);
      return true;
    case 17: // bindTexture
      bindTextureOp(exec, words[p], words[p + 1], words[p + 2]);
      return true;
    case 19: // cubeFace
      cubeFaceOp(exec, frame, words[p], words[p + 1], closePass);
      return true;
    case 37: // shadowLayer
      shadowLayerOp(exec, frame, words[p], words[p + 1], closePass);
      return true;
    case 20: // shadow
      shadowOp(exec, words[p], words[p + 1]);
      return true;
    case 22: { // volume
      const v = exec.volumes.get(words[p]);
      if (!v) throw new CommandBufferError(`volume ${words[p]} was never uploaded`);
      s.volumeEntry = v;
      return true;
    }
    case 23: // projector
      s.projView = requireUploadedTexture(exec, words[p]);
      return true;
    case 29: { // cloudShadow
      const t = exec.getTarget(words[p]);
      if (!t.attachments[0]) throw new CommandBufferError(`cloud shadow target ${words[p]} has no colour image`);
      s.projView = t.attachments[0];
      return true;
    }
    case 26: // lut
      s.essLutView = requireUploadedTexture(exec, words[p]);
      return true;
    case 27: // fresnelLut
      s.fresnelLutView = requireUploadedTexture(exec, words[p]);
      return true;
    case 28: // heightMap
      s.heightView = requireUploadedTexture(exec, words[p]);
      return true;
    case 49: { // bindCausticMap
      const view = exec.causticView ?? exec.neutral.whiteLin.view;
      if (words[p + 1] === 1) {
        s.causticDedicatedView = view;
      } else {
        s.projView = view;
        s.causticDedicatedView = null;
      }
      return true;
    }
    default:
      return false;
  }
}

function replaceAtlasSlot(exec, field, next) {
  const prev = exec[field];
  exec[field] = next;
  if (next !== prev) invalidateGroup1BindGroupCache(exec);
  return true;
}

/** Dispatches mid-frame atlas, LUT, and 2D RGBA8 texture upload opcodes directly from the word stream. */
export function dispatchAtlasWord(exec, frame, op, words, f32, p, len, flushBeforeMidFrameUpload) {
  switch (op) {
    case 24: // probes
      uploadProbesOp(exec, frame, words[p], words[p + 1], f32.subarray(p + 2, p + len), flushBeforeMidFrameUpload);
      return true;
    case 38: // bakedAtlas
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "bakedAtlas", uploadWgpuFloat2dArray(exec.device, words[p], words[p + 1], words[p + 2], f32.subarray(p + 3, p + len), exec.bakedAtlas));
    case 31: // terrain
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "terrain", uploadWgpuPacked2d(exec.device, words[p], words[p + 1], words.subarray(p + 2, p + len), exec.terrain));
    case 32: // grass
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "grassBend", uploadWgpuPacked2d(exec.device, words[p], words[p + 1], words.subarray(p + 2, p + len), exec.grassBend));
    case 33: // skyIbl
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "skyIbl", uploadWgpuFloat2d(exec.device, words[p], words[p + 1], f32.subarray(p + 2, p + len), exec.skyIbl));
    case 40: // reflProbes
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "reflProbes", uploadWgpuFloat2d(exec.device, words[p], words[p + 1], f32.subarray(p + 2, p + len), exec.reflProbes));
    case 34: // lightLut
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "lightLut", uploadWgpuFloat2d(exec.device, words[p], words[p + 1], f32.subarray(p + 2, p + len), exec.lightLut));
    case 35: // gradingLut
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "gradingLut", uploadWgpuGradingLut3d(exec.device, words[p], words.subarray(p + 1, p + len), exec.gradingLut));
    case 39: // cloudDetail
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "cloudDetail", uploadWgpuGradingLut3d(exec.device, words[p], words.subarray(p + 1, p + len), exec.cloudDetail));
    case 41: { // uploadTexture
      flushBeforeMidFrameUpload(exec, frame);
      const pixels = new Uint8Array(words.buffer, words.byteOffset + (p + 4) * 4, (len - 4) * 4);
      exec.uploadTexture(words[p], words[p + 1], words[p + 2], pixels, words[p + 3] !== 0);
      return true;
    }
    default:
      return false;
  }
}

/** Dispatches render-target, shadow, volume, and auxiliary texture bind opcodes from a decoded object. */
export function dispatchResourceCommand(exec, frame, c, closePass) {
  const s = exec.state;
  switch (c.op) {
    case "target":
      exec.ensureTarget(c);
      return true;
    case "bindTarget":
      bindTargetOp(exec, frame, c.id, closePass);
      return true;
    case "bindTexture":
      bindTextureOp(exec, c.unit, c.target, c.attachment);
      return true;
    case "cubeFace":
      cubeFaceOp(exec, frame, c.target, c.face, closePass);
      return true;
    case "shadowLayer":
      shadowLayerOp(exec, frame, c.target, c.layer, closePass);
      return true;
    case "shadow":
      shadowOp(exec, c.slot, c.target);
      return true;
    case "volume": {
      const v = exec.volumes.get(c.id);
      if (!v) throw new CommandBufferError(`volume ${c.id} was never uploaded`);
      s.volumeEntry = v;
      return true;
    }
    case "projector":
      s.projView = requireUploadedTexture(exec, c.id);
      return true;
    case "cloudShadow": {
      const t = exec.getTarget(c.target);
      if (!t.attachments[0]) throw new CommandBufferError(`cloud shadow target ${c.target} has no colour image`);
      s.projView = t.attachments[0];
      return true;
    }
    case "bindCausticMap": {
      const view = exec.causticView ?? exec.neutral.whiteLin.view;
      if (c.slot === 1) {
        s.causticDedicatedView = view;
      } else {
        s.projView = view;
        s.causticDedicatedView = null;
      }
      return true;
    }
    case "lut":
      s.essLutView = requireUploadedTexture(exec, c.id);
      return true;
    case "fresnelLut":
      s.fresnelLutView = requireUploadedTexture(exec, c.id);
      return true;
    case "heightMap":
      s.heightView = requireUploadedTexture(exec, c.id);
      return true;
    default:
      return false;
  }
}

/** Dispatches mid-frame atlas, LUT, and 2D RGBA8 texture upload opcodes from a decoded object. */
export function dispatchAtlasUpload(exec, frame, c, flushBeforeMidFrameUpload) {
  switch (c.op) {
    case "probes":
      uploadProbesOp(exec, frame, c.width, c.height, c.texels, flushBeforeMidFrameUpload);
      return true;
    case "bakedAtlas":
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "bakedAtlas", uploadWgpuFloat2dArray(exec.device, c.width, c.height, c.layers, c.texels, exec.bakedAtlas));
    case "terrain":
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "terrain", uploadWgpuPacked2d(exec.device, c.width, c.height, c.texels, exec.terrain));
    case "grass":
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "grassBend", uploadWgpuPacked2d(exec.device, c.width, c.height, c.texels, exec.grassBend));
    case "skyIbl":
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "skyIbl", uploadWgpuFloat2d(exec.device, c.width, c.height, c.texels, exec.skyIbl));
    case "reflProbes":
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "reflProbes", uploadWgpuFloat2d(exec.device, c.width, c.height, c.texels, exec.reflProbes));
    case "lightLut":
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "lightLut", uploadWgpuFloat2d(exec.device, c.width, c.height, c.texels, exec.lightLut));
    case "gradingLut":
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "gradingLut", uploadWgpuGradingLut3d(exec.device, c.size, c.texels, exec.gradingLut));
    case "cloudDetail":
      flushBeforeMidFrameUpload(exec, frame);
      return replaceAtlasSlot(exec, "cloudDetail", uploadWgpuGradingLut3d(exec.device, c.size, c.texels, exec.cloudDetail));
    case "uploadTexture":
      flushBeforeMidFrameUpload(exec, frame);
      exec.uploadTexture(c.id, c.width, c.height, c.pixels, c.srgb);
      return true;
    default:
      return false;
  }
}
