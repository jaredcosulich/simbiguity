// webgl2-word-dispatch.js — allocation-free word-stream command dispatch,
// redundant GL state elision, and paced word-stream execution for `WebGL2Executor`.

import {
  CommandBufferError, LIGHT_SPECTRAL_STRIDE, LIGHT_STRIDE, NO_TEXTURE, SCREEN,
} from "./command-decode.js";
import {
  BAKED_ATLAS_UNIT,
  FRESNEL_LUT_UNIT,
  HEIGHT_UNIT,
  LUT_UNIT,
  PROJECTOR_UNIT,
  REFL_PROBES_UNIT,
  attachCubeFace,
  attachShadowLayer,
  bindCloudDetailAtlas,
  bindCloudShadowTarget,
  bindGradingLutAtlas,
  bindGrassBendAtlas,
  bindLightLutAtlas,
  bindPassTexture,
  bindReflProbesAtlas,
  bindShadowTarget,
  bindSkyIblAtlas,
  bindTerrainAtlas,
  bindUploadedMesh,
  bindUploadedTexture,
  bindUploadedVolume,
  clearBoundTarget,
  drawFullscreenPass,
  replaceUploadedMesh,
  updateUploadedMesh,
  uploadBakedArrayAtlas,
  uploadCloudDetailAtlas,
  uploadGradingLutAtlas,
  uploadGrassBendAtlas,
  uploadLightLutAtlas,
  uploadProbesAtlas,
  uploadReflProbesAtlas,
  uploadSkyIblAtlas,
  uploadTerrainAtlas,
} from "./gl-bindings.js";
import { drawInstanced, drawInstancedTransforms, setBlend, setCull, setDepth } from "./gl-ops.js";
import { applyPaceAction, paceWordAction } from "./gl-pace.js";
import {
  setCachedUniformF32,
  setCachedUniformLightSpectraAt,
  setCachedUniformLightsAt,
  setCachedUniformMat4At,
  setCachedUniformVec4At,
} from "./gl-uniform-cache.js";

const ZERO_VEC4 = new Float32Array(4);
const CLEAR_RGBA_SCRATCH = [0, 0, 0, 1];
const CMD_SCRATCH = { count: 0, offsets: null, transforms: null, width: 0, height: 0, layers: 0, size: 0, texels: null };

/** Selects program `id`, eliding redundant `gl.useProgram`, resetting per-frame weather/probe slots, and binding atlases. */
export function bindProgramOp(exec, gl, id) {
  exec.current = exec.getProgram(id);
  exec.currentId = id;
  if (exec._activeGlProg !== exec.current.prog) {
    gl.useProgram(exec.current.prog);
    exec._activeGlProg = exec.current.prog;
  }
  setCachedUniformVec4At(gl, exec.current, 103, ZERO_VEC4, 0);
  for (let ws = 116; ws <= 119; ws++) {
    setCachedUniformVec4At(gl, exec.current, ws, ZERO_VEC4, 0);
  }
  setCachedUniformVec4At(gl, exec.current, 128, ZERO_VEC4, 0);
  setCachedUniformVec4At(gl, exec.current, 129, ZERO_VEC4, 0);
  if (id === 7 && exec.gradingLut) bindGradingLutAtlas(gl, exec.gradingLut);
  if (id === 21 && exec.terrain) bindTerrainAtlas(gl, exec.terrain);
  if (id === 24 && exec.grassBend) bindGrassBendAtlas(gl, exec.grassBend);
  if ((id === 15 || id === 23 || id === 24 || id === 25) && exec.skyIbl) bindSkyIblAtlas(gl, exec.skyIbl);
  if (id === 18 && exec.cloudDetail) bindCloudDetailAtlas(gl, exec.cloudDetail);
  if ((id === 15 || id === 23 || id === 24 || id === 25) && exec.reflProbes) bindReflProbesAtlas(gl, exec.reflProbes);
  if ((id === 4 || id === 21 || id === 22 || id === 23 || id === 24 || id === 25 || id === 30) && exec.lightLut) {
    bindLightLutAtlas(gl, exec.lightLut);
  }
}

