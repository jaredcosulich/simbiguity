// webgl2-dispatch.js — decoded-object WebGL2 command dispatch and paced
// command replay for tests/tools, re-exporting program compilation
// (`webgl2-programs.js`) and allocation-free word-stream dispatch
// (`webgl2-word-dispatch.js`).

import { CommandBufferError } from "./command-decode.js";
import {
  BAKED_ATLAS_UNIT,
  FRESNEL_LUT_UNIT,
  HEIGHT_UNIT,
  LUT_UNIT,
  PROJECTOR_UNIT,
  REFL_PROBES_UNIT,
  attachCubeFace,
  attachShadowLayer,
  bindCloudShadowTarget,
  bindPassTexture,
  bindShadowTarget,
  bindTexturesSlot,
  bindUploadedMesh,
  bindUploadedTexture,
  bindUploadedVolume,
  clearBoundTarget,
  drawFullscreenPass,
  replaceUploadedMesh,
  setLightSpectraUniform,
  setLightsUniform,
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
import { applyPaceAction, paceCommandAction } from "./gl-pace.js";
import {
  setCachedUniformF32,
  setCachedUniformMat4At,
  setCachedUniformVec4At,
} from "./gl-uniform-cache.js";
import { bindProgramOp } from "./webgl2-word-dispatch.js";

export {
  compileEagerPrograms,
  compileProgramAsync,
  getOrCompileProgram,
  initExecutorGlState,
  resetGlFrameTracking,
} from "./webgl2-programs.js";
export { dispatchGlWord, runPacedStream } from "./webgl2-word-dispatch.js";

/** Replays one decoded command object `c` against `exec` and its WebGL2 context. */
export function dispatchCommand(exec, passPrograms, c) {
  const gl = exec.gl;
  switch (c.op) {
    case "clear": clearBoundTarget(gl, exec.bound, c.rgba); break;
    case "viewport": gl.viewport(0, 0, c.width, c.height); break;
    case "viewportRect": gl.viewport(c.x, c.y, c.width, c.height); break;
    case "program":
      bindProgramOp(exec, gl, c.id);
      break;
    case "mat4":
      if (!exec.current) throw new CommandBufferError("uniform set before any program");
      setCachedUniformMat4At(gl, exec.current, c.slot, c.value, 0);
      break;
    case "vec4":
      if (!exec.current) throw new CommandBufferError("uniform set before any program");
      setCachedUniformVec4At(gl, exec.current, c.slot, c.value, 0);
      break;
    case "f32":
      if (!exec.current) throw new CommandBufferError("uniform set before any program");
      setCachedUniformF32(gl, exec.current, c.slot, c.value);
      break;
    case "lights": setLightsUniform(gl, exec.current, c.count, c.value); break;
    case "lightSpectra": setLightSpectraUniform(gl, exec.current, c.count, c.value); break;
    case "mesh": bindUploadedMesh(gl, exec.meshes, c.id); break;
    case "updateMesh": updateUploadedMesh(gl, exec.meshes, c.id, c.vertices); break;
    case "replaceMesh": replaceUploadedMesh(gl, exec.meshes, c.id, c.vertices, c.indices); break;
    case "textures": bindTexturesSlot(gl, exec.textures, exec.neutral, c.ids); break;
    case "uploadTexture":
      gl.activeTexture(gl.TEXTURE0);
      exec.uploadTexture(c.id, c.width, c.height, c.pixels, c.srgb);
      break;
    case "draw": gl.drawElements(gl.TRIANGLES, c.count, gl.UNSIGNED_INT, c.first * 4); break;
    case "instanced": drawInstanced(gl, exec.instanceBuffer, c); break;
    case "instancedXform": drawInstancedTransforms(gl, exec.instanceBuffer, c); break;
    case "terrain": exec.terrain = uploadTerrainAtlas(gl, exec.terrain, c); break;
    case "grass": exec.grassBend = uploadGrassBendAtlas(gl, exec.grassBend, c); break;
    case "skyIbl": exec.skyIbl = uploadSkyIblAtlas(gl, exec.skyIbl, c); break;
    case "reflProbes": exec.reflProbes = uploadReflProbesAtlas(gl, exec.reflProbes, c); break;
    case "lightLut": exec.lightLut = uploadLightLutAtlas(gl, exec.lightLut, c); break;
    case "gradingLut": exec.gradingLut = uploadGradingLutAtlas(gl, exec.gradingLut, c); break;
    case "cloudDetail": exec.cloudDetail = uploadCloudDetailAtlas(gl, exec.cloudDetail, c); break;
    case "blend": setBlend(gl, c.mode); break;
    case "depth": setDepth(gl, c.test, c.write); break;
    case "cull": exec.cullMode = c.mode; setCull(gl, c.mode); break;
    case "target": exec.ensureTarget(c); break;
    case "bindTarget":
      if (exec._shadowUnculled) { exec._shadowUnculled = false; setCull(gl, exec.cullMode ?? 0); }
      exec.bindTarget(c.id === null ? null : exec.getTarget(c.id));
      break;
    case "bindTexture":
      if (exec.currentId === 7 && c.unit === 0 && c.attachment === 0) {
        exec.lastPreTonemapTargetId = c.target;
      }
      bindPassTexture(gl, exec.getTarget(c.target), c.unit, c.attachment, c.target);
      break;
    case "cubeFace":
      exec._shadowUnculled = true;
      setCull(gl, 2);
      exec.bound = attachCubeFace(gl, exec.getTarget(c.target), c.target, c.face);
      break;
    case "shadowLayer":
      exec._shadowUnculled = true;
      setCull(gl, 2);
      exec.bound = attachShadowLayer(gl, exec.getTarget(c.target), c.target, c.layer);
      break;
    case "shadow": bindShadowTarget(gl, exec.getTarget(c.target), c.slot, c.target); break;
    case "volume": bindUploadedVolume(gl, exec.volumes, c.id); break;
    case "projector": bindUploadedTexture(gl, exec.textures, c.id, PROJECTOR_UNIT); break;
    case "probes": exec.probes = uploadProbesAtlas(gl, exec.probes, c); break;
    case "bakedAtlas":
      exec.bakedAtlas = uploadBakedArrayAtlas(gl, exec.bakedAtlas, c, BAKED_ATLAS_UNIT);
      break;
    case "lut": bindUploadedTexture(gl, exec.textures, c.id, LUT_UNIT); break;
    case "fresnelLut": bindUploadedTexture(gl, exec.textures, c.id, FRESNEL_LUT_UNIT); break;
    case "heightMap": bindUploadedTexture(gl, exec.textures, c.id, HEIGHT_UNIT); break;
    case "cloudShadow": bindCloudShadowTarget(gl, exec.getTarget(c.target), c.target); break;
    case "buildCausticMap":
      exec._lastCausticRevisionKey = `${c.revisionLo}:${c.revisionHi}`;
      break;
    case "bindCausticMap": {
      const unit = c.slot === 1 ? REFL_PROBES_UNIT : PROJECTOR_UNIT;
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, exec.causticMap ? exec.causticMap.tex : exec.neutral[0]);
      gl.activeTexture(gl.TEXTURE0);
      break;
    }
    case "pass": drawFullscreenPass(gl, passPrograms, exec.currentId, c.id); break;
  }
}

/** Replays `cmds` asynchronously, yielding across offscreen fences and heavy baked uploads. */
export async function runPacedCommands(exec, passPrograms, cmds, isCurrent) {
  const gl = exec.gl;
  let drawsSinceFlush = 0;
  for (const c of cmds) {
    const action = paceCommandAction(c, drawsSinceFlush, exec.bound !== null);
    if (action !== "none") {
      drawsSinceFlush = 0;
      if (await applyPaceAction(gl, action) && !isCurrent()) return false;
    }
    if (
      c.op === "program"
      && typeof exec.ensureProgramAsync === "function"
      && (!exec.programs || !exec.programs[c.id])
    ) {
      await exec.ensureProgramAsync(c.id);
      if (!isCurrent()) return false;
    }
    dispatchCommand(exec, passPrograms, c);
    if (c.op === "bakedAtlas") {
      await new Promise((r) => setTimeout(r, 0));
      if (!isCurrent()) return false;
    }
    if (c.op === "draw" || c.op === "instanced" || c.op === "instancedXform" || c.op === "pass") {
      drawsSinceFlush += 1;
    }
  }
  return true;
}
