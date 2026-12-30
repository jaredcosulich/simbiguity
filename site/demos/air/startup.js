// startup.js — pure startup configuration, shader/pipeline prewarm lists,
// and performance timing helpers for the "light in the air" demo.

/** All WGSL shader files used across the three air rooms (20 of 36 total). */
export const AIR_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl",
  "fullscreen_vert.wgsl",
  "instanced_vert.wgsl",
  "pbr.wgsl",
  "depth.wgsl",
  "bloom_down.wgsl",
  "bloom_up.wgsl",
  "composite.wgsl",
  "taa.wgsl",
  "air.wgsl",
  "air_apply.wgsl",
  "motes.wgsl",
  "gtao.wgsl",
  "ssr.wgsl",
  "sss.wgsl",
  "dof.wgsl",
  "motion_blur.wgsl",
  "glare.wgsl",
  "air_inject.wgsl",
  "air_integrate.wgsl",
]);

/** Returns the exact WebGPU pipeline keys needed for frame 0 of `state`. */
export function airPrewarmKeys(fmt, state) {
  const s = state ?? { room: "sunbeam", air: true };
  const screenFmt = fmt || "bgra8unorm";
  const keys = [
    "8:r32float:1:1:0:1:1:2",
    "4:rgba16float:4:1:0:1:1:0",
    "5:rgba16float:1:0:0:0:0:0",
    "6:rgba16float:1:0:0:0:0:0",
    "32:rgba16float:1:0:0:0:0:0",
    "26:rgba16float:1:0:0:0:0:0",
    "9:rgba16float:1:0:0:0:0:0",
    `7:${screenFmt}:1:1:0:0:0:0`,
  ];
  if (s.room === "sunbeam") {
    keys.push("8:rgba16float:2:1:0:1:1:1", "17:rgba16float:1:0:0:0:0:0");
    if (s.air) keys.push("12:rgba16float:4:1:2:1:0:0");
  } else {
    keys.push("14:rgba16float:1:0:0:0:0:0", "15:rgba16float:1:0:0:0:0:0");
  }
  if (s.air) {
    keys.push(
      "33:rgba16float:1:0:0:0:0:0",
      "34:rgba16float:1:0:0:0:0:0",
      "10:rgba16float:1:0:0:0:0:0",
      "11:rgba16float:1:0:0:0:0:0",
    );
  }
  return keys;
}

/** Returns WebGPU pipeline keys to warm after frame 0 for room switches, air toggles, and frame 1+. */
export function airDeferredPrewarmKeys(state) {
  const s = state ?? { room: "sunbeam", air: true };
  const keys = ["27:rgba16float:1:0:0:0:0:0"];
  if (s.room === "sunbeam") {
    keys.push("14:rgba16float:1:0:0:0:0:0", "15:rgba16float:1:0:0:0:0:0");
  } else {
    keys.push(
      "8:rgba16float:2:1:0:1:1:1",
      "17:rgba16float:1:0:0:0:0:0",
      "12:rgba16float:4:1:2:1:0:0",
    );
  }
  if (!s.air) {
    keys.push(
      "12:rgba16float:4:1:2:1:0:0",
      "33:rgba16float:1:0:0:0:0:0",
      "34:rgba16float:1:0:0:0:0:0",
      "10:rgba16float:1:0:0:0:0:0",
      "11:rgba16float:1:0:0:0:0:0",
    );
  }
  return [...new Set(keys)];
}

/** Returns initial WebGL2 program IDs needed for frame 0 (empty under `#nofloat`). */
export function airInitialGlPrograms(state) {
  const s = state ?? { room: "sunbeam", air: true, noFloat: false };
  if (s.noFloat) return [];
  const ids = [4, 5, 6, 7, 8, 9, 26, 32];
  if (s.room === "sunbeam") {
    ids.push(17);
    if (s.air) ids.push(12);
  } else {
    ids.push(14, 15);
  }
  if (s.air) ids.push(10, 11, 33, 34);
  return ids;
}

/** Returns deferred WebGL2 program IDs to warm after frame 0 (empty under `#nofloat`). */
export function airDeferredGlPrograms(state) {
  const s = state ?? { room: "sunbeam", air: true, noFloat: false };
  if (s.noFloat) return [];
  const ids = [27, ...(s.room === "sunbeam" ? [14, 15] : [12, 17])];
  if (!s.air) ids.push(10, 11, 12, 33, 34);
  return [...new Set(ids)];
}

/** Builds the scoped `pickExecutor` options for `state`. */
export function airExecutorOptions(state) {
  const s = state ?? { room: "sunbeam", air: true, noFloat: false };
  return {
    webglAttributes: { antialias: false, preserveDrawingBuffer: true },
    wgslShaderNames: AIR_WGSL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => airPrewarmKeys(fmt, s),
    eagerPrograms: airInitialGlPrograms(s),
    ...(s.noFloat ? { floatTargets: false, glShaderNames: [] } : {}),
  };
}

/** Creates a boot phase timer backed by `perf.mark` / `perf.measure` (fault-tolerant). */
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

/** Quietly warms unshown rooms' pipelines/programs after the first frame is on screen. */
export async function scheduleDeferredPrewarm(exec, state) {
  if (!exec) return false;
  if (exec.backend === "webgpu" && typeof exec.prewarmPipelines === "function") {
    const deferred = airDeferredPrewarmKeys(state);
    if (deferred.length === 0) return false;
    await exec.prewarmPipelines(deferred);
    return true;
  }
  if (exec.backend === "webgl2" && typeof exec.ensureProgramAsync === "function") {
    const deferredIds = airDeferredGlPrograms(state);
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
