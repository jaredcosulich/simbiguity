// gpu-ocean-pipelines.js — Pipeline layouts, uniform packing, cascade band
// partitioning, GPU resource allocation, and Stockham global FFT dispatch
// shared by `GpuOceanSim` (`gpu-ocean-sim.js`).

import { dispatchCount2d } from "./gpu-sim-buffers.js";

export const DEFAULT_CASCADE_SIZES = Object.freeze([250.0, 67.0, 17.0]);
export const DEFAULT_CASCADE_SIZES_4 = Object.freeze([500.0, 131.0, 37.0, 9.3]);
const STAGE_COMPUTE = () => globalThis.GPUShaderStage?.COMPUTE ?? 4;

/** Creates the ocean compute bind-group layouts and all nine compute pipelines. */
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
  const emptyLayout = device.createBindGroupLayout({ label: "ocean-empty", entries: [] });
  const g2Layout = device.createBindGroupLayout({
    label: "ocean-g2-f16",
    entries: [
      { binding: 0, visibility: vis, storageTexture: { access: "write-only", format: "rgba16float" } },
      { binding: 1, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      { binding: 2, visibility: vis, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      { binding: 3, visibility: vis, buffer: { type: "storage" } },
    ],
  });
  const pipeLayoutSim = device.createPipelineLayout({ bindGroupLayouts: [g0Layout] });
  const pipeLayoutPack = device.createPipelineLayout({ bindGroupLayouts: [g0Layout, g1Layout] });
  const pipeLayoutPackF16 = device.createPipelineLayout({ bindGroupLayouts: [g0Layout, emptyLayout, g2Layout] });
  const mk = (ep, layout) => device.createComputePipeline({ label: `ocean-${ep}`, layout, compute: { module: mod, entryPoint: ep } });

  return {
    g0Layout,
    g1Layout,
    emptyLayout,
    g2Layout,
    pipelines: {
      initSpectrum: mk("init_spectrum", pipeLayoutSim),
      buildConjNeg: mk("build_conj_neg", pipeLayoutSim),
      evalSpectrum: mk("eval_spectrum", pipeLayoutSim),
      ifftRowShared: mk("ifft_row_shared", pipeLayoutSim),
      ifftColShared: mk("ifft_col_shared", pipeLayoutSim),
      ifftGlobalStage: mk("ifft_global_stage", pipeLayoutSim),
      unpackSpatial: mk("unpack_spatial", pipeLayoutSim),
      packAtlas: mk("pack_ocean_atlas", pipeLayoutPack),
      packAtlasF16: mk("pack_ocean_atlas_f16", pipeLayoutPackF16),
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
  { time = 0, dt = 0, invMaxDispXz = 1 / 4.5, invMaxHeight = 1 / 4.5, foamStrength = 1.2, writeDetail = false, fftStage = 0, fftAxis = 0, pingFlag = 0 } = {},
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
  f[23] = dt;
}

/** Computes disjoint `[kMin, kMax]` wavenumber bands for 1-, 3-, or 4-cascade ocean setups. */
export function computeCascadeBands(cascadeCount, patchSizes) {
  if (cascadeCount <= 1) return [[0.0, 1e9]];
  if (cascadeCount === 4) {
    const kCut01 = (Math.PI * 2) / (patchSizes[1] * 0.52);
    const kCut12 = (Math.PI * 2) / (patchSizes[2] * 0.52);
    const kCut23 = (Math.PI * 2) / (patchSizes[3] * 0.52);
    return [[0.0, kCut01], [kCut01, kCut12], [kCut12, kCut23], [kCut23, 1e9]];
  }
  const kCut01 = (Math.PI * 2) / (patchSizes[1] * 0.55);
  const kCut12 = (Math.PI * 2) / (patchSizes[2] * 0.55);
  return [[0.0, kCut01], [kCut01, kCut12], [kCut12, 1e9]];
}

/** Encodes the RGBA16F or legacy RGBA8 atlas-packing compute pass onto `pass`. */
export function encodeOceanPackPass(pass, sim, gx, gy) {
  if (sim.floatAtlas) {
    pass.setBindGroup(1, sim.emptyBindGroup);
    pass.setBindGroup(2, sim.packBindGroupF16);
    pass.setPipeline(sim.pipelines.packAtlasF16);
  } else {
    pass.setBindGroup(1, sim.packBindGroup);
    pass.setPipeline(sim.pipelines.packAtlas);
  }
  pass.dispatchWorkgroups(gx, gy);
}

/** Runs the Stockham global-memory multi-stage 2D IFFT for `resolution >= 2048`. */
export function dispatchOceanGlobalFft(sim, c, { gx, gy, time, dt = 0, invMaxDispXz, invMaxHeight, foamStrength, writeDetail, packAtlas, timed }) {
  let ping = 0;
  sim.writeUniforms(c, { time, dt, invMaxDispXz, invMaxHeight, foamStrength, writeDetail });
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
        time, dt, invMaxDispXz, invMaxHeight, foamStrength, writeDetail,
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
  sim.writeUniforms(c, { time, dt, invMaxDispXz, invMaxHeight, foamStrength, writeDetail });
  const enc = sim.device.createCommandEncoder();
  const { pass, timed: isTimed } = sim.host.beginTimedComputePass(enc, timed);
  pass.setBindGroup(0, c.bindGroup);
  pass.setPipeline(sim.pipelines.unpackSpatial);
  pass.dispatchWorkgroups(gx, gy);
  if (packAtlas) encodeOceanPackPass(pass, sim, gx, gy);
  pass.end();
  sim.host.submitEncoder(enc, isTimed);
}

/** Allocates per-cascade uniform/spectrum buffers and bind groups for `GpuOceanSim`. */
export function createOceanCascades(sim, cascadeCount, count, g0Layout) {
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
      patchSize: (cascadeCount === 4 ? DEFAULT_CASCADE_SIZES_4[c] : DEFAULT_CASCADE_SIZES[c]) ?? 250.0,
      kMin: 0.0, kMax: 1e9,
      windSpeed: 9.0, windDir: 0.32, fetch: 250000.0, depth: 80.0,
      choppiness: 1.15, swell: 0.14, foamThreshold: 0.66, spectrumKind: 0, seedLo: 42, seedHi: 0,
    });
  }
  return cascades;
}

