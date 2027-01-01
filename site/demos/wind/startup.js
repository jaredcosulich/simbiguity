// startup.js — pure startup configuration, shader/pipeline prewarm lists,
// and performance timing helpers for the 3D Wind Field demo.

/** All WGSL shader files used across the four wind presets (21 of 36 total). */
export const WIND_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl",
  "fullscreen_vert.wgsl",
  "terrain_vert.wgsl",
  "instanced_xform_vert.wgsl",
  "grass_vert.wgsl",
  "unlit.wgsl",
  "pbr.wgsl",
  "grass.wgsl",
  "bloom_down.wgsl",
  "bloom_up.wgsl",
  "composite.wgsl",
  "taa.wgsl",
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

/** All GLSL shader files used across the four wind presets (21 of 40 total). */
export const WIND_GL_SHADERS = Object.freeze([
  "mesh.vert",
  "fullscreen.vert",
  "terrain.vert",
  "instanced_xform.vert",
  "grass.vert",
  "unlit.frag",
  "pbr.frag",
  "grass.frag",
  "bloom_down.frag",
  "bloom_up.frag",
  "composite.frag",
  "taa.frag",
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

const FOREST_INSTANCED_KEY = "22:rgba16float:4:1:0:1:1:0";
const MOTION_BLUR_KEY = "27:rgba16float:1:0:0:0:0:0";

/** Returns the exact WebGPU pipeline keys needed for frame 0 of `state`. */
export function windPrewarmKeys(fmt, state) {
  const screenFmt = fmt || "bgra8unorm";
  const keys = [
    "0:rgba16float:4:1:0:1:1:0",
    "21:rgba16float:4:1:0:1:1:0",
    "24:rgba16float:4:1:0:1:1:2",
    "14:rgba16float:1:0:0:0:0:0",
    "15:rgba16float:1:0:0:0:0:0",
    "33:rgba16float:1:0:0:0:0:0",
    "34:rgba16float:1:0:0:0:0:0",
    "10:rgba16float:1:0:0:0:0:0",
    "11:rgba16float:1:0:0:0:0:0",
    "5:rgba16float:1:0:0:0:0:0",
    "6:rgba16float:1:0:0:0:0:0",
    "32:rgba16float:1:0:0:0:0:0",
    "26:rgba16float:1:0:0:0:0:0",
    "9:rgba16float:1:0:0:0:0:0",
    `7:${screenFmt}:1:1:0:0:0:0`,
  ];
  if (state?.scene === "forest") keys.push(FOREST_INSTANCED_KEY);
  return keys;
}

/** Returns WebGPU pipeline keys to warm after frame 0 for forest switches and camera motion. */
export function windDeferredPrewarmKeys(state) {
  const keys = [MOTION_BLUR_KEY];
  if (state?.scene !== "forest") keys.push(FOREST_INSTANCED_KEY);
  return keys;
}

/** Returns initial WebGL2 program IDs needed for frame 0 of `state`. */
export function windInitialGlPrograms(state) {
  const ids = [0, 5, 6, 7, 9, 10, 11, 14, 15, 21, 24, 26, 32, 33, 34];
  if (state?.scene === "forest") ids.push(22);
  return ids;
}

/** Returns deferred WebGL2 program IDs to warm after frame 0. */
export function windDeferredGlPrograms(state) {
  const ids = [27];
  if (state?.scene !== "forest") ids.push(22);
  return ids;
}

/** Builds scoped `pickExecutor` options for the wind demo. */
export function windExecutorOptions(state) {
  return {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    wgslShaderNames: WIND_WGSL_SHADERS,
    glShaderNames: WIND_GL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => windPrewarmKeys(fmt, state),
    eagerPrograms: windInitialGlPrograms(state),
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
 * Builds the initial wind scene and encodes frame 0 while async WebGPU pipeline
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
  timer?.mark("wind:scene-start");
  buildScene();
  const { words, readouts } = prepareCurrentFrame();
  timer?.mark("wind:scene-end");
  timer?.measure("wind:scene", "wind:scene-start", "wind:scene-end");

  if (typeof exec?.waitForPrewarm === "function") {
    timer?.mark("wind:prewarm-wait-start");
    await exec.waitForPrewarm();
    timer?.mark("wind:prewarm-wait-end");
    timer?.measure("wind:prewarm-wait", "wind:prewarm-wait-start", "wind:prewarm-wait-end");
  }

  timer?.mark("wind:first-frame-start");
  presentCurrentFrame(words, readouts);
  timer?.mark("wind:first-frame-end");
  timer?.measure("wind:first-frame", "wind:first-frame-start", "wind:first-frame-end");
  finishReady();
}

/** Quietly warms deferred pipelines/programs after frame 0 is on screen. */
export async function scheduleDeferredPrewarm(exec, state) {
  if (!exec) return false;
  if (exec.backend === "webgpu" && typeof exec.prewarmPipelines === "function") {
    const deferred = windDeferredPrewarmKeys(state);
    if (deferred.length === 0) return false;
    await exec.prewarmPipelines(deferred);
    return true;
  }
  if (exec.backend === "webgl2" && typeof exec.ensureProgramAsync === "function") {
    const deferredIds = windDeferredGlPrograms(state);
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
