// gpu-reaction-diffusion-sim.js — Reaction-diffusion compute driver
// (`reaction_diffusion.wgsl`) for Gray-Scott, Schnakenberg, and Gierer-Meinhardt
// morphogenesis patterns.

import { GPU_SIM_SHADERS, dispatchCount2d } from "./gpu-sim-buffers.js";

const STAGE_COMPUTE = () => globalThis.GPUShaderStage?.COMPUTE ?? 4;

/** Reaction-diffusion compute driver (`reaction_diffusion.wgsl`). */
export class GpuReactionDiffusionSim {
  static async create(host, { width = 512, height = 512 } = {}) {
    const device = host.device;
    const mod = await host.loadModule(GPU_SIM_SHADERS.reactionDiffusion);
    const vis = STAGE_COMPUTE();
    const layout = device.createBindGroupLayout({
      label: "rd-g0",
      entries: [
        { binding: 0, visibility: vis, buffer: { type: "uniform" } },
        { binding: 1, visibility: vis, texture: { sampleType: "unfilterable-float" } },
        { binding: 2, visibility: vis, storageTexture: { access: "write-only", format: "rgba32float" } },
        { binding: 3, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      ],
    });
    const pipeLayout = device.createPipelineLayout({ bindGroupLayouts: [layout] });
    const mk = (ep) => device.createComputePipeline({ label: `rd-${ep}`, layout: pipeLayout, compute: { module: mod, entryPoint: ep } });
    return new GpuReactionDiffusionSim(host, width, height, layout, {
      step: mk("step_rd"),
      paint: mk("paint_spot"),
      renderCoat: mk("render_coat"),
    });
  }

  constructor(host, width, height, layout, pipelines) {
    this.host = host;
    this.device = host.device;
    this.width = width;
    this.height = height;
    this.pipelines = pipelines;

    this.uniformBuf = host.createUniformBuffer(112, "rd-u");
    this.stateTex = host.createPingPongTexture(width, height, "rgba32float", "rd-state");
    this.coatTex = host.createRenderStorageTexture(width, height, "rd-coat");
    this.bindGroups = [0, 1].map((idx) =>
      this.device.createBindGroup({
        layout,
        entries: [
          { binding: 0, resource: { buffer: this.uniformBuf } },
          { binding: 1, resource: this.stateTex.views[idx] },
          { binding: 2, resource: this.stateTex.views[1 - idx] },
          { binding: 3, resource: this.coatTex.view },
        ],
      }),
    );

    this.uniformRaw = new ArrayBuffer(112);
    this.u32 = new Uint32Array(this.uniformRaw);
    this.f32 = new Float32Array(this.uniformRaw);
  }

  uploadState(rgba32f) {
    this.stateTex.upload(rgba32f, 16);
  }

  #writeUniforms(opts) {
    const u = this.u32;
    const f = this.f32;
    u[0] = this.width;
    u[1] = this.height;
    u[2] = opts.modelKind ?? 0;
    u[3] = opts.boundaryX ?? 0;
    f[4] = opts.dt ?? 1.0;
    f[5] = opts.invDx2 ?? 1.0;
    f[6] = opts.invDy2 ?? 1.0;
    f[7] = opts.dilution ?? 0.0;
    f[8] = opts.dU ?? 0.16;
    f[9] = opts.dV ?? 0.08;
    f[10] = opts.param0 ?? 0.028;
    f[11] = opts.param1 ?? 0.062;
    f[12] = opts.param2 ?? 1.0;
    f[13] = opts.param3 ?? 0.0;
    f[14] = opts.param4 ?? 1.0;
    f[15] = opts.paintRadius ?? 0.06;
    f[16] = opts.paintU ?? 0.5;
    f[17] = opts.paintV ?? 0.5;
    f[18] = opts.paintValU ?? 0.5;
    f[19] = opts.paintValV ?? 0.25;
    const lo = opts.paletteLo ?? [0.89, 0.77, 0.54, 0.08];
    const hi = opts.paletteHi ?? [0.16, 0.11, 0.07, 0.36];
    f[20] = lo[0]; f[21] = lo[1]; f[22] = lo[2]; f[23] = lo[3];
    f[24] = hi[0]; f[25] = hi[1]; f[26] = hi[2]; f[27] = hi[3];
    this.device.queue.writeBuffer(this.uniformBuf, 0, this.uniformRaw);
  }

  step(steps, opts = {}) {
    this.#writeUniforms(opts);
    const [gx, gy] = dispatchCount2d(this.width, this.height);
    const enc = this.device.createCommandEncoder();
    for (let s = 0; s < steps; s++) {
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, this.bindGroups[this.stateTex.index]);
      pass.setPipeline(this.pipelines.step);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
      this.stateTex.swap();
    }
    if (opts.renderCoat !== false) {
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, this.bindGroups[this.stateTex.index]);
      pass.setPipeline(this.pipelines.renderCoat);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
    }
    this.device.queue.submit([enc.finish()]);
  }

  paintSpot(opts) {
    this.#writeUniforms(opts);
    const [gx, gy] = dispatchCount2d(this.width, this.height);
    const enc = this.device.createCommandEncoder();
    const pass = enc.beginComputePass();
    pass.setBindGroup(0, this.bindGroups[this.stateTex.index]);
    pass.setPipeline(this.pipelines.paint);
    pass.dispatchWorkgroups(gx, gy);
    pass.end();
    this.stateTex.swap();
    const rpass = enc.beginComputePass();
    rpass.setBindGroup(0, this.bindGroups[this.stateTex.index]);
    rpass.setPipeline(this.pipelines.renderCoat);
    rpass.dispatchWorkgroups(gx, gy);
    rpass.end();
    this.device.queue.submit([enc.finish()]);
  }

  async readState() {
    return this.host.readRgba32fTexture(this.stateTex.currentTexture, this.width, this.height);
  }

  destroy() {
    this.uniformBuf?.destroy?.();
    this.stateTex?.destroy?.();
    this.coatTex?.texture?.destroy?.();
  }
}
