// gpu-ocean-sim.js — Tessendorf spectral ocean compute driver (`ocean_fft.wgsl`).
// Supports single-patch parity mode (`cascades = 1`, uploading exact Rust `h0`
// and `disp_meta`) and live 3-cascade mode (`cascades = 3`, generating 512² or
// 1024² atlases directly on the GPU for zero-readback hand-off to `WebGPUExecutor`).

import {
  DEFAULT_CASCADE_SIZES,
  DEFAULT_CASCADE_SIZES_4,
  computeCascadeBands,
  createOceanCascades,
  createOceanPipelines,
  createOceanSimResources,
  dispatchCount2d,
  dispatchOceanGlobalFft,
  encodeOceanPackPass,
  packOceanUniformData,
} from "./gpu-ocean-pipelines.js";
import { GPU_SIM_SHADERS } from "./gpu-sim-buffers.js";

export {
  DEFAULT_CASCADE_SIZES,
  DEFAULT_CASCADE_SIZES_4,
  computeCascadeBands,
  createOceanPipelines,
  dispatchOceanGlobalFft,
  packOceanUniformData,
};

/** Tessendorf spectral ocean compute driver (`ocean_fft.wgsl`). */
export class GpuOceanSim {
  static async create(host, { resolution = 256, cascades = 3, floatAtlas = cascades === 4 } = {}) {
    if ((resolution & (resolution - 1)) !== 0 || resolution < 16 || resolution > 2048) {
      throw new Error(`GpuOceanSim resolution must be a power of two in [16..2048], got ${resolution}`);
    }
    const mod = await host.loadModule(GPU_SIM_SHADERS.ocean);
    const { g0Layout, g1Layout, emptyLayout, g2Layout, pipelines } = createOceanPipelines(host.device, mod);
    return new GpuOceanSim(host, resolution, cascades, floatAtlas, { g0Layout, g1Layout, emptyLayout, g2Layout }, pipelines);
  }

  constructor(host, resolution, cascadeCount, floatAtlas, layouts, pipelines) {
    this.host = host;
    this.device = host.device;
    this.resolution = resolution;
    this.log2N = Math.round(Math.log2(resolution));
    this.cascadeCount = cascadeCount;
    this.floatAtlas = Boolean(floatAtlas);
    this.pipelines = pipelines;
    this.lastTime = 0;

    const res = createOceanSimResources(host, host.device, resolution, cascadeCount, this.floatAtlas, layouts);
    Object.assign(this, res);
    this.cascades = createOceanCascades(this, cascadeCount, res.count, layouts.g0Layout);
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
    seed = 42, patchSizes = this.cascadeCount === 4 ? DEFAULT_CASCADE_SIZES_4 : DEFAULT_CASCADE_SIZES, spectrumKind = 0,
  } = {}) {
    this.lastTime = 0;
    const chop = Math.max(0.78, Math.min(1.5, 0.78 + 0.048 * windSpeed));
    const foamThreshold = Math.max(0.48, Math.min(0.84, 0.48 + 0.02 * windSpeed));
    const bands = computeCascadeBands(this.cascades.length, patchSizes);
    const seedSalts = [0, 0x7f4a7c15, 0x1ce4e5b9, 0x517cc1b7];
    const [gx, gy] = dispatchCount2d(this.resolution, this.resolution);

    for (let i = 0; i < this.cascades.length; i++) {
      const c = this.cascades[i];
      Object.assign(c, {
        patchSize: patchSizes[i] ?? patchSizes[0],
        kMin: bands[i][0],
        kMax: bands[i][1],
        windSpeed, windDir, fetch, depth, choppiness: chop, foamThreshold, spectrumKind,
        seedLo: ((seed >>> 0) + seedSalts[i % seedSalts.length]) >>> 0,
        seedHi: (i + 1) * 0x9e3779b9,
      });
      this.writeUniforms(c, { time: 0, dt: 0 });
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

  /** Evaluates spectrum, runs 2D IFFT, unpacks displacement, and optionally packs the atlas. */
  stepCascade(cascadeIndex, time, { dt = 0, packAtlas = true, maxDispXz = 4.5, maxHeight = 4.5, foamStrength = 1.2, timed = false } = {}) {
    const c = this.cascades[cascadeIndex];
    const n = this.resolution;
    const [gx, gy] = dispatchCount2d(n, n);
    const invMaxDispXz = 1.0 / Math.max(maxDispXz, 0.25);
    const invMaxHeight = 1.0 / Math.max(maxHeight, 0.25);
    const writeDetail = cascadeIndex === this.cascades.length - 1;

    if (n > 1024) {
      dispatchOceanGlobalFft(this, c, { gx, gy, time, dt, invMaxDispXz, invMaxHeight, foamStrength, writeDetail, packAtlas, timed });
      return;
    }
    this.writeUniforms(c, { time, dt, invMaxDispXz, invMaxHeight, foamStrength, writeDetail });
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
    if (packAtlas) encodeOceanPackPass(pass, this, gx, gy);
    pass.end();
    this.host.submitEncoder(enc, isTimed);
  }

  stepAll(time, opts = {}) {
    const dt = opts.dt !== undefined ? opts.dt : Math.max(0.0, time - this.lastTime);
    this.lastTime = time;
    for (let i = 0; i < this.cascades.length; i++) {
      this.stepCascade(i, time, { ...opts, dt, timed: i === 0 && Boolean(opts.timed) });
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
    for (const r of [this.bufA, this.bufB, this.scratchA, this.scratchB, this.spatialDisp, this.foamStateBuf]) r?.destroy?.();
    for (const t of [this.atlasTex, this.detailNormalTex, this.detailMrTex]) t?.texture?.destroy?.();
    for (const c of this.cascades) {
      c.uniformBuf?.destroy?.();
      c.h0Buf?.destroy?.();
      c.dispMetaBuf?.destroy?.();
    }
  }
}
