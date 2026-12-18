// webgl2-dispatch.js — eager/lazy shader program compilation, command dispatch,
// and paced offscreen frame execution helpers for `WebGL2Executor`.

import { CommandBufferError } from "./command-decode.js";
import {
  BAKED_ATLAS_UNIT,
  CLOUD_DETAIL_UNIT,
  FRESNEL_LUT_UNIT,
  HEIGHT_UNIT,
  LUT_UNIT,
  NEUTRAL,
  PROBE_UNIT,
  PROJECTOR_UNIT,
  REFL_PROBES_UNIT,
  SKY_IBL_UNIT,
  attachCubeFace,
  attachShadowLayer,
  bindCloudDetailAtlas,
  bindCloudShadowTarget,
  bindGradingLutAtlas,
  bindGrassBendAtlas,
  bindLightLutAtlas,
  bindOneProgramSamplers,
  bindPassTexture,
  bindProgramSamplers,
  bindReflProbesAtlas,
  bindShadowTarget,
  bindSkyIblAtlas,
  bindTerrainAtlas,
  bindTexturesSlot,
  bindUploadedMesh,
  bindUploadedTexture,
  bindUploadedVolume,
  clearBoundTarget,
  drawFullscreenPass,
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
import { createTexture, drawInstanced, drawInstancedTransforms, setBlend, setCull, setDepth, setSurfaceDefaults, uploadCloudDetailTexture } from "./gl-ops.js";
import { checkShader, finishProgram, getOrStartShader, startProgram, uploadBakedArrayTexture, uploadProbeTexture } from "./gl-setup.js";
import { applyPaceAction, paceCommandAction } from "./gl-pace.js";

const EAGER_PROGRAMS = [4, 5, 6, 7, 8, 9, 14, 15];

/** Initialises placeholder textures, default GL state, and initial sampler bindings. */
export function initExecutorGlState(exec, gl, options) {
  gl.enable(gl.CULL_FACE);
  gl.cullFace(gl.BACK);
  setSurfaceDefaults(gl);
  exec.neutral = NEUTRAL.map((rgba, k) => createTexture(gl, 1, 1, new Uint8Array(rgba), k === 0));
  gl.activeTexture(gl.TEXTURE0 + PROBE_UNIT);
  exec.probes = { tex: uploadProbeTexture(gl, 1, 1, new Float32Array(4)), width: 1, height: 1 };
  const zero4 = new Float32Array(4);
  gl.activeTexture(gl.TEXTURE0 + BAKED_ATLAS_UNIT);
  exec.bakedAtlas = { tex: uploadBakedArrayTexture(gl, 1, 1, 1, zero4), width: 1, height: 1, layers: 1 };
  gl.activeTexture(gl.TEXTURE0 + CLOUD_DETAIL_UNIT);
  exec.cloudDetail = { tex: uploadCloudDetailTexture(gl, 1, new Uint32Array([0x80808080])), size: 1 };
  gl.activeTexture(gl.TEXTURE0 + SKY_IBL_UNIT);
  exec.skyIbl = { tex: uploadProbeTexture(gl, 1, 1, zero4), width: 1, height: 1 };
  gl.activeTexture(gl.TEXTURE0 + REFL_PROBES_UNIT);
  exec.reflProbes = { tex: uploadProbeTexture(gl, 1, 1, zero4), width: 1, height: 1 };
  gl.activeTexture(gl.TEXTURE0);
  if (!options.samplersBound) bindProgramSamplers(gl, exec.programs);
}

/** Pre-compiles core PBR + HDR/GI programs one per event-loop turn. */
export async function compileEagerPrograms(gl, programsSpec, sources) {
  const yieldTask = (ms = 0) => new Promise((r) => setTimeout(r, ms));
  const parallel = gl.getExtension("KHR_parallel_shader_compile");
  const shaders = new Map();
  const programs = new Array(programsSpec.length).fill(null);
  for (const i of EAGER_PROGRAMS) {
    const [vs, fs] = programsSpec[i];
    const label = `${vs}+${fs}`;
    const vsShader = getOrStartShader(gl, shaders, gl.VERTEX_SHADER, vs, sources);
    const fsShader = getOrStartShader(gl, shaders, gl.FRAGMENT_SHADER, fs, sources);
    const prog = startProgram(gl, vsShader, fsShader);
    if (parallel) {
      while (!gl.getProgramParameter(prog, parallel.COMPLETION_STATUS_KHR)) {
        await yieldTask(16);
      }
    }
    checkShader(gl, vsShader, label);
    checkShader(gl, fsShader, label);
    const entry = finishProgram(gl, prog, label);
    bindOneProgramSamplers(gl, entry.prog);
    programs[i] = entry;
    await yieldTask(0);
  }
  gl.useProgram(null);
  return { programs, shaders };
}

/** Compiles and links lazy program `id` asynchronously, yielding during parallel compile. */
export async function compileProgramAsync(exec, programsSpec, id) {
  if (id < 0 || id >= programsSpec.length) {
    throw new CommandBufferError(`unknown program ${id}`);
  }
  if (exec.programs[id]) return exec.programs[id];
  const yieldTask = (ms = 0) => new Promise((r) => setTimeout(r, ms));
  const [vs, fs] = programsSpec[id];
  const label = `${vs}+${fs}`;
  const gl = exec.gl;
  const parallel = typeof gl.getExtension === "function"
    ? gl.getExtension("KHR_parallel_shader_compile")
    : null;
  const vsShader = getOrStartShader(gl, exec.shaders, gl.VERTEX_SHADER, vs, exec.sources);
  const fsShader = getOrStartShader(gl, exec.shaders, gl.FRAGMENT_SHADER, fs, exec.sources);
  const prog = startProgram(gl, vsShader, fsShader);
  if (parallel) {
    while (!gl.getProgramParameter(prog, parallel.COMPLETION_STATUS_KHR)) {
      await yieldTask(16);
    }
  }
  checkShader(gl, vsShader, label);
  checkShader(gl, fsShader, label);
  const entry = finishProgram(gl, prog, label);
  bindOneProgramSamplers(gl, entry.prog);
  exec.programs[id] = entry;
  await yieldTask(0);
  return entry;
}

/** Looks up or lazily compiles and links program `id`. */
export function getOrCompileProgram(exec, programsSpec, id) {
  if (id < 0 || id >= programsSpec.length) {
    throw new CommandBufferError(`unknown program ${id}`);
  }
  let entry = exec.programs[id];
  if (!entry) {
    const [vs, fs] = programsSpec[id];
    const label = `${vs}+${fs}`;
    const gl = exec.gl;
    const vsShader = checkShader(
      gl,
      getOrStartShader(gl, exec.shaders, gl.VERTEX_SHADER, vs, exec.sources),
      label,
    );
    const fsShader = checkShader(
      gl,
      getOrStartShader(gl, exec.shaders, gl.FRAGMENT_SHADER, fs, exec.sources),
      label,
    );
    const prog = startProgram(gl, vsShader, fsShader);
    entry = finishProgram(gl, prog, label);
    bindOneProgramSamplers(gl, entry.prog);
    exec.programs[id] = entry;
  }
  return entry;
}

const ZERO_VEC4 = new Float32Array(4);

/** Replays one decoded command `c` against `exec` and its WebGL2 context. */
export function dispatchCommand(exec, passPrograms, c) {
  const gl = exec.gl;
  switch (c.op) {
    case "clear": clearBoundTarget(gl, exec.bound, c.rgba); break;
    case "viewport": gl.viewport(0, 0, c.width, c.height); break;
    case "viewportRect": gl.viewport(c.x, c.y, c.width, c.height); break;
    case "program":
      exec.current = exec.getProgram(c.id);
      exec.currentId = c.id;
      gl.useProgram(exec.current.prog);
      for (let ws = 116; ws <= 119; ws++) {
        const wLoc = exec.current.loc[ws];
        if (wLoc) gl.uniform4fv(wLoc, ZERO_VEC4);
      }
      if (c.id === 7 && exec.gradingLut) bindGradingLutAtlas(gl, exec.gradingLut);
      if (c.id === 21 && exec.terrain) bindTerrainAtlas(gl, exec.terrain);
      if (c.id === 24 && exec.grassBend) bindGrassBendAtlas(gl, exec.grassBend);
      if (c.id === 15 && exec.skyIbl) bindSkyIblAtlas(gl, exec.skyIbl);
      if (c.id === 18 && exec.cloudDetail) bindCloudDetailAtlas(gl, exec.cloudDetail);
      if (c.id === 15 && exec.reflProbes) bindReflProbesAtlas(gl, exec.reflProbes);
      if ((c.id === 23 || c.id === 24) && exec.skyIbl) bindSkyIblAtlas(gl, exec.skyIbl);
      if ((c.id === 23 || c.id === 24) && exec.reflProbes) bindReflProbesAtlas(gl, exec.reflProbes);
      if ((c.id === 4 || c.id === 21 || c.id === 22 || c.id === 23 || c.id === 24 || c.id === 25) && exec.lightLut) {
        bindLightLutAtlas(gl, exec.lightLut);
      }
      break;
    case "mat4": gl.uniformMatrix4fv(exec.uniformLoc(c.slot), false, c.value); break;
    case "vec4": gl.uniform4fv(exec.uniformLoc(c.slot), c.value); break;
    case "f32": gl.uniform1f(exec.uniformLoc(c.slot), c.value); break;
    case "lights": setLightsUniform(gl, exec.current, c.count, c.value); break;
    case "mesh": bindUploadedMesh(gl, exec.meshes, c.id); break;
    case "updateMesh": updateUploadedMesh(gl, exec.meshes, c.id, c.vertices); break;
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
