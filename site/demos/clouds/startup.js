// startup.js — pure startup configuration, shader/pipeline prewarm lists,
// and performance timing helpers for the "Moist Air & Cumulus Clouds" demo.

/** All WGSL shader files used across the parcel and night-fog panels (19 of 36 total). */
export const CLOUDS_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl",
  "fullscreen_vert.wgsl",
  "pbr.wgsl",
  "bloom_down.wgsl",
  "bloom_up.wgsl",
  "composite.wgsl",
  "taa.wgsl",
  "air.wgsl",
  "air_apply.wgsl",
  "gtao.wgsl",
  "ssr.wgsl",
  "clouds.wgsl",
  "cloud_apply.wgsl",
  "cloud_shadow.wgsl",
  "dof.wgsl",
  "motion_blur.wgsl",
  "glare.wgsl",
  "air_inject.wgsl",
  "air_integrate.wgsl",
]);

/** All GLSL shader files used across the parcel and night-fog panels (19 of 40 total). */
export const CLOUDS_GL_SHADERS = Object.freeze([
  "mesh.vert",
  "fullscreen.vert",
  "pbr.frag",
  "bloom_down.frag",
  "bloom_up.frag",
  "composite.frag",
  "taa.frag",
  "air.frag",
  "air_apply.frag",
  "gtao.frag",
  "ssr.frag",
  "clouds.frag",
  "cloud_apply.frag",
  "cloud_shadow.frag",
  "dof.frag",
  "motion_blur.frag",
  "glare.frag",
  "air_inject.frag",
  "air_integrate.frag",
]);

const CLOUD_PASS_KEYS = Object.freeze([
  "20:rgba16float:1:0:0:0:0:0",
  "18:rgba16float:1:0:0:0:0:0",
  "19:rgba16float:1:0:0:0:0:0",
  "9:rgba16float:1:0:0:0:0:0",
]);

const AIR_FOG_KEYS = Object.freeze([
  "33:rgba16float:1:0:0:0:0:0",
  "34:rgba16float:1:0:0:0:0:0",
  "10:rgba16float:1:0:0:0:0:0",
  "11:rgba16float:1:0:0:0:0:0",
  "27:rgba16float:1:0:0:0:0:0",
]);

function usesCloudsFirst(state) {
  if (!state) return true;
  if (state.panel === "night") return (state.cloudCover ?? 0) >= 0.08;
  return state.preset !== "stable-isothermal" && state.preset !== "dry-afternoon";
}

function usesAirFirst(state) {
  if (!state) return false;
  if (state.panel === "night") return true;
  return state.preset === "stable-isothermal" || state.preset === "dry-afternoon";
}

/** Returns the exact WebGPU pipeline keys needed for frame 0 of `state`. */
export function cloudsPrewarmKeys(fmt, state) {
  const screenFmt = fmt || "bgra8unorm";
  const keys = [
    "4:rgba16float:4:1:0:1:1:0",
    "14:rgba16float:1:0:0:0:0:0",
    "15:rgba16float:1:0:0:0:0:0",
    "26:rgba16float:1:0:0:0:0:0",
    "5:rgba16float:1:0:0:0:0:0",
    "6:rgba16float:1:0:0:0:0:0",
    "32:rgba16float:1:0:0:0:0:0",
    `7:${screenFmt}:1:1:0:0:0:0`,
  ];
  if (usesCloudsFirst(state)) keys.push(...CLOUD_PASS_KEYS);
  if (usesAirFirst(state)) keys.push(...AIR_FOG_KEYS);
  return [...new Set(keys)];
}

/** Returns WebGPU pipeline keys to warm after frame 0 so switching panels never stalls. */
export function cloudsDeferredPrewarmKeys(state) {
  const keys = [];
  if (!usesCloudsFirst(state)) keys.push(...CLOUD_PASS_KEYS);
  if (!usesAirFirst(state)) keys.push(...AIR_FOG_KEYS);
  return [...new Set(keys)];
}

/** Returns initial WebGL2 program IDs needed for frame 0 of `state`. */
export function cloudsInitialGlPrograms(state) {
  const ids = [4, 5, 6, 7, 14, 15, 26, 32];
  if (usesCloudsFirst(state)) ids.push(9, 18, 19, 20);
  if (usesAirFirst(state)) ids.push(10, 11, 27, 33, 34);
  return [...new Set(ids)];
}

/** Returns deferred WebGL2 program IDs to warm after frame 0 for night-fog and clear presets. */
export function cloudsDeferredGlPrograms(state) {
  const ids = [];
  if (!usesCloudsFirst(state)) ids.push(9, 18, 19, 20);
  if (!usesAirFirst(state)) ids.push(10, 11, 27, 33, 34);
  return [...new Set(ids)];
}

/** Builds scoped `pickExecutor` options for the clouds demo. */
export function cloudsExecutorOptions(state) {
  return {
    webglAttributes: { antialias: false, preserveDrawingBuffer: true },
    wgslShaderNames: CLOUDS_WGSL_SHADERS,
    glShaderNames: CLOUDS_GL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => cloudsPrewarmKeys(fmt, state),
    eagerPrograms: cloudsInitialGlPrograms(state),
  };
}

/** Returns true when `state` already matches `CloudSceneView::new()`'s default cumulus setup. */
export function isDefaultCloudSceneState(state) {
  if (!state || state.panel !== "parcel") return false;
  const capAlt = state.capStrengthC > 0.05 ? Math.max(1800, state.capAltitudeM || 2600) : 0;
  return (
    state.surfaceTempC === 25.0 &&
    state.surfaceDewPointC === 15.0 &&
    state.envLapseKPerKm === 6.8 &&
    capAlt === 2600.0 &&
    state.capStrengthC === 3.5 &&
    state.tropopauseM === 11500.0
  );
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

/** Quietly warms the other panels' pipelines/programs after the first frame is on screen. */
export async function scheduleDeferredPrewarm(exec, state) {
  if (!exec) return false;
  if (exec.backend === "webgpu" && typeof exec.prewarmPipelines === "function") {
    const deferred = cloudsDeferredPrewarmKeys(state);
    if (deferred.length === 0) return false;
    await exec.prewarmPipelines(deferred);
    return true;
  }
  if (exec.backend === "webgl2" && typeof exec.ensureProgramAsync === "function") {
    const deferredIds = cloudsDeferredGlPrograms(state);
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
