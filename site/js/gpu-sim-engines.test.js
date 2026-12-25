import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { GpuSimHost } from "./gpu-sim-host.js";
import {
  DEFAULT_CASCADE_SIZES,
  GpuCanvasPresenter,
  GpuCausticsSim,
  GpuOceanSim,
  GpuReactionDiffusionSim,
  GpuShallowWaterSim,
  GpuSmoke3dSim,
  GpuWildfireSim,
  createOceanPipelines,
  dispatchOceanGlobalFft,
  packCausticsUniforms,
  packOceanUniformData,
} from "./gpu-sim-engines.js";
import {
  Pcg32,
  buildCoarseKinds,
  buildLevel0Kinds,
  buildSmoke3dMultigrid,
  canCoarsen,
  coarsenDims,
  createSmoke3dPipelines,
  wg3,
} from "./gpu-smoke3d-pipelines.js";
import {
  createSmoke3dPhaseBindGroups,
  createSmoke3dStaticBindGroups,
  initSmoke3dBuffers,
  readSmoke3dStats,
  recordSmoke3dPackPasses,
  recordSmoke3dVCycle,
  runSmoke3dStepBatch,
} from "./gpu-smoke3d-passes.js";

function makeEngineMockDevice() {
  const ops = [];
  return {
    ops,
    features: new Set(),
    queue: {
      writeBuffer(buf, offset, data) { ops.push({ op: "writeBuffer", label: buf.desc?.label, bytes: data.byteLength }); },
      writeTexture(dst, data, layout, size) { ops.push({ op: "writeTexture", label: dst.texture.desc?.label, bytes: data.byteLength, size }); },
      submit(cmds) { ops.push({ op: "submit", count: cmds.length }); },
    },
    createBindGroupLayout(desc) { return { kind: "bgl", desc }; },
    createPipelineLayout(desc) { return { kind: "pl", desc }; },
    createSampler(desc) { return { kind: "sampler", desc }; },
    createBindGroup(desc) { ops.push({ op: "bindGroup", count: desc.entries.length }); return { kind: "bg", desc }; },
    createBuffer(desc) {
      const raw = new ArrayBuffer(desc.size);
      return {
        kind: "buffer",
        desc,
        async mapAsync() {},
        getMappedRange() { return raw; },
        unmap() {},
        destroy() { ops.push({ op: "destroyBuffer", label: desc.label }); },
      };
    },
    createTexture(desc) {
      return {
        kind: "texture",
        desc,
        width: desc.size[0],
        height: desc.size[1],
        createView() { return { kind: "view", label: desc.label }; },
        destroy() { ops.push({ op: "destroyTexture", label: desc.label }); },
      };
    },
    createShaderModule(desc) {
      return { kind: "module", desc, async getCompilationInfo() { return { messages: [] }; } };
    },
    createComputePipeline(desc) {
      ops.push({ op: "computePipeline", label: desc.label });
      return { kind: "computePipeline", desc };
    },
    createRenderPipeline(desc) {
      return { kind: "renderPipeline", desc, getBindGroupLayout() { return { kind: "bgl" }; } };
    },
    createCommandEncoder() {
      return {
        beginComputePass() {
          return {
            setPipeline(p) { ops.push({ op: "setPipeline", label: p.desc.label }); },
            setBindGroup() {},
            dispatchWorkgroups(x, y = 1) { ops.push({ op: "dispatch", x, y }); },
            end() {},
          };
        },
        beginRenderPass() {
          return {
            setPipeline() {},
            setBindGroup() {},
            draw(v) { ops.push({ op: "draw", v }); },
            end() {},
          };
        },
        copyBufferToBuffer() {},
        copyTextureToBuffer() {},
        finish() { return { kind: "cmd" }; },
      };
    },
  };
}

function makeHostWithSources(device) {
  return new GpuSimHost(device, {
    shaderSources: {
      "ocean_fft.wgsl": "// ocean",
      "shallow_water.wgsl": "// sw",
      "reaction_diffusion.wgsl": "// rd",
      "wildfire.wgsl": "// wf",
      "caustics.wgsl": "// ca",
      "smoke3d.wgsl": "// smoke3d",
    },
  });
}

