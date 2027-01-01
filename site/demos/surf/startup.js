// startup.js — pure startup configuration, shader/pipeline prewarm lists,
// and performance timing helpers for the 3D Coastal Surf demo.

/** All WGSL shader files used across the four surf presets (17 of 36 total). */
export const SURF_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl",
  "instanced_vert.wgsl",
  "fullscreen_vert.wgsl",
  "instanced.wgsl",
  "pbr.wgsl",
  "bloom_down.wgsl",
  "bloom_up.wgsl",
  "composite.wgsl",
  "air.wgsl",
  "air_apply.wgsl",
  "gtao.wgsl",
  "ssr.wgsl",
  "dof.wgsl",
  "motion_blur.wgsl",
  "glare.wgsl",
  "air_inject.wgsl",
  "air_integrate.wgsl",
]);

/** All GLSL shader files used across the four surf presets (17 of 40 total). */
export const SURF_GL_SHADERS = Object.freeze([
  "mesh.vert",
  "instanced.vert",
  "fullscreen.vert",
  "instanced.frag",
  "pbr.frag",
  "bloom_down.frag",
  "bloom_up.frag",
  "composite.frag",
  "air.frag",
  "air_apply.frag",
  "gtao.frag",
  "ssr.frag",
  "dof.frag",
  "motion_blur.frag",
  "glare.frag",
  "air_inject.frag",
  "air_integrate.frag",
]);

const INSTANCED_KEY = "3:rgba16float:4:1:0:1:1:0";
const MOTION_BLUR_KEY = "27:rgba16float:1:0:0:0:0:0";

function hasInitialInstances(state) {
  return state?.preset !== "spilling" || Boolean(state?.dye);
}

/** Returns the exact WebGPU pipeline keys needed for frame 0 of `state`. */
export function surfPrewarmKeys(fmt, state) {
  const screenFmt = fmt || "bgra8unorm";
  const keys = [
    "4:rgba16float:4:1:0:1:1:0",
    "14:rgba16float:1:0:0:0:0:0",
    "15:rgba16float:1:0:0:0:0:0",
    "33:rgba16float:1:0:0:0:0:0",
    "34:rgba16float:1:0:0:0:0:0",
    "10:rgba16float:1:0:0:0:0:0",
    "11:rgba16float:1:0:0:0:0:0",
    "26:rgba16float:1:0:0:0:0:0",
    "5:rgba16float:1:0:0:0:0:0",
    "6:rgba16float:1:0:0:0:0:0",
    "32:rgba16float:1:0:0:0:0:0",
    `7:${screenFmt}:1:1:0:0:0:0`,
  ];
  if (hasInitialInstances(state)) keys.push(INSTANCED_KEY);
  return keys;
}

/** Returns WebGPU pipeline keys to warm after frame 0 for orbit motion blur and preset switches. */
export function surfDeferredPrewarmKeys(state) {
  const keys = [MOTION_BLUR_KEY];
  if (!hasInitialInstances(state)) keys.push(INSTANCED_KEY);
  return keys;
}

/** Returns initial WebGL2 program IDs needed for frame 0 of `state`. */
export function surfInitialGlPrograms(state) {
  const ids = [4, 5, 6, 7, 10, 11, 14, 15, 26, 32, 33, 34];
  if (hasInitialInstances(state)) ids.push(3);
  return ids;
}

/** Returns deferred WebGL2 program IDs to warm after frame 0. */
export function surfDeferredGlPrograms(state) {
  const ids = [27];
  if (!hasInitialInstances(state)) ids.push(3);
  return ids;
}

/** Builds scoped `pickExecutor` options for the surf demo. */
export function surfExecutorOptions(state) {
  return {
    webglAttributes: { antialias: false, preserveDrawingBuffer: true },
    wgslShaderNames: SURF_WGSL_SHADERS,
    glShaderNames: SURF_GL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => surfPrewarmKeys(fmt, state),
    eagerPrograms: surfInitialGlPrograms(state),
  };
}

/** Creates a fault-tolerant boot phase timer backed by `performance.mark` / `performance.measure`. */
export function createBootTimer(perf = globalThis.performance) {
  const timings = {};
  return {
    timings,
    mark(name) {
      try {
        if (typeof perf?.mark === "function") perf.mark(name);
      } catch {}
    },
    measure(name, start, end) {
      try {
        if (typeof perf?.measure === "function") {
          const m = perf.measure(name, start, end);
          if (m && Number.isFinite(m.duration)) {
            timings[name] = Math.round(m.duration * 100) / 100;
          }
        }
      } catch {}
    },
  };
}

/**
 * Builds the initial surf scene and encodes frame 0 while async WebGPU pipeline
 * prewarming finishes, then presents frame 0 once pipelines are ready.
 */
export async function runInitialBoot({
  buildScene,
  prepareCurrentFrame,
  presentCurrentFrame,
  exec,
  finishReady,
  timer = null,
}) {
  timer?.mark("surf:scene-start");
  buildScene();
  const { words, readouts } = prepareCurrentFrame();
  timer?.mark("surf:scene-end");
  timer?.measure("surf:scene", "surf:scene-start", "surf:scene-end");

  if (typeof exec?.waitForPrewarm === "function") {
    timer?.mark("surf:prewarm-wait-start");
    await exec.waitForPrewarm();
    timer?.mark("surf:prewarm-wait-end");
    timer?.measure("surf:prewarm-wait", "surf:prewarm-wait-start", "surf:prewarm-wait-end");
  }

  timer?.mark("surf:first-frame-start");
  presentCurrentFrame(words, readouts);
  timer?.mark("surf:first-frame-end");
  timer?.measure("surf:first-frame", "surf:first-frame-start", "surf:first-frame-end");
  finishReady();
}

/** Quietly warms deferred pipelines/programs after frame 0 is on screen. */
export async function scheduleDeferredPrewarm(exec, state) {
  if (!exec) return false;
  if (exec.backend === "webgpu" && typeof exec.prewarmPipelines === "function") {
    const deferred = surfDeferredPrewarmKeys(state);
    if (deferred.length === 0) return false;
    await exec.prewarmPipelines(deferred);
    return true;
  }
  if (exec.backend === "webgl2" && typeof exec.ensureProgramAsync === "function") {
    const deferredIds = surfDeferredGlPrograms(state);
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