function bindTexturesWordOp(exec, gl, id0, id1, id2) {
  const textures = exec.textures;
  const neutral = exec.neutral;
  if (id0 !== NO_TEXTURE && !textures.has(id0)) throw new CommandBufferError(`texture ${id0} was never uploaded`);
  if (id1 !== NO_TEXTURE && !textures.has(id1)) throw new CommandBufferError(`texture ${id1} was never uploaded`);
  if (id2 !== NO_TEXTURE && !textures.has(id2)) throw new CommandBufferError(`texture ${id2} was never uploaded`);
  const t0 = id0 === NO_TEXTURE ? neutral[0] : textures.get(id0);
  const t1 = id1 === NO_TEXTURE ? neutral[1] : textures.get(id1);
  const t2 = id2 === NO_TEXTURE ? neutral[2] : textures.get(id2);
  let changed = false;
  if (exec._boundTex0 !== t0) {
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, t0);
    exec._boundTex0 = t0;
    changed = true;
  }
  if (exec._boundTex1 !== t1) {
    gl.activeTexture(gl.TEXTURE0 + 1);
    gl.bindTexture(gl.TEXTURE_2D, t1);
    exec._boundTex1 = t1;
    changed = true;
  }
  if (exec._boundTex2 !== t2) {
    gl.activeTexture(gl.TEXTURE0 + 2);
    gl.bindTexture(gl.TEXTURE_2D, t2);
    exec._boundTex2 = t2;
    changed = true;
  }
  if (changed) gl.activeTexture(gl.TEXTURE0);
}

function dispatchGlAtlasWord(exec, gl, op, words, f32, p, len) {
  switch (op) {
    case 41: { // uploadTexture
      gl.activeTexture(gl.TEXTURE0);
      exec._boundTex0 = null;
      const pixels = new Uint8Array(words.buffer, words.byteOffset + (p + 4) * 4, (len - 4) * 4);
      exec.uploadTexture(words[p], words[p + 1], words[p + 2], pixels, words[p + 3] !== 0);
      return true;
    }
    case 31: // terrain
      CMD_SCRATCH.width = words[p]; CMD_SCRATCH.height = words[p + 1]; CMD_SCRATCH.texels = words.subarray(p + 2, p + len);
      exec.terrain = uploadTerrainAtlas(gl, exec.terrain, CMD_SCRATCH);
      return true;
    case 32: // grass
      CMD_SCRATCH.width = words[p]; CMD_SCRATCH.height = words[p + 1]; CMD_SCRATCH.texels = words.subarray(p + 2, p + len);
      exec.grassBend = uploadGrassBendAtlas(gl, exec.grassBend, CMD_SCRATCH);
      return true;
    case 33: // skyIbl
      CMD_SCRATCH.width = words[p]; CMD_SCRATCH.height = words[p + 1]; CMD_SCRATCH.texels = f32.subarray(p + 2, p + len);
      exec.skyIbl = uploadSkyIblAtlas(gl, exec.skyIbl, CMD_SCRATCH);
      return true;
    case 40: // reflProbes
      CMD_SCRATCH.width = words[p]; CMD_SCRATCH.height = words[p + 1]; CMD_SCRATCH.texels = f32.subarray(p + 2, p + len);
      exec.reflProbes = uploadReflProbesAtlas(gl, exec.reflProbes, CMD_SCRATCH);
      return true;
    case 34: // lightLut
      CMD_SCRATCH.width = words[p]; CMD_SCRATCH.height = words[p + 1]; CMD_SCRATCH.texels = f32.subarray(p + 2, p + len);
      exec.lightLut = uploadLightLutAtlas(gl, exec.lightLut, CMD_SCRATCH);
      return true;
    case 35: // gradingLut
      CMD_SCRATCH.size = words[p]; CMD_SCRATCH.texels = words.subarray(p + 1, p + len);
      exec.gradingLut = uploadGradingLutAtlas(gl, exec.gradingLut, CMD_SCRATCH);
      return true;
    case 39: // cloudDetail
      CMD_SCRATCH.size = words[p]; CMD_SCRATCH.texels = words.subarray(p + 1, p + len);
      exec.cloudDetail = uploadCloudDetailAtlas(gl, exec.cloudDetail, CMD_SCRATCH);
      return true;
    case 24: // probes
      CMD_SCRATCH.width = words[p]; CMD_SCRATCH.height = words[p + 1]; CMD_SCRATCH.texels = f32.subarray(p + 2, p + len);
      exec.probes = uploadProbesAtlas(gl, exec.probes, CMD_SCRATCH);
      return true;
    case 38: // bakedAtlas
      CMD_SCRATCH.width = words[p]; CMD_SCRATCH.height = words[p + 1]; CMD_SCRATCH.layers = words[p + 2]; CMD_SCRATCH.texels = f32.subarray(p + 3, p + len);
      exec.bakedAtlas = uploadBakedArrayAtlas(gl, exec.bakedAtlas, CMD_SCRATCH, BAKED_ATLAS_UNIT);
      return true;
    default:
      return false;
  }
}

