// webgl2-programs.js — WebGL2 executor GL state initialization, per-frame
// state tracking reset, and eager/lazy shader program compilation helpers.

import { CommandBufferError } from "./command-decode.js";
import {
  BAKED_ATLAS_UNIT,
  CLOUD_DETAIL_UNIT,
  NEUTRAL,
  PROBE_UNIT,
  REFL_PROBES_UNIT,
  SKY_IBL_UNIT,
  bindOneProgramSamplers,
  bindProgramSamplers,
} from "./gl-bindings.js";
import { createTexture, setSurfaceDefaults, uploadCloudDetailTexture } from "./gl-ops.js";
import {
  checkShader,
  finishProgram,
  getOrStartShader,
  startProgram,
  uploadBakedArrayTexture,
  uploadProbeTexture,
} from "./gl-setup.js";

const EAGER_PROGRAMS = [4, 5, 6, 7, 8, 9, 14, 15];

/** Resets per-frame tracked GL bindings so redundant binds within a frame can be safely elided. */
export function resetGlFrameTracking(exec) {
  exec._activeGlProg = null;
  exec._boundMeshId = -1;
  exec._boundTex0 = null;
  exec._boundTex1 = null;
  exec._boundTex2 = null;
  exec._vpX = -1;
  exec._vpY = -1;
  exec._vpW = -1;
  exec._vpH = -1;
  exec._blendMode = -1;
  exec._depthTest = null;
  exec._depthWrite = true;
  exec._glCull = 0;
}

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
  resetGlFrameTracking(exec);
}

async function compileProgramsParallel(gl, programsSpec, sources, ids, shaders, programs, parallel, yieldTask) {
  const pending = [];
  for (const i of ids) {
    if (i < 0 || i >= programsSpec.length) continue;
    const [vs, fs] = programsSpec[i];
    const label = `${vs}+${fs}`;
    const vsShader = getOrStartShader(gl, shaders, gl.VERTEX_SHADER, vs, sources);
    const fsShader = getOrStartShader(gl, shaders, gl.FRAGMENT_SHADER, fs, sources);
    const prog = startProgram(gl, vsShader, fsShader);
    pending.push({ i, label, vsShader, fsShader, prog });
  }
  while (pending.some((p) => !gl.getProgramParameter(p.prog, parallel.COMPLETION_STATUS_KHR))) {
    await yieldTask(4);
  }
  for (const p of pending) {
    checkShader(gl, p.vsShader, p.label);
    checkShader(gl, p.fsShader, p.label);
    const entry = finishProgram(gl, p.prog, p.label);
    bindOneProgramSamplers(gl, entry.prog);
    programs[p.i] = entry;
  }
}

async function compileProgramsSequential(gl, programsSpec, sources, ids, shaders, programs, yieldTask) {
  for (const i of ids) {
    if (i < 0 || i >= programsSpec.length) continue;
    const [vs, fs] = programsSpec[i];
    const label = `${vs}+${fs}`;
    const vsShader = getOrStartShader(gl, shaders, gl.VERTEX_SHADER, vs, sources);
    const fsShader = getOrStartShader(gl, shaders, gl.FRAGMENT_SHADER, fs, sources);
    const prog = startProgram(gl, vsShader, fsShader);
    checkShader(gl, vsShader, label);
    checkShader(gl, fsShader, label);
    const entry = finishProgram(gl, prog, label);
    bindOneProgramSamplers(gl, entry.prog);
    programs[i] = entry;
    await yieldTask(0);
  }
}

/** Pre-compiles core PBR + HDR/GI (or caller-specified) programs, in parallel when supported. */
export async function compileEagerPrograms(gl, programsSpec, sources, programIds = EAGER_PROGRAMS) {
  const ids = Array.isArray(programIds) ? programIds : EAGER_PROGRAMS;
  const shaders = new Map();
  const programs = new Array(programsSpec.length).fill(null);
  if (ids.length === 0) return { programs, shaders };

  const yieldTask = (ms = 0) => new Promise((r) => setTimeout(r, ms));
  const parallel = gl.getExtension("KHR_parallel_shader_compile");
  if (parallel) {
    await compileProgramsParallel(gl, programsSpec, sources, ids, shaders, programs, parallel, yieldTask);
  } else {
    await compileProgramsSequential(gl, programsSpec, sources, ids, shaders, programs, yieldTask);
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
  exec._activeGlProg = entry.prog;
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
    exec._activeGlProg = entry.prog;
    exec.programs[id] = entry;
  }
  return entry;
}
