// gpu-wildfire-sim.js — Parallel MTT anisotropic wildfire spread compute driver
// (`wildfire.wgsl`).

import { GPU_SIM_SHADERS, dispatchCount2d, gpuTextureUsage } from "./gpu-sim-buffers.js";

const STAGE_COMPUTE = () => globalThis.GPUShaderStage?.COMPUTE ?? 4;

/** Parallel MTT anisotropic wildfire spread compute driver (`wildfire.wgsl`). */
export class GpuWildfireSim {
  static async create(host, { width = 256, height = 256 } = {}) {
    const device = host.device;
    const mod = await host.loadModule(GPU_SIM_SHADERS.wildfire);
    const vis = STAGE_COMPUTE();
    const layout = device.createBindGroupLayout({
      label: "wf-g0",
      entries: [
        { binding: 0, visibility: vis, buffer: { type: "uniform" } },
        { binding: 1, visibility: vis, texture: { sampleType: "unfilterable-float" } },
        { binding: 2, visibility: vis, storageTexture: { access: "write-only", format: "rgba32float" } },
        { binding: 3, visibility: vis, texture: { sampleType: "unfilterable-float" } },
        { binding: 4, visibility: vis, texture: { sampleType: "unfilterable-float" } },
        { binding: 5, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
        { binding: 6, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      ],
    });
    const pipeLayout = device.createPipelineLayout({ bindGroupLayouts: [layout] });
    const mk = (ep) => device.createComputePipeline({ label: `wf-${ep}`, layout: pipeLayout, compute: { module: mod, entryPoint: ep } });
    return new GpuWildfireSim(host, width, height, layout, {
      relax: mk("relax_arrival"),
      renderTex: mk("render_wildfire_textures"),
    });
  }

  constructor(host, width, height, layout, pipelines) {
    this.host = host;
    this.device = host.device;
    this.width = width;
    this.height = height;
    this.pipelines = pipelines;

    const U = gpuTextureUsage();
    this.uniformBuf = host.createUniformBuffer(32, "wf-u");
    this.stateTex = host.createPingPongTexture(width, height, "rgba32float", "wf-state");
    this.spreadEnv = this.device.createTexture({
      label: "wf-spread-env",
      size: [width, height, 1],
      format: "rgba32float",
      usage: U.TEXTURE_BINDING | U.COPY_DST,
    });
    this.terrainEnv = this.device.createTexture({
      label: "wf-terrain-env",
      size: [width, height, 1],
      format: "rgba32float",
      usage: U.TEXTURE_BINDING | U.COPY_DST,
    });
    this.terrainAlbedoTex = host.createRenderStorageTexture(width, height, "wf-albedo");
    this.glowTex = host.createRenderStorageTexture(width, height, "wf-glow");

    const spreadView = this.spreadEnv.createView();
    const terrainView = this.terrainEnv.createView();
    this.bindGroups = [0, 1].map((idx) =>
      this.device.createBindGroup({
        layout,
        entries: [
          { binding: 0, resource: { buffer: this.uniformBuf } },
          { binding: 1, resource: this.stateTex.views[idx] },
          { binding: 2, resource: this.stateTex.views[1 - idx] },
          { binding: 3, resource: spreadView },
          { binding: 4, resource: terrainView },
          { binding: 5, resource: this.terrainAlbedoTex.view },
          { binding: 6, resource: this.glowTex.view },
        ],
      }),
    );

    this.uniformRaw = new ArrayBuffer(32);
    this.u32 = new Uint32Array(this.uniformRaw);
    this.f32 = new Float32Array(this.uniformRaw);
  }

  uploadEnvironment(spreadEnvF32, terrainEnvF32, initialStateF32) {
    const uploadTex = (tex, arr) => {
      const bytes = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
      this.device.queue.writeTexture(
        { texture: tex },
        bytes,
        { bytesPerRow: this.width * 16, rowsPerImage: this.height },
        [this.width, this.height, 1],
      );
    };
    uploadTex(this.spreadEnv, spreadEnvF32);
    uploadTex(this.terrainEnv, terrainEnvF32);
    if (initialStateF32) this.stateTex.upload(initialStateF32, 16);
  }

  step(iterations, { cellSizeM = 6.0, elapsedS = 0.0, minElevM = 0.0, maxElevM = 50.0, renderTextures = true } = {}) {
    this.u32[0] = this.width;
    this.u32[1] = this.height;
    this.u32[2] = 48;
    this.u32[3] = 0;
    this.f32[4] = cellSizeM;
    this.f32[5] = elapsedS;
    this.f32[6] = minElevM;
    this.f32[7] = maxElevM;
    this.device.queue.writeBuffer(this.uniformBuf, 0, this.uniformRaw);

    const [gx, gy] = dispatchCount2d(this.width, this.height);
    const enc = this.device.createCommandEncoder();
    for (let i = 0; i < iterations; i++) {
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, this.bindGroups[this.stateTex.index]);
      pass.setPipeline(this.pipelines.relax);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
      this.stateTex.swap();
    }
    if (renderTextures) {
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, this.bindGroups[this.stateTex.index]);
      pass.setPipeline(this.pipelines.renderTex);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
    }
    this.device.queue.submit([enc.finish()]);
  }

  bindToRenderer(exec, { terrainTexId = 0, glowTexId = 1 } = {}) {
    this.host.handOffTexture(exec, terrainTexId, this.terrainAlbedoTex, false);
    this.host.handOffTexture(exec, glowTexId, this.glowTex, false);
  }

  async readState() {
    return this.host.readRgba32fTexture(this.stateTex.currentTexture, this.width, this.height);
  }

  destroy() {
    this.uniformBuf?.destroy?.();
    this.stateTex?.destroy?.();
    this.spreadEnv?.destroy?.();
    this.terrainEnv?.destroy?.();
    this.terrainAlbedoTex?.texture?.destroy?.();
    this.glowTex?.texture?.destroy?.();
  }
}
