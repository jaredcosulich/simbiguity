// gpu-caustics-sim.js — 2D wave heightfield + dispersive Snell-refraction
// spectral RGB caustics compute driver (`caustics.wgsl`).

import { GPU_SIM_SHADERS, dispatchCount2d } from "./gpu-sim-buffers.js";

const STAGE_COMPUTE = () => globalThis.GPUShaderStage?.COMPUTE ?? 4;

/** Packs the 192-byte uniform block for `caustics.wgsl` including Fresnel transmittance. */
export function packCausticsUniforms(u, f, width, height, opts = {}) {
  const sunAlt = ((opts.sunAltDeg ?? 75) * Math.PI) / 180;
  const sunAz = ((opts.sunAzDeg ?? 28) * Math.PI) / 180;
  const sunX = opts.sunDir ? opts.sunDir[0] : Math.cos(sunAlt) * Math.cos(sunAz);
  const sunY = opts.sunDir ? opts.sunDir[1] : Math.sin(sunAlt);
  const sunZ = opts.sunDir ? opts.sunDir[2] : Math.cos(sunAlt) * Math.sin(sunAz);
  const disp = opts.dispersion ?? 1.0;
  const nG = opts.nWater ?? 1.335;
  const nR = nG - 0.004 * disp;
  const nB = nG + 0.005 * disp;

  const cosI = Math.max(0.01, Math.min(1.0, sunY));
  const eta = 1.0 / nG;
  const sinT2 = eta * eta * (1 - cosI * cosI);
  const cosT = Math.sqrt(Math.max(0, 1 - sinT2));
  const rs = (cosI - nG * cosT) / (cosI + nG * cosT);
  const rp = (nG * cosI - cosT) / (nG * cosI + cosT);
  const flatIrradG = cosI * (1 - 0.5 * (rs * rs + rp * rp));

  const sources = opts.sources ?? [];
  u[0] = width;
  u[1] = height;
  u[2] = opts.basin === "creek" ? 1 : 0;
  u[3] = Math.min(sources.length, 6);
  f[4] = opts.cellSize ?? 0.015;
  f[5] = opts.depth ?? 1.0;
  f[6] = opts.waveK ?? 0.22;
  f[7] = opts.damping ?? 0.996;
  f[8] = sunX;
  f[9] = sunY;
  f[10] = sunZ;
  f[11] = opts.time ?? 0.0;
  f[12] = nR;
  f[13] = nG;
  f[14] = nB;
  f[15] = flatIrradG;
  const sunCol = opts.sunColor ?? [1.0, 0.97, 0.92];
  f[16] = sunCol[0];
  f[17] = sunCol[1];
  f[18] = sunCol[2];
  f[19] = opts.drop ? 1.0 : 0.0;
  const drop = opts.drop ?? [0, 0, 4, 0];
  f[20] = drop[0]; f[21] = drop[1]; f[22] = drop[2]; f[23] = drop[3];
  for (let s = 0; s < 6; s++) {
    const src = sources[s] ?? [0, 0, 0, 0];
    const base = 24 + s * 4;
    f[base] = src[0]; f[base + 1] = src[1]; f[base + 2] = src[2]; f[base + 3] = src[3];
  }
}

