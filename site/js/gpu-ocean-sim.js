// gpu-ocean-sim.js — Tessendorf spectral ocean compute driver (`ocean_fft.wgsl`).
// Supports single-patch parity mode (`cascades = 1`, uploading exact Rust `h0`
// and `disp_meta`) and live 3-cascade mode (`cascades = 3`, generating 512² or
// 1024² atlases directly on the GPU for zero-readback hand-off to `WebGPUExecutor`).

import { GPU_SIM_SHADERS, dispatchCount2d } from "./gpu-sim-buffers.js";

export const DEFAULT_CASCADE_SIZES = Object.freeze([250.0, 67.0, 17.0]);
const STAGE_COMPUTE = () => globalThis.GPUShaderStage?.COMPUTE ?? 4;

/** Creates the two ocean compute bind-group layouts and all eight compute pipelines. */
export function createOceanPipelines(device, mod) {
  const vis = STAGE_COMPUTE();
  const g0Layout = device.createBindGroupLayout({
    label: "ocean-g0",
    entries: [
      { binding: 0, visibility: vis, buffer: { type: "uniform" } },
      { binding: 1, visibility: vis, buffer: { type: "storage" } },
      { binding: 2, visibility: vis, buffer: { type: "storage" } },
      { binding: 3, visibility: vis, buffer: { type: "storage" } },
      { binding: 4, visibility: vis, buffer: { type: "storage" } },
      { binding: 5, visibility: vis, buffer: { type: "storage" } },
      { binding: 6, visibility: vis, buffer: { type: "storage" } },
      { binding: 7, visibility: vis, buffer: { type: "storage" } },
    ],
  });
  const g1Layout = device.createBindGroupLayout({
    label: "ocean-g1",
    entries: [
      { binding: 0, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      { binding: 1, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      { binding: 2, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
    ],
  });
  const pipeLayoutSim = device.createPipelineLayout({ bindGroupLayouts: [g0Layout] });
  const pipeLayoutPack = device.createPipelineLayout({ bindGroupLayouts: [g0Layout, g1Layout] });
  const mk = (ep, layout) => device.createComputePipeline({ label: `ocean-${ep}`, layout, compute: { module: mod, entryPoint: ep } });

  return {
    g0Layout,
    g1Layout,
    pipelines: {
      initSpectrum: mk("init_spectrum", pipeLayoutSim),
      buildConjNeg: mk("build_conj_neg", pipeLayoutSim),
      evalSpectrum: mk("eval_spectrum", pipeLayoutSim),
      ifftRowShared: mk("ifft_row_shared", pipeLayoutSim),
      ifftColShared: mk("ifft_col_shared", pipeLayoutSim),
      ifftGlobalStage: mk("ifft_global_stage", pipeLayoutSim),
      unpackSpatial: mk("unpack_spatial", pipeLayoutSim),
      packAtlas: mk("pack_ocean_atlas", pipeLayoutPack),
    },
  };
}

/** Packs the 96-byte uniform struct for `ocean_fft.wgsl` into `(u32, f32)` views. */
export function packOceanUniformData(
  u,
  f,
  resolution,
  log2N,
  c,
  { time = 0, invMaxDispXz = 1 / 4.5, invMaxHeight = 1 / 4.5, foamStrength = 1.2, writeDetail = false, fftStage = 0, fftAxis = 0, pingFlag = 0 } = {},
) {
  u[0] = resolution;
  u[1] = log2N;
  u[2] = pingFlag !== 0 ? pingFlag : c.index;
  u[3] = c.spectrumKind;
  u[4] = c.seedLo >>> 0;
  u[5] = c.seedHi >>> 0;
  u[6] = fftStage >>> 0;
  u[7] = fftAxis >>> 0;
  f[8] = c.patchSize;
  f[9] = c.windSpeed;
  f[10] = c.windDir;
  f[11] = c.fetch;
  f[12] = c.depth;
  f[13] = c.choppiness;
  f[14] = c.swell;
  f[15] = c.foamThreshold;
  f[16] = c.kMin;
  f[17] = c.kMax;
  f[18] = time;
  f[19] = invMaxDispXz;
  f[20] = invMaxHeight;
  f[21] = foamStrength;
  f[22] = writeDetail ? 1.0 : 0.0;
  f[23] = 0.0;
}

/** Runs the Stockham global-memory multi-stage 2D IFFT for `resolution >= 2048`. */
export function dispatchOceanGlobalFft(sim, c, { gx, gy, time, invMaxDispXz, invMaxHeight, foamStrength, writeDetail, packAtlas, timed }) {
  let ping = 0;
  sim.writeUniforms(c, { time, invMaxDispXz, invMaxHeight, foamStrength, writeDetail });
  {
    const enc = sim.device.createCommandEncoder();
    const pass = enc.beginComputePass();
    pass.setBindGroup(0, c.bindGroup);
    pass.setPipeline(sim.pipelines.evalSpectrum);
    pass.dispatchWorkgroups(gx, gy);
    pass.end();
    sim.device.queue.submit([enc.finish()]);
  }
  for (let axis = 0; axis < 2; axis++) {
    for (let stage = 0; stage < sim.log2N; stage++) {
      sim.writeUniforms(c, {
        time, invMaxDispXz, invMaxHeight, foamStrength, writeDetail,
        fftStage: stage, fftAxis: axis, pingFlag: ping,
      });
      const enc = sim.device.createCommandEncoder();
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, c.bindGroup);
      pass.setPipeline(sim.pipelines.ifftGlobalStage);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
      sim.device.queue.submit([enc.finish()]);
      ping = 1 - ping;
    }
  }
  sim.writeUniforms(c, { time, invMaxDispXz, invMaxHeight, foamStrength, writeDetail });
  const enc = sim.device.createCommandEncoder();
  const { pass, timed: isTimed } = sim.host.beginTimedComputePass(enc, timed);
  pass.setBindGroup(0, c.bindGroup);
  pass.setPipeline(sim.pipelines.unpackSpatial);
  pass.dispatchWorkgroups(gx, gy);
  if (packAtlas) {
    pass.setBindGroup(1, sim.packBindGroup);
    pass.setPipeline(sim.pipelines.packAtlas);
    pass.dispatchWorkgroups(gx, gy);
  }
  pass.end();
  sim.host.submitEncoder(enc, isTimed);
}

/** Allocates per-cascade uniform/spectrum buffers and bind groups for `GpuOceanSim`. */
function createOceanCascades(sim, cascadeCount, count, g0Layout) {
  const cascades = [];
  for (let c = 0; c < cascadeCount; c++) {
    const uniformBuf = sim.host.createUniformBuffer(96, `ocean-u-${c}`);
    const h0Buf = sim.host.createStorageBuffer(count * 16, `ocean-h0-${c}`);
    const dispMetaBuf = sim.host.createStorageBuffer(count * 16, `ocean-meta-${c}`);
    const bindGroup = sim.device.createBindGroup({
      layout: g0Layout,
      entries: [
        { binding: 0, resource: { buffer: uniformBuf } },
        { binding: 1, resource: { buffer: h0Buf } },
        { binding: 2, resource: { buffer: dispMetaBuf } },
        { binding: 3, resource: { buffer: sim.bufA } },
        { binding: 4, resource: { buffer: sim.bufB } },
        { binding: 5, resource: { buffer: sim.scratchA } },
        { binding: 6, resource: { buffer: sim.scratchB } },
        { binding: 7, resource: { buffer: sim.spatialDisp } },
      ],
    });
    cascades.push({
      index: c, uniformBuf, h0Buf, dispMetaBuf, bindGroup,
      patchSize: DEFAULT_CASCADE_SIZES[c] ?? 250.0, kMin: 0.0, kMax: 1e9,
      windSpeed: 9.0, windDir: 0.32, fetch: 250000.0, depth: 80.0,
      choppiness: 1.15, swell: 0.14, foamThreshold: 0.66, spectrumKind: 0, seedLo: 42, seedHi: 0,
    });
  }
  return cascades;
}

/** Tessendorf spectral ocean compute driver (`ocean_fft.wgsl`). */
export class GpuOceanSim {
  static async create(host, { resolution = 256, cascades = 3 } = {}) {
    if ((resolution & (resolution - 1)) !== 0 || resolution < 16 || resolution > 2048) {
      throw new Error(`GpuOceanSim resolution must be a power of two in [16..2048], got ${resolution}`);
    }
    const mod = await host.loadModule(GPU_SIM_SHADERS.ocean);
    const { g0Layout, g1Layout, pipelines } = createOceanPipelines(host.device, mod);
    return new GpuOceanSim(host, resolution, cascades, g0Layout, g1Layout, pipelines);
  }

  constructor(host, resolution, cascadeCount, g0Layout, g1Layout, pipelines) {
    this.host = host;
    this.device = host.device;
    this.resolution = resolution;
    this.log2N = Math.round(Math.log2(resolution));
    this.cascadeCount = cascadeCount;
    this.pipelines = pipelines;

    const count = resolution * resolution;
    this.bufA = host.createStorageBuffer(count * 8, "ocean-buf-a");
    this.bufB = host.createStorageBuffer(count * 8, "ocean-buf-b");
    this.scratchA = host.createStorageBuffer(count * 8, "ocean-scratch-a");
    this.scratchB = host.createStorageBuffer(count * 8, "ocean-scratch-b");
    this.spatialDisp = host.createStorageBuffer(count * 16, "ocean-spatial-disp");
    this.atlasTex = host.createRenderStorageTexture(resolution * 3, resolution * 2, "ocean-atlas");
    this.detailNormalTex = host.createRenderStorageTexture(resolution, resolution, "ocean-detail-normal");
    this.detailMrTex = host.createRenderStorageTexture(resolution, resolution, "ocean-detail-mr");
    this.packBindGroup = this.device.createBindGroup({
      layout: g1Layout,
      entries: [
        { binding: 0, resource: this.atlasTex.view },
        { binding: 1, resource: this.detailNormalTex.view },
        { binding: 2, resource: this.detailMrTex.view },
      ],
    });
    this.cascades = createOceanCascades(this, cascadeCount, count, g0Layout);
    this.uniformRaw = new ArrayBuffer(96);
    this.uniformU32 = new Uint32Array(this.uniformRaw);
    this.uniformF32 = new Float32Array(this.uniformRaw);
  }

  writeUniforms(c, opts) {
    packOceanUniformData(this.uniformU32, this.uniformF32, this.resolution, this.log2N, c, opts);
    this.device.queue.writeBuffer(c.uniformBuf, 0, this.uniformRaw);
  }

  /** Uploads exact initial spectrum buffers from CPU (`Float32Array` length 4*N*N each) for parity tests. */
  uploadInitialSpectrum(cascadeIndex, h0PackedF32, dispMetaF32, opts = {}) {
    const c = this.cascades[cascadeIndex];
    Object.assign(c, opts);
    this.device.queue.writeBuffer(c.h0Buf, 0, h0PackedF32);
    this.device.queue.writeBuffer(c.dispMetaBuf, 0, dispMetaF32);
  }

  /** Initializes all cascades directly on the GPU using the JONSWAP / PM spectrum shader. */
  initCascadesOnGpu({
    windSpeed = 9.0, windDir = 0.32, fetch = 250000.0, depth = 80.0,
    seed = 42, patchSizes = DEFAULT_CASCADE_SIZES, spectrumKind = 0,
  } = {}) {
    const chop = Math.max(0.78, Math.min(1.5, 0.78 + 0.048 * windSpeed));
    const foamThreshold = Math.max(0.48, Math.min(0.84, 0.48 + 0.02 * windSpeed));
    const kCut01 = (Math.PI * 2) / (patchSizes[1] * 0.55);
    const kCut12 = (Math.PI * 2) / (patchSizes[2] * 0.55);
    const bands = [[0.0, kCut01], [kCut01, kCut12], [kCut12, 1e9]];
    const seedSalts = [0, 0x7f4a7c15, 0x1ce4e5b9];
    const [gx, gy] = dispatchCount2d(this.resolution, this.resolution);

    for (let i = 0; i < this.cascades.length; i++) {
      const c = this.cascades[i];
      Object.assign(c, {
        patchSize: patchSizes[i] ?? patchSizes[0],
        kMin: this.cascades.length === 1 ? 0.0 : bands[i][0],
        kMax: this.cascades.length === 1 ? 1e9 : bands[i][1],
        windSpeed, windDir, fetch, depth, choppiness: chop, foamThreshold, spectrumKind,
        seedLo: ((seed >>> 0) + seedSalts[i % 3]) >>> 0,
        seedHi: (i + 1) * 0x9e3779b9,
      });
      this.writeUniforms(c, { time: 0 });
      const enc = this.device.createCommandEncoder();
      const pass = enc.beginComputePass();
      pass.setBindGroup(0, c.bindGroup);
      pass.setPipeline(this.pipelines.initSpectrum);
      pass.dispatchWorkgroups(gx, gy);
      pass.setPipeline(this.pipelines.buildConjNeg);
      pass.dispatchWorkgroups(gx, gy);
      pass.end();
      this.device.queue.submit([enc.finish()]);
    }
  }

  /** Evaluates spectrum, runs 2D IFFT, unpacks displacement, and optionally packs the 3N×2N atlas. */
  stepCascade(cascadeIndex, time, { packAtlas = true, maxDispXz = 4.5, maxHeight = 4.5, foamStrength = 1.2, timed = false } = {}) {
    const c = this.cascades[cascadeIndex];
    const n = this.resolution;
    const [gx, gy] = dispatchCount2d(n, n);
    const invMaxDispXz = 1.0 / Math.max(maxDispXz, 0.25);
    const invMaxHeight = 1.0 / Math.max(maxHeight, 0.25);
    const writeDetail = cascadeIndex === this.cascades.length - 1;

    if (n > 1024) {
      dispatchOceanGlobalFft(this, c, { gx, gy, time, invMaxDispXz, invMaxHeight, foamStrength, writeDetail, packAtlas, timed });
      return;
    }
    this.writeUniforms(c, { time, invMaxDispXz, invMaxHeight, foamStrength, writeDetail });
    const enc = this.device.createCommandEncoder();
    const { pass, timed: isTimed } = this.host.beginTimedComputePass(enc, timed);
    pass.setBindGroup(0, c.bindGroup);
    pass.setPipeline(this.pipelines.evalSpectrum);
    pass.dispatchWorkgroups(gx, gy);
    pass.setPipeline(this.pipelines.ifftRowShared);
    pass.dispatchWorkgroups(n, 2);
    pass.setPipeline(this.pipelines.ifftColShared);
    pass.dispatchWorkgroups(n, 2);
    pass.setPipeline(this.pipelines.unpackSpatial);
    pass.dispatchWorkgroups(gx, gy);
    if (packAtlas) {
      pass.setBindGroup(1, this.packBindGroup);
      pass.setPipeline(this.pipelines.packAtlas);
      pass.dispatchWorkgroups(gx, gy);
    }
    pass.end();
    this.host.submitEncoder(enc, isTimed);
  }

  stepAll(time, opts = {}) {
    for (let i = 0; i < this.cascades.length; i++) {
      this.stepCascade(i, time, { ...opts, timed: i === 0 && Boolean(opts.timed) });
    }
  }

  bindToRenderer(exec, { atlasTexId = 0, normalTexId = 1, mrTexId = 2 } = {}) {
    this.host.handOffTexture(exec, atlasTexId, this.atlasTex, false);
    this.host.handOffTexture(exec, normalTexId, this.detailNormalTex, false);
    this.host.handOffTexture(exec, mrTexId, this.detailMrTex, false);
  }

  async readSpatialDisplacement() {
    return this.host.readFloat32Buffer(this.spatialDisp, this.resolution * this.resolution * 4);
  }

  destroy() {
    for (const r of [this.bufA, this.bufB, this.scratchA, this.scratchB, this.spatialDisp]) r?.destroy?.();
    for (const t of [this.atlasTex, this.detailNormalTex, this.detailMrTex]) t?.texture?.destroy?.();
    for (const c of this.cascades) {
      c.uniformBuf?.destroy?.();
      c.h0Buf?.destroy?.();
      c.dispMetaBuf?.destroy?.();
    }
  }
}
