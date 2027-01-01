// startup.js — scoped shader/pipeline prewarm configuration and boot helpers
// for the "Water that soaks in" moisture demo.

import { createBootTimer } from "../../js/boot-timer.js";
import { runDeferredPrewarm } from "../../js/deferred-prewarm.js";

export { createBootTimer };

/** All WGSL shader files used across the four moisture scenes (13 of 36 total). */
export const MOISTURE_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl",
  "fullscreen_vert.wgsl",
  "pbr.wgsl",
  "depth.wgsl",
  "bloom_down.wgsl",
  "bloom_up.wgsl",
  "composite.wgsl",
  "taa.wgsl",
  "gtao.wgsl",
  "ssr.wgsl",
  "dof.wgsl",
  "motion_blur.wgsl",
  "glare.wgsl",
]);

/** All GLSL shader files used across the four moisture scenes (13 of 40 total). */
export const MOISTURE_GL_SHADERS = Object.freeze([
  "mesh.vert",
  "fullscreen.vert",
  "pbr.frag",
  "depth.frag",
  "bloom_down.frag",
  "bloom_up.frag",
  "composite.frag",
  "taa.frag",
  "gtao.frag",
  "ssr.frag",
  "dof.frag",
  "motion_blur.frag",
  "glare.frag",
]);

const MOTION_BLUR_KEY = "27:rgba16float:1:0:0:0:0:0";

/** WebGL2 program IDs needed for frame 0 across all four moisture scenes. */
export const MOISTURE_INITIAL_GL_PROGRAMS = Object.freeze([
  4, 5, 6, 7, 8, 9, 14, 15, 26, 32,
]);

/** WebGL2 program IDs deferred until after frame 0 (motion blur activates on frame 1+ camera moves). */
export const MOISTURE_DEFERRED_GL_PROGRAMS = Object.freeze([27]);

/** Returns the exact WebGPU pipeline keys needed for frame 0 across all four moisture scenes. */
export function moisturePrewarmKeys(fmt) {
  const screenFmt = fmt || "bgra8unorm";
  return [
    "8:r32float:1:1:0:1:1:2",
    "4:rgba16float:4:1:0:1:1:0",
    "14:rgba16float:1:0:0:0:0:0",
    "15:rgba16float:1:0:0:0:0:0",
    "26:rgba16float:1:0:0:0:0:0",
    "9:rgba16float:1:0:0:0:0:0",
    "5:rgba16float:1:0:0:0:0:0",
    "6:rgba16float:1:0:0:0:0:0",
    "32:rgba16float:1:0:0:0:0:0",
    `7:${screenFmt}:1:1:0:0:0:0`,
  ];
}

/** Returns WebGPU pipeline keys to warm after frame 0 so camera motion never stalls. */
export function moistureDeferredPrewarmKeys() {
  return [MOTION_BLUR_KEY];
}

/** Builds scoped `pickExecutor` options for the moisture demo. */
export function moistureExecutorOptions() {
  return {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    wgslShaderNames: MOISTURE_WGSL_SHADERS,
    glShaderNames: MOISTURE_GL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => moisturePrewarmKeys(fmt),
    eagerPrograms: MOISTURE_INITIAL_GL_PROGRAMS,
  };
}

function measurePhase(timer, name, fn) {
  timer?.mark(`${name}-start`);
  const result = fn();
  timer?.mark(`${name}-end`);
  timer?.measure(name, `${name}-start`, `${name}-end`);
  return result;
}

/**
 * Builds the initial moisture scene, uploads meshes and textures, and encodes
 * frame 0 while async WebGPU pipeline prewarming finishes, then executes the
 * real first draw and only afterwards marks the page ready.
 */
export async function runInitialBoot({
  buildScene,
  uploadAssets,
  syncUi,
  encodeFirstFrame,
  executeFirstFrame,
  exec,
  markReady,
  timer = null,
}) {
  measurePhase(timer, "moisture:scene", buildScene);
  measurePhase(timer, "moisture:uploads", uploadAssets);
  syncUi();

  timer?.mark("moisture:firstDraw-start");
  const cmds = measurePhase(timer, "moisture:encode", encodeFirstFrame);

  if (typeof exec?.waitForPrewarm === "function") {
    timer?.mark("moisture:prewarm-wait-start");
    await exec.waitForPrewarm();
    timer?.mark("moisture:prewarm-wait-end");
    timer?.measure("moisture:prewarm-wait", "moisture:prewarm-wait-start", "moisture:prewarm-wait-end");
  }

  measurePhase(timer, "moisture:execute", () => executeFirstFrame(cmds));
  timer?.mark("moisture:firstDraw-end");
  timer?.measure("moisture:firstDraw", "moisture:firstDraw-start", "moisture:firstDraw-end");

  timer?.mark("moisture:ready");
  timer?.measure("moisture:boot-total", "moisture:boot-start", "moisture:ready");
  markReady();
}

/** Quietly warms deferred pipelines/programs (motion blur) after frame 0 is on screen. */
export function scheduleDeferredPrewarm(exec) {
  return runDeferredPrewarm(exec, moistureDeferredPrewarmKeys, MOISTURE_DEFERRED_GL_PROGRAMS);
}