function makeMockExecutor() {
  const attachedOrder = [];
  const slots = new Map();
  const volumes = new Map();
  return {
    backend: "webgpu",
    attachExternalTexture(id, texture, view, width, height, srgb) {
      attachedOrder.push(id);
      slots.set(id, { texture, view, width, height, srgb });
    },
    detachExternalTexture(id) {
      slots.delete(id);
    },
    attachExternalVolume(id, texture, view, width, height, depth) {
      volumes.set(id, { texture, view, width, height, depth });
    },
    detachExternalVolume(id) {
      volumes.delete(id);
    },
    attachedIds() { return attachedOrder.slice(); },
    slot(id) { return slots.get(id); },
    volume(id) { return volumes.get(id); },
  };
}

describe("GpuCanvasPresenter", () => {
  // Creates a WebGPU canvas blitter, caches bind groups per view, draws a fullscreen triangle, and rejects missing context.
  it("presents texture views with bind-group caching and rejects unsupported canvases", async () => {
    const dev = makeEngineMockDevice();
    await assert.rejects(
      () => GpuCanvasPresenter.create(dev, { getContext: () => null }),
      /WebGPU canvas context/,
    );
    const context = {
      configured: null,
      configure(cfg) { this.configured = cfg; },
      getCurrentTexture() { return { createView() { return { kind: "backbuffer" }; } }; },
    };
    const presenter = await GpuCanvasPresenter.create(dev, { getContext: () => context }, {
      gpu: { getPreferredCanvasFormat: () => "rgba8unorm" },
    });
    assert.equal(context.configured.format, "rgba8unorm");
    const v1 = { id: 1 };
    const v2 = { id: 2 };
    presenter.present(v1);
    presenter.present(v1);
    presenter.present(v2);
    assert.equal(dev.ops.filter((o) => o.op === "bindGroup").length, 2);
    assert.equal(dev.ops.filter((o) => o.op === "draw" && o.v === 3).length, 3);
    presenter.destroy();
    assert.equal(presenter.cachedView, null);
  });
});

describe("GpuOceanSim and ocean pipeline helpers", () => {
  // Verifies packOceanUniformData, createOceanPipelines, shared-memory and 2048 Stockham FFT paths, and renderer hand-off.
  it("validates resolution packs uniforms dispatches shared and global FFT and binds to renderer", async () => {
    const dev = makeEngineMockDevice();
    const host = makeHostWithSources(dev);

    assert.deepEqual(DEFAULT_CASCADE_SIZES, [250, 67, 17]);
    await assert.rejects(() => GpuOceanSim.create(host, { resolution: 100 }), /power of two/);
    await assert.rejects(() => GpuOceanSim.create(host, { resolution: 8 }), /power of two/);

    const mod = await host.loadModule("ocean_fft.wgsl");
    const built = createOceanPipelines(dev, mod);
    assert.ok(built.pipelines.initSpectrum && built.pipelines.packAtlas);

    const raw = new ArrayBuffer(96);
    const u32 = new Uint32Array(raw);
    const f32 = new Float32Array(raw);
    packOceanUniformData(u32, f32, 256, 8, {
      index: 2, spectrumKind: 1, seedLo: 7, seedHi: 9,
      patchSize: 67, windSpeed: 12, windDir: 0.5, fetch: 100000, depth: 50,
      choppiness: 1.2, swell: 0.1, foamThreshold: 0.6, kMin: 0.1, kMax: 5.0,
    }, { time: 4.5, writeDetail: true });
    assert.equal(u32[0], 256);
    assert.equal(u32[1], 8);
    assert.equal(u32[2], 2);
    assert.equal(f32[18], 4.5);
    assert.equal(f32[22], 1.0);

    const sim = await GpuOceanSim.create(host, { resolution: 32, cascades: 3 });
    sim.uploadInitialSpectrum(0, new Float32Array(32 * 32 * 4), new Float32Array(32 * 32 * 4), { patchSize: 180 });
    sim.initCascadesOnGpu({ windSpeed: 10, depth: 60, seed: 99 });
    sim.stepAll(2.5, { packAtlas: true, timed: true });
    assert.ok(dev.ops.some((o) => o.op === "setPipeline" && o.label === "ocean-ifft_row_shared"));
    assert.ok(dev.ops.some((o) => o.op === "setPipeline" && o.label === "ocean-pack_ocean_atlas"));

    // Exercise Stockham global-memory dispatch helper directly as used for N=2048.
    dispatchOceanGlobalFft(sim, sim.cascades[0], {
      gx: 2, gy: 2, time: 1.0, invMaxDispXz: 0.2, invMaxHeight: 0.2,
      foamStrength: 1.2, writeDetail: true, packAtlas: true, timed: false,
    });
    assert.ok(dev.ops.some((o) => o.op === "setPipeline" && o.label === "ocean-ifft_global_stage"));

    const exec = makeMockExecutor();
    sim.bindToRenderer(exec);
    assert.deepEqual(exec.attachedIds(), [0, 1, 2]);
    assert.equal(exec.slot(0).width, 32 * 3);
    assert.equal(exec.slot(0).height, 32 * 2);
    assert.equal(exec.slot(1).width, 32);
    assert.equal(exec.slot(2).height, 32);
    const disp = await sim.readSpatialDisplacement();
    assert.equal(disp.length, 32 * 32 * 4);
    sim.destroy();
  });
});

