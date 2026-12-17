// gpu-shallow-water-sim.js — 2D well-balanced finite-volume HLL shallow-water
// compute driver (`shallow_water.wgsl`). Uses double-buffered `rgba32float`
// state textures `(h, hu, hv, bed)` and strictly conservative face fluxes.

import { GPU_SIM_SHADERS, dispatchCount2d } from "./gpu-sim-buffers.js";

const STAGE_COMPUTE = () => globalThis.GPUShaderStage?.COMPUTE ?? 4;

/** 2D well-balanced finite-volume HLL shallow-water compute driver (`shallow_water.wgsl`). */
export class GpuShallowWaterSim {
  static async create(host, { width = 512, height = 512 } = {}) {
    const device = host.device;
    const mod = await host.loadModule(GPU_SIM_SHADERS.shallowWater);
    const vis = STAGE_COMPUTE();
    const layout = device.createBindGroupLayout({
      label: "sw-g0",
      entries: [
        { binding: 0, visibility: vis, buffer: { type: "uniform" } },
        { binding: 1, visibility: vis, texture: { sampleType: "unfilterable-float" } },
        { binding: 2, visibility: vis, storageTexture: { access: "write-only", format: "rgba32float" } },
        { binding: 3, visibility: vis, buffer: { type: "storage" } },
        { binding: 4, visibility: vis, buffer: { type: "storage" } },
        { binding: 5, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      ],
    });
    const pipeLayout = device.createPipelineLayout({ bindGroupLayouts: [layout] });
    const mk = (ep) => device.createComputePipeline({ label: `sw-${ep}`, layout: pipeLayout, compute: { module: mod, entryPoint: ep } });
    return new GpuShallowWaterSim(host, width, height, layout, {
      fluxX: mk("compute_flux_x"),
      fluxY: mk("compute_flux_y"),
      update: mk("update_cells"),
      renderTex: mk("render_water_texture"),
    });
  }

  constructor(host, width, height, layout, pipelines) {
    this.host = host;
    this.device = host.device;
    this.width = width;
    this.height = height;
    this.pipelines = pipelines;

    this.uniformBuf = host.createUniformBuffer(48, "sw-u");
    this.stateTex = host.createPingPongTexture(width, height, "rgba32float", "sw-state");
    this.fluxX = host.createStorageBuffer((width + 1) * height * 16, "sw-flux-x");
    this.fluxY = host.createStorageBuffer(width * (height + 1) * 16, "sw-flux-y");
    this.colorTex = host.createRenderStorageTexture(width, height, "sw-color");

    this.bindGroups = [0, 1].map((idx) =>
      this.device.createBindGroup({
        layout,
        entries: [
          { binding: 0, resource: { buffer: this.uniformBuf } },
          { binding: 1, resource: this.stateTex.views[idx] },
          { binding: 2, resource: this.stateTex.views[1 - idx] },
          { binding: 3, resource: { buffer: this.fluxX } },
          { binding: 4, resource: { buffer: this.fluxY } },
          { binding: 5, resource: this.colorTex.view },
        ],
      }),
    );

    this.uniformRaw = new ArrayBuffer(48);
    this.u32 = new Uint32Array(this.uniformRaw);
    this.f32 = new Float32Array(this.uniformRaw);
  }

  /** Uploads initial `(h, hu, hv, bed)` `Float32Array` (length 4*W*H) to the active GPU state texture. */
  uploadState(rgba32f) {
    this.stateTex.upload(rgba32f, 16);
  }

  /** Runs `steps` conservative HLL shallow-water steps and updates the RGBA8 render texture on GPU. */
  step(steps, {
    dt = 0.015,
    dx = 1.0,
    manningN = 0.03,
    rainMs = 0.0,
    boundaryMode = 0,
    overlayMode = 0,
    inflowDepth = 0.0,
    inflowHu = 0.0,
    minBed = 0.0,
    maxBed = 10.0,
    renderTexture = true,
  } = {}) {
    this.u32[0] = this.width;
    this.u32[1] = this.height;
    this.u32[2] = boundaryMode;
    this.u32[3] = overlayMode;
    this.f32[4] = dt;
    this.f32[5] = dx;
    this.f32[6] = manningN;
    this.f32[7] = rainMs;
    this.f32[8] = inflowDepth;
    this.f32[9] = inflowHu;
    this.f32[10] = maxBed;
    this.f32[11] = minBed;
    this.device.queue.writeBuffer(this.uniformBuf, 0, this.uniformRaw);

    const [fxGx, fxGy] = dispatchCount2d(this.width + 1, this.height);
    const [fyGx, fyGy] = dispatchCount2d(this.width, this.height + 1);
    const [gx, gy] = dispatchCount2d(this.width, this.height);

    const enc = this.device.createCommandEncoder();
    for (let s = 0; s < steps; s++) {
      const bg = this.bindGroups[this.stateTex.index];
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, bg);
      pass.setPipeline(this.pipelines.fluxX);
      pass.dispatchWorkgroups(fxGx, fxGy);
      pass.setPipeline(this.pipelines.fluxY);
      pass.dispatchWorkgroups(fyGx, fyGy);
      pass.setPipeline(this.pipelines.update);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
      this.stateTex.swap();
    }
    if (renderTexture) {
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, this.bindGroups[this.stateTex.index]);
      pass.setPipeline(this.pipelines.renderTex);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
    }
    this.device.queue.submit([enc.finish()]);
  }

  /** Attaches the GPU water surface texture directly into `WebGPUExecutor`. */
  bindToRenderer(exec, texId = 1) {
    this.host.handOffTexture(exec, texId, this.colorTex, false);
  }

  async readState() {
    return this.host.readRgba32fTexture(this.stateTex.currentTexture, this.width, this.height);
  }

  destroy() {
    this.uniformBuf?.destroy?.();
    this.stateTex?.destroy?.();
    this.fluxX?.destroy?.();
    this.fluxY?.destroy?.();
    this.colorTex?.texture?.destroy?.();
  }
}
