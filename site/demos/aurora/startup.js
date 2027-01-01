// startup.js — scoped shader/pipeline prewarm configuration and overlapped
// first-frame boot helpers for the 3D Polar Aurora showcase.

/** Exact WGSL shader files used across all four aurora presets (9 of 36 total). */
export const AURORA_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl",
  "instanced_vert.wgsl",
  "fullscreen_vert.wgsl",
  "glow.wgsl",
  "instanced.wgsl",
  "pbr.wgsl",
  "bloom_down.wgsl",
  "bloom_up.wgsl",
  "composite.wgsl",
]);

/** Exact GLSL shader files used across all four aurora presets (9 of 40 total). */
export const AURORA_GL_SHADERS = Object.freeze([
  "mesh.vert",
  "instanced.vert",
  "fullscreen.vert",
  "glow.frag",
  "instanced.frag",
  "pbr.frag",
  "bloom_down.frag",
  "bloom_up.frag",
  "composite.frag",
]);

const FJORD_CURTAIN_ALPHA_KEY = "4:rgba16float:2:1:1:1:0:0";
const DIPOLE_GLOW_KEY = "2:rgba16float:2:1:2:1:0:0";

/** Returns the exact WebGPU pipeline keys needed for frame 0 of `state`. */
export function auroraPrewarmKeys(fmt, state) {
  const screenFmt = fmt || "bgra8unorm";
  const isDipole = state?.preset === "dipole";
  return [
    "4:rgba16float:2:1:0:1:1:0",
    isDipole ? DIPOLE_GLOW_KEY : FJORD_CURTAIN_ALPHA_KEY,
    "3:rgba16float:2:1:2:1:0:0",
    "5:rgba16float:1:0:0:0:0:0",
    "6:rgba16float:1:0:0:0:0:0",
    `7:${screenFmt}:1:1:0:0:0:0`,
  ];
}

/** Returns WebGPU pipeline keys to warm after frame 0 for preset switches. */
export function auroraDeferredPrewarmKeys(state) {
  return [state?.preset === "dipole" ? FJORD_CURTAIN_ALPHA_KEY : DIPOLE_GLOW_KEY];
}

/** Returns initial WebGL2 program IDs needed for frame 0 of `state`. */
export function auroraInitialGlPrograms(state) {
  return state?.preset === "dipole" ? [2, 3, 4, 5, 6, 7] : [3, 4, 5, 6, 7];
}

/** Returns deferred WebGL2 program IDs to warm after frame 0. */
export function auroraDeferredGlPrograms(state) {
  return state?.preset === "dipole" ? [] : [2];
}

/** Builds scoped `pickExecutor` options for the aurora demo. */
export function auroraExecutorOptions(state) {
  return {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    wgslShaderNames: AURORA_WGSL_SHADERS,
    glShaderNames: AURORA_GL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => auroraPrewarmKeys(fmt, state),
    eagerPrograms: auroraInitialGlPrograms(state),
  };
}

/** Quietly warms deferred pipelines/programs after frame 0 is on screen. */
export async function scheduleDeferredPrewarm(exec, state) {
  if (!exec) return false;
  if (exec.backend === "webgpu" && typeof exec.prewarmPipelines === "function") {
    const deferred = auroraDeferredPrewarmKeys(state);
    if (deferred.length === 0) return false;
    await exec.prewarmPipelines(deferred);
    return true;
  }
  if (exec.backend === "webgl2" && typeof exec.ensureProgramAsync === "function") {
    const deferredIds = auroraDeferredGlPrograms(state);
    if (deferredIds.length === 0) return false;
    for (const id of deferredIds) {
      if (exec.programs?.[id]) continue;
      try {
        await exec.ensureProgramAsync(id);
      } catch {
        return false;
      }
    }
    return true;
  }
  return false;
}