describe("GpuShallowWaterSim GpuReactionDiffusionSim GpuWildfireSim GpuCausticsSim", () => {
  // Exercises all four remaining GPU compute drivers including uniform packing, ping-pong steps, readback, and destroy.
  it("steps binds reads back and destroys shallow-water RD wildfire and caustics drivers", async () => {
    const dev = makeEngineMockDevice();
    const host = makeHostWithSources(dev);
    const exec = makeMockExecutor();

    const sw = await GpuShallowWaterSim.create(host, { width: 16, height: 16 });
    sw.uploadState(new Float32Array(16 * 16 * 4));
    sw.step(3, { dt: 0.01, dx: 1.0, manningN: 0.03 });
    sw.bindToRenderer(exec, 2);
    assert.equal((await sw.readState()).length, 16 * 16 * 4);
    sw.destroy();

    const rd = await GpuReactionDiffusionSim.create(host, { width: 16, height: 16 });
    rd.uploadState(new Float32Array(16 * 16 * 4));
    rd.step(2, { modelKind: 0 });
    rd.paintSpot({ paintU: 0.5, paintV: 0.5 });
    assert.equal((await rd.readState()).length, 16 * 16 * 4);
    rd.destroy();

    const wf = await GpuWildfireSim.create(host, { width: 16, height: 16 });
    wf.uploadEnvironment(new Float32Array(16 * 16 * 4), new Float32Array(16 * 16 * 4), new Float32Array(16 * 16 * 4));
    wf.step(2, { cellSizeM: 6.0, elapsedS: 30.0 });
    wf.bindToRenderer(exec, { terrainTexId: 0, glowTexId: 1 });
    assert.equal((await wf.readState()).length, 16 * 16 * 4);
    wf.destroy();

    const raw = new ArrayBuffer(192);
    const cu = new Uint32Array(raw);
    const cf = new Float32Array(raw);
    packCausticsUniforms(cu, cf, 32, 32, { basin: "creek", sunDir: [0, 1, 0], dispersion: 1.0, nWater: 1.335, sources: [[4, 5, 6, 0.01]] });
    assert.equal(cu[2], 1);
    assert.equal(cu[3], 1);
    assert.ok(cf[15] > 0.9 && cf[15] < 1.0);
    assert.ok(cf[14] > cf[13] && cf[13] > cf[12]);

    const ca = await GpuCausticsSim.create(host, { width: 16, height: 16 });
    ca.uploadHeights(new Float32Array(16 * 16));
    ca.stepAndEval(2, { basin: "pool", depth: 1.0 });
    ca.bindToRenderer(exec, { floorTexId: 0, surfaceTexId: 1 });
    assert.equal((await ca.readIrradiance()).length, 16 * 16 * 4);
    ca.destroy();

    assert.deepEqual(exec.attachedIds(), [2, 0, 1, 0, 1]);
    assert.equal(exec.slot(2).width, 16);
    assert.equal(exec.slot(0).width, 16);
    assert.equal(exec.slot(1).height, 16);
  });
});

