// wgpu-dispatch-resources.js — render-target binding, resource lookup, and
// mid-frame atlas/texture upload dispatch helpers for `wgpu-dispatch.js`.

import {
  CommandBufferError,
  TARGET_SHADOW,
  TARGET_SHADOW_CUBE,
} from "./command-decode.js";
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

/** Dispatches render-target, shadow, volume, and auxiliary texture bind opcodes. */
export function dispatchResourceCommand(exec, frame, c, closePass) {
  const s = exec.state;
  switch (c.op) {
    case "target":
      exec.ensureTarget(c);
      return true;
    case "bindTarget":
      closePass(frame);
      s.boundTarget = c.id === null ? null : exec.getTarget(c.id);
      s.boundSlice = 0;
      if (c.id === 35) frame.velocityRendered = true;
      return true;
    case "bindTexture": {
      const t = exec.getTarget(c.target);
      const view = t.attachments[c.attachment];
      if (!view) throw new CommandBufferError(`target ${c.target} has no image ${c.attachment}`);
      if (c.unit >= 5) throw new CommandBufferError(`no pass texture unit ${c.unit}`);
      s.passViews[c.unit] = view;
      if (s.passTargetIds) s.passTargetIds[c.unit] = c.target;
      if (c.unit === 3) s.essLutView = view;
      if (c.unit === 4) s.fresnelLutView = view;
      return true;
    }
    case "cubeFace": {
      const t = exec.getTarget(c.target);
      if (!t.cube) throw new CommandBufferError(`target ${c.target} is not a cube`);
      closePass(frame);
      s.boundTarget = t;
      s.boundSlice = c.face;
      return true;
    }
    case "shadowLayer": {
      const t = exec.getTarget(c.target);
      if (!t.array) throw new CommandBufferError(`target ${c.target} is not a shadow array`);
      closePass(frame);
      s.boundTarget = t;
      s.boundSlice = c.layer;
      return true;
    }
    case "shadow": {
      const t = exec.getTarget(c.target);
      if (t.format !== TARGET_SHADOW && t.format !== TARGET_SHADOW_CUBE) {
        throw new CommandBufferError(`target ${c.target} is not a shadow map`);
      }
      if (t.cube) s.shadowCubeViews[c.slot] = t.sampleView;
      else s.shadowArrayView = t.sampleView;
      return true;
    }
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

/** Dispatches mid-frame atlas, LUT, and 2D RGBA8 texture upload opcodes. */
export function dispatchAtlasUpload(exec, frame, c, flushBeforeMidFrameUpload) {
  switch (c.op) {
    case "probes": {
      const probeBytes = new Uint8Array(c.texels.buffer, c.texels.byteOffset, c.texels.byteLength);
      const probeHash = computeBytesHash(probeBytes, 0, probeBytes.byteLength);
      if (exec.probes && exec.probes.width === c.width && exec.probes.height === c.height && exec._lastProbeHash === probeHash) {
        return true;
      }
      flushBeforeMidFrameUpload(exec, frame);
      exec.probes = uploadWgpuFloat2d(exec.device, c.width, c.height, c.texels, exec.probes);
      exec._lastProbeHash = probeHash;
      if (exec.giEngine) exec.giEngine.probeSeeded = false;
      return true;
    }
    case "bakedAtlas":
      flushBeforeMidFrameUpload(exec, frame);
      exec.bakedAtlas = uploadWgpuFloat2dArray(exec.device, c.width, c.height, c.layers, c.texels, exec.bakedAtlas);
      return true;
    case "terrain":
      flushBeforeMidFrameUpload(exec, frame);
      exec.terrain = uploadWgpuPacked2d(exec.device, c.width, c.height, c.texels, exec.terrain);
      return true;
    case "grass":
      flushBeforeMidFrameUpload(exec, frame);
      exec.grassBend = uploadWgpuPacked2d(exec.device, c.width, c.height, c.texels, exec.grassBend);
      return true;
    case "skyIbl":
      flushBeforeMidFrameUpload(exec, frame);
      exec.skyIbl = uploadWgpuFloat2d(exec.device, c.width, c.height, c.texels, exec.skyIbl);
      return true;
    case "reflProbes":
      flushBeforeMidFrameUpload(exec, frame);
      exec.reflProbes = uploadWgpuFloat2d(exec.device, c.width, c.height, c.texels, exec.reflProbes);
      return true;
    case "lightLut":
      flushBeforeMidFrameUpload(exec, frame);
      exec.lightLut = uploadWgpuFloat2d(exec.device, c.width, c.height, c.texels, exec.lightLut);
      return true;
    case "gradingLut":
      flushBeforeMidFrameUpload(exec, frame);
      exec.gradingLut = uploadWgpuGradingLut3d(exec.device, c.size, c.texels, exec.gradingLut);
      return true;
    case "cloudDetail":
      flushBeforeMidFrameUpload(exec, frame);
      exec.cloudDetail = uploadWgpuGradingLut3d(exec.device, c.size, c.texels, exec.cloudDetail);
      return true;
    case "uploadTexture":
      flushBeforeMidFrameUpload(exec, frame);
      exec.uploadTexture(c.id, c.width, c.height, c.pixels, c.srgb);
      return true;
    default:
      return false;
  }
}
