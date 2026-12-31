// webgl2-executor-methods.js — prototype method installation for WebGL2Executor
// (texture/streamed/volume uploads, readback, and render-target/program helpers).

import { CommandBufferError } from "./command-decode.js";
import { upsertVolume } from "./gl-bindings.js";
import {
  createCompressedTexture,
  createMipChainTexture,
  createTexture,
  probeGlCompressedFormats,
  uploadVolumeTexture,
} from "./gl-ops.js";
import {
  readCanvasRgbaFrame,
  readLuminanceReductionFrame,
  readPreTonemapHdrFrame,
} from "./gl-readback.js";
import {
  allocateGlStreamedSlot,
  releaseGlStreamedSlot,
  writeGlStreamedSlot,
} from "./gl-streamed-texture.js";
import { compileProgramAsync, getOrCompileProgram } from "./webgl2-dispatch.js";

/** Replaces texture `id` on `exec`, deleting any prior WebGLTexture and clearing binding caches. */
export function replaceGlTexture(exec, id, tex) {
  const old = exec.textures.get(id);
  if (old && old !== tex) exec.gl.deleteTexture(old);
  exec.textures.set(id, tex);
  exec._halfFloatMeta?.delete(id);
  exec._boundTex0 = null;
  exec._boundTex1 = null;
  exec._boundTex2 = null;
}

/** Installs texture, streamed-mipmap, volume, readback, target, and program methods on `proto`. */
export function installWebGL2ExecutorMethods(proto, programs, uploadHalfFloat, ensureTarget) {
  Object.assign(proto, {
    uploadTexture(id, width, height, pixels, srgb) {
      replaceGlTexture(this, id, createTexture(this.gl, width, height, pixels, srgb));
    },
    hasTexture(id) {
      return this.textures.has(id);
    },
    uploadHalfFloatTexture(id, width, height, halfPixels) {
      uploadHalfFloat(this, id, width, height, halfPixels);
    },
    supportedCompressedFormats() {
      const { bc3, etc2, astc } = probeGlCompressedFormats(this.gl);
      return { bc3, etc2, astc };
    },
    uploadCompressedTexture(id, mips, formatTag, srgb) {
      replaceGlTexture(this, id, createCompressedTexture(this.gl, mips, formatTag, srgb));
    },
    uploadMipChainTexture(id, mips, srgb) {
      replaceGlTexture(this, id, createMipChainTexture(this.gl, mips, srgb));
    },
    allocateStreamedTexture(id, formatTag, srgb, topDim, levels) {
      allocateGlStreamedSlot(this, id, formatTag, srgb, topDim, levels, replaceGlTexture);
    },
    writeStreamedLevel(id, level, mip) {
      writeGlStreamedSlot(this, id, level, mip);
    },
    releaseStreamedTexture(id, keepTopDim = 0) {
      releaseGlStreamedSlot(this, id, keepTopDim, replaceGlTexture);
    },
    uploadVolume(id, width, height, depth, data, repeat = false) {
      upsertVolume(this.gl, this.volumes, id, width, height, depth, data, uploadVolumeTexture, repeat);
    },
    lastGpuMs() { return this.gpuTimer.poll(); },
    readLuminanceReduction() { return readLuminanceReductionFrame(this); },
    readPreTonemapHdr() { return readPreTonemapHdrFrame(this); },
    readCanvasRgba() { return readCanvasRgbaFrame(this); },
    ensureTargetValues(id, width, height, format) { ensureTarget(this, id, width, height, format); },
    ensureTarget(c) { this.ensureTargetValues(c.id, c.width, c.height, c.format); },
    getTarget(id) {
      const t = this.targets.get(id);
      if (!t) throw new CommandBufferError(`render target ${id} was never created`);
      return t;
    },
    bindTarget(t) {
      this.bound = t;
      this.gl.bindFramebuffer(this.gl.FRAMEBUFFER, t ? t.fbo : null);
    },
    getProgram(id) { return getOrCompileProgram(this, programs, id); },
    async ensureProgramAsync(id) { return compileProgramAsync(this, programs, id); },
    uniformLoc(slot) {
      if (!this.current) throw new CommandBufferError("uniform set before any program");
      return this.current.loc[slot] ?? null;
    },
  });
}
