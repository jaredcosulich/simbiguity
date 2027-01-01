// startup.js — pure startup configuration, shader/pipeline prewarm lists,
// and performance timing helpers for the 3D Dunes & Snow Drifts demo.

/** All WGSL shader files used across the four dunes presets (19 of 36 total). */
export const DUNES_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl",
  "fullscreen_vert.wgsl",
  "terrain_vert.wgsl",
  "unlit.wgsl",
  "pbr.wgsl",
  "depth.wgsl",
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

const FENCE_PBR_KEY = "4:rgba16float:4:1:0:1:1:0";
const FENCE_SHADOW_KEY = "8:r32float:1:1:0:1:1:2";
const MOTION_BLUR_KEY = "27:rgba16float:1:0:0:0:0:0";

/** Returns the exact WebGPU pipeline keys needed for frame 0 of `state`. */
export function dunesPrewarmKeys(fmt, state) {
  const screenFmt = fmt || "bgra8unorm";
  const keys = [
    "0:rgba16float:4:1:0:1:1:0",
    "21:rgba16float:4:1:0:1:1:0",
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
  if (state?.scene === "snowfence") {
    keys.push(FENCE_PBR_KEY, FENCE_SHADOW_KEY);
  }
  return keys;
}

/** Returns WebGPU pipeline keys to warm after frame 0 for snowfence switches and camera motion. */
export function dunesDeferredPrewarmKeys(state) {
  const keys = [MOTION_BLUR_KEY];
  if (state?.scene !== "snowfence") {
    keys.push(FENCE_PBR_KEY, FENCE_SHADOW_KEY);
  }
  return keys;
}

/** Returns initial WebGL2 program IDs needed for frame 0 of `state`. */
export function dunesInitialGlPrograms(state) {
  const ids = [0, 5, 6, 7, 9, 10, 11, 14, 15, 21, 26, 32, 33, 34];
  if (state?.scene === "snowfence") {
    ids.push(4, 8);
  }
  return ids;
}

/** Returns deferred WebGL2 program IDs to warm after frame 0. */
export function dunesDeferredGlPrograms(state) {
  const ids = [27];
  if (state?.scene !== "snowfence") {
    ids.push(4, 8);
  }
  return ids;
}

/** Builds scoped `pickExecutor` options for the dunes demo. */
export function dunesExecutorOptions(state) {
  return {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    wgslShaderNames: DUNES_WGSL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => dunesPrewarmKeys(fmt, state),
    eagerPrograms: dunesInitialGlPrograms(state),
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
 * Builds the initial dunes scene and encodes frame 0 while async WebGPU
 * pipeline prewarming finishes, then presents frame 0 once pipelines are ready.
 */
export async function runInitialBoot({
  buildScene,
  prepareCurrentFrame,
  presentCurrentFrame,
  exec,
  finishReady,
  timer = null,
}) {
  timer?.mark("dunes:scene-start");
  buildScene();
  const { words, readouts } = prepareCurrentFrame();
  timer?.mark("dunes:scene-end");
  timer?.measure("dunes:scene", "dunes:scene-start", "dunes:scene-end");

  if (typeof exec?.waitForPrewarm === "function") {
    timer?.mark("dunes:prewarm-wait-start");
    await exec.waitForPrewarm();
    timer?.mark("dunes:prewarm-wait-end");
    timer?.measure("dunes:prewarm-wait", "dunes:prewarm-wait-start", "dunes:prewarm-wait-end");
  }

  timer?.mark("dunes:first-frame-start");
  presentCurrentFrame(words, readouts);
  timer?.mark("dunes:first-frame-end");
  timer?.measure("dunes:first-frame", "dunes:first-frame-start", "dunes:first-frame-end");
  finishReady();
}

/** Quietly warms deferred pipelines/programs after frame 0 is on screen. */
export async function scheduleDeferredPrewarm(exec, state) {
  if (!exec) return false;
  if (exec.backend === "webgpu" && typeof exec.prewarmPipelines === "function") {
    const deferred = dunesDeferredPrewarmKeys(state);
    if (deferred.length === 0) return false;
    await exec.prewarmPipelines(deferred);
    return true;
  }
  if (exec.backend === "webgl2" && typeof exec.ensureProgramAsync === "function") {
    const deferredIds = dunesDeferredGlPrograms(state);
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
