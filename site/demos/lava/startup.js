// startup.js — scoped shader/pipeline prewarm configuration for the Lava demo.

/** All WGSL shader files used by the 3D volcanic lava showcase (18 of 36 total). */
export const LAVA_WGSL_SHADERS = Object.freeze([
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

/** WebGL2 program IDs needed for the lava showcase's first frame. */
export const LAVA_EAGER_GL_PROGRAMS = Object.freeze([
  4, 5, 6, 7, 8, 9, 10, 11, 14, 15, 21, 26, 32, 33, 34,
]);

/** Returns the exact WebGPU pipeline keys needed for frame 0 of the lava demo. */
export function lavaPrewarmKeys(fmt) {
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

/** Builds the scoped `pickExecutor` options for the lava demo. */
export function lavaExecutorOptions() {
  return {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    wgslShaderNames: LAVA_WGSL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => lavaPrewarmKeys(fmt),
    eagerPrograms: LAVA_EAGER_GL_PROGRAMS,
  };
}