function dispatchGlTargetWord(exec, gl, op, words, p) {
  switch (op) {
    case 15: // target
      exec.ensureTargetValues(words[p], words[p + 1], words[p + 2], words[p + 3]);
      return true;
    case 16: { // bindTarget
      if (exec._shadowUnculled) {
        exec._shadowUnculled = false;
        const nextCull = exec.cullMode ?? 0;
        setCull(gl, nextCull);
        exec._glCull = nextCull;
      }
      const id = words[p];
      exec.bindTarget(id === SCREEN ? null : exec.getTarget(id));
      return true;
    }
    case 17: { // bindTexture
      const unit = words[p];
      const target = words[p + 1];
      const attachment = words[p + 2];
      if (exec.currentId === 7 && unit === 0 && attachment === 0) {
        exec.lastPreTonemapTargetId = target;
      }
      if (unit === 0) exec._boundTex0 = null;
      else if (unit === 1) exec._boundTex1 = null;
      else if (unit === 2) exec._boundTex2 = null;
      bindPassTexture(gl, exec.getTarget(target), unit, attachment, target);
      return true;
    }
    case 19: // cubeFace
      exec._shadowUnculled = true;
      setCull(gl, 2);
      exec._glCull = 2;
      exec.bound = attachCubeFace(gl, exec.getTarget(words[p]), words[p], words[p + 1]);
      return true;
    case 37: // shadowLayer
      exec._shadowUnculled = true;
      setCull(gl, 2);
      exec._glCull = 2;
      exec.bound = attachShadowLayer(gl, exec.getTarget(words[p]), words[p], words[p + 1]);
      return true;
    case 20: // shadow
      bindShadowTarget(gl, exec.getTarget(words[p + 1]), words[p], words[p + 1]);
      return true;
    case 22: // volume
      bindUploadedVolume(gl, exec.volumes, words[p]);
      return true;
    case 23: // projector
      bindUploadedTexture(gl, exec.textures, words[p], PROJECTOR_UNIT);
      return true;
    case 26: // lut
      bindUploadedTexture(gl, exec.textures, words[p], LUT_UNIT);
      return true;
    case 27: // fresnelLut
      bindUploadedTexture(gl, exec.textures, words[p], FRESNEL_LUT_UNIT);
      return true;
    case 28: // heightMap
      bindUploadedTexture(gl, exec.textures, words[p], HEIGHT_UNIT);
      return true;
    case 29: // cloudShadow
      bindCloudShadowTarget(gl, exec.getTarget(words[p]), words[p]);
      return true;
    case 48: // buildCausticMap (CPU fallback on WebGL2; records latest revision)
      exec._lastCausticRevisionKey = `${words[p + 4]}:${words[p + 5]}`;
      return true;
    case 49: { // bindCausticMap
      const unit = words[p + 1] === 1 ? REFL_PROBES_UNIT : PROJECTOR_UNIT;
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, exec.causticMap ? exec.causticMap.tex : exec.neutral[0]);
      gl.activeTexture(gl.TEXTURE0);
      return true;
    }
    default:
      return false;
  }
}