/** Allocates shared FFT working buffers, output storage textures, and pack bind groups. */
export function createOceanSimResources(host, device, resolution, cascadeCount, floatAtlas, layouts) {
  const count = resolution * resolution;
  const atlasCols = Math.max(3, cascadeCount);
  const bufA = host.createStorageBuffer(count * 8, "ocean-buf-a");
  const bufB = host.createStorageBuffer(count * 8, "ocean-buf-b");
  const scratchA = host.createStorageBuffer(count * 8, "ocean-scratch-a");
  const scratchB = host.createStorageBuffer(count * 8, "ocean-scratch-b");
  const spatialDisp = host.createStorageBuffer(count * 16, "ocean-spatial-disp");
  const atlasTex = host.createRenderStorageTexture(
    resolution * atlasCols,
    resolution * 2,
    floatAtlas ? "ocean-atlas-f16" : "ocean-atlas",
    floatAtlas ? "rgba16float" : "rgba8unorm",
  );
  const detailNormalTex = host.createRenderStorageTexture(resolution, resolution, "ocean-detail-normal");
  const detailMrTex = host.createRenderStorageTexture(resolution, resolution, "ocean-detail-mr");
  const foamStateBuf = floatAtlas
    ? host.createStorageBuffer(cascadeCount * count * 4, "ocean-foam-state")
    : null;
  const packBindGroup = floatAtlas
    ? null
    : device.createBindGroup({
        layout: layouts.g1Layout,
        entries: [
          { binding: 0, resource: atlasTex.view },
          { binding: 1, resource: detailNormalTex.view },
          { binding: 2, resource: detailMrTex.view },
        ],
      });
  const emptyBindGroup = floatAtlas
    ? device.createBindGroup({ layout: layouts.emptyLayout, entries: [] })
    : null;
  const packBindGroupF16 = floatAtlas
    ? device.createBindGroup({
        layout: layouts.g2Layout,
        entries: [
          { binding: 0, resource: atlasTex.view },
          { binding: 1, resource: detailNormalTex.view },
          { binding: 2, resource: detailMrTex.view },
          { binding: 3, resource: { buffer: foamStateBuf } },
        ],
      })
    : null;
  return {
    count, bufA, bufB, scratchA, scratchB, spatialDisp,
    atlasTex, detailNormalTex, detailMrTex, foamStateBuf,
    packBindGroup, emptyBindGroup, packBindGroupF16,
  };
}

export { dispatchCount2d };
