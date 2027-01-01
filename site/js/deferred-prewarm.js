// deferred-prewarm.js — shared post-ready WebGPU pipeline and WebGL2 program
// prewarming helper used by 3D demos after frame 0 is presented.

/**
 * Quietly warms deferred WebGPU pipeline keys or WebGL2 shader program IDs
 * after frame 0 is on screen. Accepts lazy thunks or arrays so only the active
 * backend's deferred list is evaluated.
 * @param {object | null | undefined} exec
 * @param {string[] | (() => string[])} webgpuKeys
 * @param {number[] | (() => number[])} glPrograms
 * @returns {Promise<boolean>}
 */
export async function runDeferredPrewarm(exec, webgpuKeys, glPrograms) {
  if (!exec) return false;
  if (exec.backend === "webgpu" && typeof exec.prewarmPipelines === "function") {
    const keys = typeof webgpuKeys === "function" ? webgpuKeys() : webgpuKeys;
    if (!Array.isArray(keys) || keys.length === 0) return false;
    await exec.prewarmPipelines(keys);
    return true;
  }
  if (exec.backend === "webgl2" && typeof exec.ensureProgramAsync === "function") {
    const ids = typeof glPrograms === "function" ? glPrograms() : glPrograms;
    if (!Array.isArray(ids) || ids.length === 0) return false;
    for (const id of ids) {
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
