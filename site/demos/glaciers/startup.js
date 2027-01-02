// startup.js — scoped shader/pipeline prewarm configuration for the Glaciers demo.

/** All WGSL shader files used by the 3D alpine glaciers showcase (16 of 36 total). */
export const GLACIERS_WGSL_SHADERS = Object.freeze([
  "terrain_vert.wgsl",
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
  "dof.wgsl",
  "motion_blur.wgsl",
  "glare.wgsl",
  "air_inject.wgsl",
  "air_integrate.wgsl",
]);

/** WebGL2 program IDs needed for the glaciers showcase's first frame (13 of 35 total). */
export const GLACIERS_EAGER_GL_PROGRAMS = Object.freeze([
  5, 6, 7, 9, 10, 11, 14, 15, 21, 26, 32, 33, 34,
]);

/** Returns the exact WebGPU pipeline keys needed for frame 0 of the glaciers demo. */
export function glaciersPrewarmKeys(fmt) {
  const screenFmt = fmt || "bgra8unorm";
  return [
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
}

/**
 * Builds the scoped `pickExecutor` options for the glaciers demo.
 *
 * WebGL2 `glShaderNames` scoping is omitted (matching `site/demos/air/startup.js`)
 * so `simbiguity-early` shader preloads stay within <= 1% byte parity on cold load,
 * while `eagerPrograms` skips compiling/linking the 22 unused WebGL2 programs.
 */
export function glaciersExecutorOptions() {
  return {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    wgslShaderNames: GLACIERS_WGSL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => glaciersPrewarmKeys(fmt),
    eagerPrograms: GLACIERS_EAGER_GL_PROGRAMS,
  };
}