/** Replays one validated command word directly from `(words, f32)` with zero per-command allocations. */
export function dispatchGlWord(exec, passPrograms, op, words, f32, p, len) {
  const gl = exec.gl;
  if (dispatchGlTargetWord(exec, gl, op, words, p) || dispatchGlAtlasWord(exec, gl, op, words, f32, p, len)) {
    return;
  }
  switch (op) {
    case 1: // clear
      CLEAR_RGBA_SCRATCH[0] = f32[p];
      CLEAR_RGBA_SCRATCH[1] = f32[p + 1];
      CLEAR_RGBA_SCRATCH[2] = f32[p + 2];
      CLEAR_RGBA_SCRATCH[3] = f32[p + 3];
      exec._depthWrite = true;
      clearBoundTarget(gl, exec.bound, CLEAR_RGBA_SCRATCH);
      break;
    case 2: { // viewport
      const w = words[p];
      const h = words[p + 1];
      if (exec._vpX !== 0 || exec._vpY !== 0 || exec._vpW !== w || exec._vpH !== h) {
        gl.viewport(0, 0, w, h);
        exec._vpX = 0; exec._vpY = 0; exec._vpW = w; exec._vpH = h;
      }
      break;
    }
    case 36: { // viewportRect
      const x = words[p], y = words[p + 1], w = words[p + 2], h = words[p + 3];
      if (exec._vpX !== x || exec._vpY !== y || exec._vpW !== w || exec._vpH !== h) {
        gl.viewport(x, y, w, h);
        exec._vpX = x; exec._vpY = y; exec._vpW = w; exec._vpH = h;
      }
      break;
    }
    case 3: // program
      bindProgramOp(exec, gl, words[p]);
      break;
    case 4: // mat4
      if (!exec.current) throw new CommandBufferError("uniform set before any program");
      setCachedUniformMat4At(gl, exec.current, words[p], f32, p + 1);
      break;
    case 5: // vec4
      if (!exec.current) throw new CommandBufferError("uniform set before any program");
      setCachedUniformVec4At(gl, exec.current, words[p], f32, p + 1);
      break;
    case 6: // f32
      if (!exec.current) throw new CommandBufferError("uniform set before any program");
      setCachedUniformF32(gl, exec.current, words[p], f32[p + 1]);
      break;
    case 13: // lights
      if (!exec.current) throw new CommandBufferError("lights set before any program");
      setCachedUniformLightsAt(gl, exec.current, len / LIGHT_STRIDE, f32, p);
      break;
    case 51: // lightSpectra
      if (!exec.current) throw new CommandBufferError("light spectra set before any program");
      setCachedUniformLightSpectraAt(gl, exec.current, len / LIGHT_SPECTRAL_STRIDE, f32, p);
      break;
    case 42: // bonePalette
      if (!exec.current) throw new CommandBufferError("bone palette set before any program");
      if (exec.current.bones) {
        gl.uniformMatrix4fv(exec.current.bones, false, f32.subarray(p, p + len));
      }
      break;
    case 7: { // mesh
      const id = words[p];
      if (exec._boundMeshId !== id) {
        bindUploadedMesh(gl, exec.meshes, id);
        exec._boundMeshId = id;
      }
      break;
    }
    case 21: // updateMesh
      exec._boundMeshId = -1;
      updateUploadedMesh(gl, exec.meshes, words[p], f32.subarray(p + 1, p + len));
      break;
    case 50: { // replaceMesh
      exec._boundMeshId = -1;
      const vlen = words[p + 1];
      replaceUploadedMesh(
        gl,
        exec.meshes,
        words[p],
        f32.subarray(p + 2, p + 2 + vlen),
        words.subarray(p + 2 + vlen, p + len),
      );
      break;
    }
    case 14: // textures
      bindTexturesWordOp(exec, gl, words[p], words[p + 1], words[p + 2]);
      break;
    case 8: // draw
      gl.drawElements(gl.TRIANGLES, words[p], gl.UNSIGNED_INT, words[p + 1] * 4);
      break;
    case 9: // instanced
      CMD_SCRATCH.count = words[p];
      CMD_SCRATCH.offsets = f32.subarray(p + 1, p + len);
      drawInstanced(gl, exec.instanceBuffer, CMD_SCRATCH);
      break;
    case 30: // instancedXform
      CMD_SCRATCH.count = words[p];
      CMD_SCRATCH.transforms = f32.subarray(p + 1, p + len);
      drawInstancedTransforms(gl, exec.instanceBuffer, CMD_SCRATCH);
      break;
    case 10: { // blend
      const mode = words[p];
      if (exec._blendMode !== mode) {
        setBlend(gl, mode);
        exec._blendMode = mode;
      }
      break;
    }
    case 11: { // depth
      const test = words[p] !== 0;
      const write = words[p + 1] !== 0;
      if (exec._depthTest !== test || exec._depthWrite !== write) {
        setDepth(gl, test, write);
        exec._depthTest = test;
        exec._depthWrite = write;
      }
      break;
    }
    case 25: { // cull
      const mode = words[p];
      exec.cullMode = mode;
      if (exec._glCull !== mode) {
        setCull(gl, mode);
        exec._glCull = mode;
      }
      break;
    }
    case 18: // pass
      exec._boundMeshId = -1;
      drawFullscreenPass(gl, passPrograms, exec.currentId, words[p]);
      break;
    case 43: // beginSegment (pass-through on WebGL2)
    case 44: // endSegment (pass-through on WebGL2)
    case 46: // cullSegment (pass-through on WebGL2)
    case 47: // drawBounds (pass-through on WebGL2)
      break;
    case 45: // replaySegment (unsupported on WebGL2)
      throw new CommandBufferError("WebGL2 executor does not support ReplaySegment");
  }
}

/** Replays a validated command word stream asynchronously with zero per-command object allocations. */
export async function runPacedStream(exec, passPrograms, words, f32, isCurrent) {
  const gl = exec.gl;
  let drawsSinceFlush = 0;
  let i = 2;
  const n = words.length;
  while (i < n) {
    const header = words[i];
    const op = header & 0xff;
    const len = header >>> 8;
    const p = i + 1;
    const action = paceWordAction(op, len > 0 ? words[p] : 0, drawsSinceFlush, exec.bound !== null);
    if (action !== "none") {
      drawsSinceFlush = 0;
      if (await applyPaceAction(gl, action) && !isCurrent()) return false;
    }
    if (
      op === 3
      && typeof exec.ensureProgramAsync === "function"
      && (!exec.programs || !exec.programs[words[p]])
    ) {
      await exec.ensureProgramAsync(words[p]);
      if (!isCurrent()) return false;
    }
    dispatchGlWord(exec, passPrograms, op, words, f32, p, len);
    if (op === 38) {
      await new Promise((r) => setTimeout(r, 0));
      if (!isCurrent()) return false;
    }
    if (op === 8 || op === 9 || op === 30 || op === 18) {
      drawsSinceFlush += 1;
    }
    i = p + len;
  }
  return true;
}
