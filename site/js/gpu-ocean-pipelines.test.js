import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DEFAULT_CASCADE_SIZES,
  DEFAULT_CASCADE_SIZES_4,
  computeCascadeBands,
  createOceanCascades,
  createOceanPipelines,
  createOceanSimResources,
  dispatchOceanGlobalFft,
  encodeOceanPackPass,
  packOceanUniformData,
} from "./gpu-ocean-pipelines.js";
import { GpuOceanSim } from "./gpu-ocean-sim.js";
import { GpuSimHost } from "./gpu-sim-host.js";

function makeMockDevice() {
  const ops = [];
  return {
    ops,
    features: new Set(),
    queue: {
      writeBuffer(buf, _off, data) { ops.push({ op: "writeBuffer", label: buf.desc?.label, bytes: data.byteLength }); },
      submit(cmds) { ops.push({ op: "submit", count: cmds.length }); },
    },
    createBindGroupLayout(desc) { return { kind: "bgl", desc }; },
    createPipelineLayout(desc) { return { kind: "pl", desc }; },
    createBindGroup(desc) { ops.push({ op: "bindGroup", count: desc.entries.length }); return { kind: "bg", desc }; },
    createBuffer(desc) {
      return { kind: "buffer", desc, destroy() { ops.push({ op: "destroyBuffer", label: desc.label }); } };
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
    createCommandEncoder() {
      return {
        beginComputePass() {
          return {
            setPipeline(p) { ops.push({ op: "setPipeline", label: p.desc.label }); },
            setBindGroup(slot, bg) { ops.push({ op: "setBindGroup", slot, label: bg?.desc?.layout?.desc?.label }); },
            dispatchWorkgroups(x, y = 1) { ops.push({ op: "dispatch", x, y }); },
            end() {},
          };
        },
        finish() { return { kind: "cmd" }; },
      };
    },
  };
}

describe("computeCascadeBands", () => {
  // Partitions 1, 3, and 4 spectral cascades into contiguous non-overlapping wavenumber bands.
  it("partitions single three and four cascades into disjoint wavenumber bands", () => {
    assert.deepEqual(computeCascadeBands(1, [250]), [[0.0, 1e9]]);

    const b3 = computeCascadeBands(3, DEFAULT_CASCADE_SIZES);
    assert.equal(b3.length, 3);
    assert.equal(b3[0][0], 0.0);
    assert.equal(b3[0][1], b3[1][0]);
    assert.equal(b3[1][1], b3[2][0]);
    assert.equal(b3[2][1], 1e9);

    const b4 = computeCascadeBands(4, DEFAULT_CASCADE_SIZES_4);
    assert.equal(b4.length, 4);
    assert.equal(b4[0][0], 0.0);
    assert.equal(b4[0][1], b4[1][0]);
    assert.equal(b4[1][1], b4[2][0]);
    assert.equal(b4[2][1], b4[3][0]);
    assert.equal(b4[3][1], 1e9);
  });
});

describe("createOceanPipelines createOceanSimResources createOceanCascades and encodeOceanPackPass", () => {
  // Allocates 4-cascade rgba16float storage atlas + foamStateBuf, encodes packAtlasF16, and packs dt uniform.
  it("allocates half-float 4-cascade resources packs dt uniforms and dispatches packAtlasF16", async () => {
    const dev = makeMockDevice();
    const host = new GpuSimHost(dev, { shaderSources: { "ocean_fft.wgsl": "// ocean" } });
    const mod = await host.loadModule("ocean_fft.wgsl");
    const built = createOceanPipelines(dev, mod);
    assert.ok(built.pipelines.packAtlasF16);
    assert.ok(built.g2Layout && built.emptyLayout);

    const res = createOceanSimResources(host, dev, 32, 4, true, built);
    assert.equal(res.atlasTex.width, 32 * 4);
    assert.equal(res.atlasTex.height, 32 * 2);
    assert.equal(res.atlasTex.texture.desc.format, "rgba16float");
    assert.ok(res.foamStateBuf && res.packBindGroupF16 && res.emptyBindGroup);
    assert.equal(res.packBindGroup, null);

    const simStub = { host, device: dev, ...res, pipelines: built.pipelines, floatAtlas: true };
    const cascades = createOceanCascades(simStub, 4, res.count, built.g0Layout);
    assert.equal(cascades.length, 4);
    assert.equal(cascades[3].patchSize, DEFAULT_CASCADE_SIZES_4[3]);

    const makeMockPass = () => {
      const ops = [];
      return {
        ops,
        setBindGroup(slot) { ops.push(["bg", slot]); },
        setPipeline(p) { ops.push(["pipe", p.desc.label]); },
        dispatchWorkgroups(x, y) { ops.push(["disp", x, y]); },
      };
    };
    const mockPass = makeMockPass();
    encodeOceanPackPass(mockPass, simStub, 2, 2);
    assert.deepEqual(mockPass.ops, [["bg", 1], ["bg", 2], ["pipe", "ocean-pack_ocean_atlas_f16"], ["disp", 2, 2]]);

    const raw = new ArrayBuffer(96);
    const u32 = new Uint32Array(raw);
    const f32 = new Float32Array(raw);
    packOceanUniformData(u32, f32, 128, 7, cascades[3], { time: 4.5, dt: 0.016, writeDetail: true });
    assert.equal(u32[0], 128);
    assert.equal(u32[2], 3);
    assert.ok(Math.abs(f32[23] - 0.016) < 1e-6);

    // Full GpuOceanSim 4-cascade floatAtlas lifecycle + global FFT dispatch path.
    const sim = await GpuOceanSim.create(host, { resolution: 32, cascades: 4, floatAtlas: true });
    sim.initCascadesOnGpu({ windSpeed: 12, depth: 80, seed: 42 });
    sim.stepAll(1.5, { packAtlas: true, timed: true });
    assert.ok(dev.ops.some((o) => o.op === "setPipeline" && o.label === "ocean-pack_ocean_atlas_f16"));

    dev.ops.length = 0;
    dispatchOceanGlobalFft(sim, sim.cascades[0], {
      gx: 2, gy: 2, time: 1.5, dt: 0.016, invMaxDispXz: 0.25, invMaxHeight: 0.25,
      foamStrength: 1.3, writeDetail: false, packAtlas: true, timed: false,
    });
    assert.ok(dev.ops.some((o) => o.op === "setPipeline" && o.label === "ocean-ifft_global_stage"));
    assert.ok(dev.ops.some((o) => o.op === "setPipeline" && o.label === "ocean-pack_ocean_atlas_f16"));
    sim.destroy();
    assert.ok(dev.ops.some((o) => o.op === "destroyBuffer" && o.label === "ocean-foam-state"));
  });
});