describe("GpuSmoke3dSim and smoke3d multigrid helpers", () => {
  // Verifies Pcg32 determinism, multigrid coarsening rules, and level-0 solid obstacle classification.
  it("runs deterministic Pcg32 coarsening and level 0 solid kind classification", () => {
    const a = new Pcg32(7);
    const b = new Pcg32(7);
    assert.equal(a.nextU32(), b.nextU32());
    assert.equal(a.range(-1, 1), b.range(-1, 1));
    assert.deepEqual(wg3(1, 5, 8), [1, 2, 2]);
    assert.equal(canCoarsen([8, 12, 8]), true);
    assert.equal(canCoarsen([2, 4, 2]), false);
    assert.deepEqual(coarsenDims([9, 10, 1]), [5, 5, 1]);

    const fine = new Uint32Array([0, 1, 0, 2, 0, 0, 0, 0]);
    const coarse = buildCoarseKinds(fine, [2, 2, 2], [1, 1, 1]);
    assert.equal(coarse[0], 2);

    const params = new Float32Array(48);
    params[0] = 4; params[1] = 4; params[2] = 4; params[3] = 0.1;
    params[35] = 1.0;
    params[32] = 0.0; params[33] = 0.0; params[34] = 0.0;
    params[36] = 0.1; params[37] = 0.1; params[38] = 0.1;
    const l0 = buildLevel0Kinds(params);
    assert.equal(l0[0], 0);
    assert.equal(l0[l0.length - 1], 1);
  });

  // Validates params length, steps with V-cycles, packs volume, binds to renderer, reads stats/smoke, and destroys resources.
  it("steps packs volume binds to renderer reads stats and destroys GpuSmoke3dSim", async () => {
    const dev = makeEngineMockDevice();
    const host = makeHostWithSources(dev);
    const exec = makeMockExecutor();

    await assert.rejects(() => GpuSmoke3dSim.create(host, { params: new Float32Array(10) }), /48-float/);

    const params = new Float32Array(48);
    params[0] = 8; params[1] = 12; params[2] = 8;
    params[3] = 0.02; params[4] = 1 / 30;
    params[7] = 20; params[11] = 2.5;
    params[12] = 2; params[18] = 0.25;
    params[26] = 0.08; params[27] = 1; params[31] = 7;
    params[40] = 2; params[41] = 0.57; params[42] = 1.73; params[43] = 6 / 7;

    const sim = await GpuSmoke3dSim.create(host, { params });
    assert.ok(sim.mgLevels.length >= 2);
    // Also exercise extracted pipeline/pass builders directly by name.
    const mod = await host.loadModule("smoke3d.wgsl");
    const builtPipes = createSmoke3dPipelines(dev, mod);
    assert.ok(builtPipes.pipes.mgSmooth && builtPipes.pipes.packVol);
    const scratchSim = {
      host, device: dev, params, layouts: builtPipes.layouts, pipes: builtPipes.pipes,
      nx: 8, ny: 12, nz: 8, cellSize: 0.02, dt: 1 / 30, cellCount: 8 * 12 * 8,
      vorticity: 2.5, emitterJitter: 0.08, emitterDefaultActive: true, vCycles: 1,
      omega0: 0.57, omega1: 1.73, coarseOmega: 6 / 7, totalSteps: 0, simTime: 0,
      lastStepDivisor: 1, rng: new Pcg32(7), lastGpuStepMs: () => null,
    };
    initSmoke3dBuffers(scratchSim);
    Object.assign(scratchSim, buildSmoke3dMultigrid(scratchSim));
    scratchSim.phaseBgs = createSmoke3dPhaseBindGroups(scratchSim);
    createSmoke3dStaticBindGroups(scratchSim);
    const enc = dev.createCommandEncoder();
    const pass = enc.beginComputePass();
    recordSmoke3dVCycle(scratchSim, pass, scratchSim.phaseBgs[0]);
    recordSmoke3dPackPasses(scratchSim, pass);
    pass.end();
    runSmoke3dStepBatch(scratchSim, 1, { emitterActive: true, packVolume: true, timed: false });
    const directStats = await readSmoke3dStats(scratchSim);
    assert.equal(directStats.steps, 1);

    sim.packVolume();
    sim.step(2, { packVolume: true, timed: true });
    assert.equal(sim.totalSteps, 2);
    assert.ok(dev.ops.some((o) => o.op === "setPipeline" && o.label === "smoke3d-mg_coarse"));
    assert.ok(dev.ops.some((o) => o.op === "setPipeline" && o.label === "smoke3d-pack_volume"));

    assert.equal(sim.bindToRenderer(exec, 0), true);
    assert.equal(exec.volume(0).height, 12);

    const stats = await sim.readStats();
    assert.equal(stats.steps, 2);
    assert.equal(stats.vCycles, 2);
    const smoke = await sim.readSmoke();
    assert.equal(smoke.length, 8 * 12 * 8);

    sim.resetFields();
    assert.equal(sim.totalSteps, 0);
    sim.destroy();
  });
});
