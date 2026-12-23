// gpu-sim-engines.js — Barrel re-exporting all five WebGPU grid simulation
// drivers (`ocean_fft`, `shallow_water`, `reaction_diffusion`, `wildfire`,
// `caustics`) and the 2D `GpuCanvasPresenter`.

export { GpuCanvasPresenter } from "./gpu-canvas-presenter.js";
export { GpuCausticsSim, packCausticsUniforms } from "./gpu-caustics-sim.js";
export {
  DEFAULT_CASCADE_SIZES,
  GpuOceanSim,
  createOceanPipelines,
  dispatchOceanGlobalFft,
  packOceanUniformData,
} from "./gpu-ocean-sim.js";
export { GpuReactionDiffusionSim } from "./gpu-reaction-diffusion-sim.js";
export { GpuShallowWaterSim } from "./gpu-shallow-water-sim.js";
export { GpuSmoke3dSim } from "./gpu-smoke3d-sim.js";
export { GpuWildfireSim } from "./gpu-wildfire-sim.js";
