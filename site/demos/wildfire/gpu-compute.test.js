import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { createWildfireGpuBridge, packWildfireGpuBuffers } from "./gpu-compute.js";

describe("packWildfireGpuBuffers", () => {
  // Packs wildfire terrain, wind direction unit vectors, eccentricity, and arrival times into RGBA32F buffers.
  it("packs spread environment terrain elevation and initial arrival buffers", () => {
    const snap = {
      width: 2,
      height: 2,
      heights: new Float32Array([10, 20, 30, 40]),
      windX: new Float32Array([3, 0, 0, 0]),
      windZ: new Float32Array([4, 0, 0, 0]),
      fuel: new Float32Array([1, 0, 1, 1]),
      arrival: new Float32Array([0, Infinity, 12.5, Infinity]),
      burn: new Uint8Array([1, 0, 1, 0]),
      intensity: new Float32Array([600, 0, 450, 0]),
      readouts: { peakSpreadRateMs: 1.2, aspectRatio: 2.0 },
    };
    const packed = packWildfireGpuBuffers(snap, 2, 2);
    assert.equal(packed.minElev, 10);
    assert.equal(packed.maxElev, 40);
    assert.equal(packed.spreadEnv.length, 16);
    assert.ok(Math.abs(packed.spreadEnv[0] - 1.2) < 1e-5);
    assert.ok(Math.abs(packed.spreadEnv[2] - 0.6) < 1e-5);
    assert.ok(Math.abs(packed.spreadEnv[3] - 0.8) < 1e-5);
    // Cell 1 has fuel=0 so spread rate is 0 and arrival is sentinel 1e20.
    assert.equal(packed.spreadEnv[4], 0);
    assert.equal(packed.stateInit[4], Math.fround(1e20));
    assert.equal(packed.stateInit[0], 0);
    assert.equal(packed.stateInit[3], 600);
  });
});

describe("createWildfireGpuBridge", () => {
  // Reports CPU fallback cleanly when WebGPU is absent and safely ignores steps without a GPU engine.
  it("updates CPU path badge and no-ops step when WebGPU is unavailable", () => {
    const pill = { textContent: "", dataset: {}, title: "" };
    const doc = { body: { dataset: {} }, getElementById: (id) => (id === "r-sim-path" ? pill : null) };
    const bridge = createWildfireGpuBridge({ doc, exec: { backend: "webgl2" }, gpuCtx: null });
    const snap = { width: 128, height: 128, heights: new Float32Array(4), readouts: { timeS: 10 } };
    bridge.syncFromSnapshot(snap, 2.4);
    bridge.stepWithSnapshot(snap);
    assert.equal(doc.body.dataset.simBackend, "cpu");
    assert.equal(doc.body.dataset.simResolution, "128×128");
    assert.equal(pill.dataset.backend, "cpu");
  });
});