/** 2D wave heightfield + dispersive Snell-refraction spectral RGB caustics compute driver. */
export class GpuCausticsSim {
  static async create(host, { width = 512, height = 512 } = {}) {
    const device = host.device;
    const mod = await host.loadModule(GPU_SIM_SHADERS.caustics);
    const vis = STAGE_COMPUTE();
    const layout = device.createBindGroupLayout({
      label: "caustics-g0",
      entries: [
        { binding: 0, visibility: vis, buffer: { type: "uniform" } },
        { binding: 1, visibility: vis, texture: { sampleType: "unfilterable-float" } },
        { binding: 2, visibility: vis, storageTexture: { access: "write-only", format: "rgba32float" } },
        { binding: 3, visibility: vis, buffer: { type: "storage" } },
        { binding: 4, visibility: vis, buffer: { type: "storage" } },
        { binding: 5, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
        { binding: 6, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      ],
    });
    const pipeLayout = device.createPipelineLayout({ bindGroupLayouts: [layout] });
    const mk = (ep) => device.createComputePipeline({ label: `caustics-${ep}`, layout: pipeLayout, compute: { module: mod, entryPoint: ep } });
    return new GpuCausticsSim(host, width, height, layout, {
      stepWave: mk("step_wave"),
      clear: mk("clear_caustics"),
      splat: mk("splat_caustics"),
      resolve: mk("resolve_caustics_tex"),
    });
  }

  constructor(host, width, height, layout, pipelines) {
    this.host = host;
    this.device = host.device;
    this.width = width;
    this.height = height;
    this.pipelines = pipelines;

    this.uniformBuf = host.createUniformBuffer(192, "caustics-u");
    this.waveTex = host.createPingPongTexture(width, height, "rgba32float", "caustics-wave");
    this.accumBuf = host.createStorageBuffer(width * height * 3 * 4, "caustics-accum");
    this.irradBuf = host.createStorageBuffer(width * height * 16, "caustics-irrad");
    this.floorTex = host.createRenderStorageTexture(width, height, "caustics-floor");
    this.surfaceTex = host.createRenderStorageTexture(width, height, "caustics-surface");

    this.bindGroups = [0, 1].map((idx) =>
      this.device.createBindGroup({
        layout,
        entries: [
          { binding: 0, resource: { buffer: this.uniformBuf } },
          { binding: 1, resource: this.waveTex.views[idx] },
          { binding: 2, resource: this.waveTex.views[1 - idx] },
          { binding: 3, resource: { buffer: this.accumBuf } },
          { binding: 4, resource: { buffer: this.irradBuf } },
          { binding: 5, resource: this.floorTex.view },
          { binding: 6, resource: this.surfaceTex.view },
        ],
      }),
    );

    this.uniformRaw = new ArrayBuffer(192);
    this.u32 = new Uint32Array(this.uniformRaw);
    this.f32 = new Float32Array(this.uniformRaw);
  }

  uploadHeights(heightsF32, prevHeightsF32 = null) {
    const count = this.width * this.height;
    const rgba = new Float32Array(count * 4);
    for (let i = 0; i < count; i++) {
      rgba[i * 4] = heightsF32[i] ?? 0;
      rgba[i * 4 + 1] = prevHeightsF32 ? prevHeightsF32[i] ?? 0 : heightsF32[i] ?? 0;
      rgba[i * 4 + 2] = 1.0;
    }
    this.waveTex.upload(rgba, 16);
  }

  /** Optionally steps the 2D wave tank `waveSteps` times, then splats & resolves spectral RGB caustics. */
  stepAndEval(waveSteps, opts = {}) {
    const [gx, gy] = dispatchCount2d(this.width, this.height);
    const clearGroups = Math.max(1, Math.ceil((this.width * this.height * 3) / 256));
    packCausticsUniforms(this.u32, this.f32, this.width, this.height, opts);
    this.device.queue.writeBuffer(this.uniformBuf, 0, this.uniformRaw);

    const enc = this.device.createCommandEncoder();
    for (let s = 0; s < waveSteps; s++) {
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, this.bindGroups[this.waveTex.index]);
      pass.setPipeline(this.pipelines.stepWave);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
      this.waveTex.swap();
    }
    const pass = enc.beginComputePass();
    pass.setBindGroup(0, this.bindGroups[this.waveTex.index]);
    pass.setPipeline(this.pipelines.clear);
    pass.dispatchWorkgroups(clearGroups);
    pass.setPipeline(this.pipelines.splat);
    pass.dispatchWorkgroups(gx, gy);
    pass.setPipeline(this.pipelines.resolve);
    pass.dispatchWorkgroups(gx, gy);
    pass.end();
    this.device.queue.submit([enc.finish()]);
  }

  bindToRenderer(exec, { floorTexId = 0, surfaceTexId = 1 } = {}) {
    this.host.handOffTexture(exec, floorTexId, this.floorTex, false);
    this.host.handOffTexture(exec, surfaceTexId, this.surfaceTex, false);
  }

  async readIrradiance() {
    return this.host.readFloat32Buffer(this.irradBuf, this.width * this.height * 4);
  }

  destroy() {
    for (const r of [this.uniformBuf, this.waveTex, this.accumBuf, this.irradBuf]) r?.destroy?.();
    this.floorTex?.texture?.destroy?.();
    this.surfaceTex?.texture?.destroy?.();
  }
}
