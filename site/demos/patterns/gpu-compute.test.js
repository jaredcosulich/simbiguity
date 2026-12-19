import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  buildRdGpuParams,
  initPatternsGpu,
  paletteEndpoints,
  seedRdGpuState,
} from "./gpu-compute.js";

describe("paletteEndpoints and buildRdGpuParams", () => {
  // Resolves palette thresholds and maps Gray-Scott, Gierer-Meinhardt, and Schnakenberg states to GPU params.
  it("builds uniform parameters for all three reaction-diffusion models", () => {
    const gsPal = paletteEndpoints("leopard", true);
    assert.equal(gsPal.paletteLo[3], 0.04);
    assert.equal(gsPal.paletteHi[3], 0.36);

    const gs = buildRdGpuParams(
      { palette: "zebra", isGrayScott: true, preset: "mitosis" },
      { readouts: { paramA: 0.03, paramB: 0.06 } },
    );
    assert.equal(gs.modelKind, 0);
    assert.equal(gs.param0, 0.03);
    assert.equal(gs.param1, 0.06);

    const gm = buildRdGpuParams(
      { palette: "leopard", isGrayScott: false, preset: "gierer-meinhardt" },
      { readouts: { diffusionRatio: 20 } },
    );
    assert.equal(gm.modelKind, 2);
    assert.ok(Math.abs(gm.dV - 0.3) < 1e-9);

    const sch = buildRdGpuParams(
      { palette: "unknown-palette", isGrayScott: false, preset: "leopard" },
      { readouts: { diffusionRatio: 15 } },
    );
    assert.equal(sch.modelKind, 1);
    assert.ok(Math.abs(sch.dV - 0.75) < 1e-9);
  });
});

describe("seedRdGpuState and initPatternsGpu", () => {
  // Produces deterministic RGBA32F initial states and returns null GPU resources when CPU fallback is active.
  it("seeds deterministic initial grids and falls back cleanly without WebGPU", async () => {
    const a = seedRdGpuState(16, 16, true, 77);
    const b = seedRdGpuState(16, 16, true, 77);
    assert.deepEqual(a, b);
    // Corner pixel is outside central seed: u=1, v=0.
    assert.equal(a[0], 1.0);
    assert.equal(a[1], 0.0);
    // Center pixel is inside central seed: u=0.5, v>=0.25.
    const center = (8 * 16 + 8) * 4;
    assert.equal(a[center], 0.5);
    assert.ok(a[center + 1] >= 0.25);

    const turing = seedRdGpuState(8, 8, false, 42);
    assert.equal(turing.length, 8 * 8 * 4);
    assert.equal(turing[3], 1.0);

    const res = await initPatternsGpu({ gpuCtx: { backend: "cpu", override: { resolution: 256 } }, canvas: null });
    assert.equal(res.gpuRes, 256);
    assert.equal(res.gpuRd, null);
    assert.equal(res.gpuPresenter, null);
  });
});
