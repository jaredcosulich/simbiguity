// startup.js — scoped shader/pipeline prewarm configuration for the Avalanche demo.

/** All WGSL shader files used by the 3D alpine avalanche showcase (18 of 36 total). */
export const AVALANCHE_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl",
  "terrain_vert.wgsl",
  "fullscreen_vert.wgsl",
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

/** WebGL2 program IDs needed for the avalanche showcase's first frame. */
export const AVALANCHE_EAGER_GL_PROGRAMS = Object.freeze([
  4, 5, 6, 7, 8, 9, 10, 11, 14, 15, 21, 26, 32, 33, 34,
]);

/** Returns the exact WebGPU pipeline keys needed for frame 0 of the avalanche demo. */
export function avalanchePrewarmKeys(fmt) {
  const screenFmt = fmt || "bgra8unorm";
  return [
    "8:r32float:1:1:0:1:1:2",
    "4:rgba16float:4:1:0:1:1:0",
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

/** Builds the scoped `pickExecutor` options for the avalanche demo. */
export function avalancheExecutorOptions() {
  return {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    wgslShaderNames: AVALANCHE_WGSL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => avalanchePrewarmKeys(fmt),
    eagerPrograms: AVALANCHE_EAGER_GL_PROGRAMS,
  };
}
