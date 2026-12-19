import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { buildGpuLensHeights, createCausticsGpuBridge } from "./gpu-compute.js";

describe("buildGpuLensHeights", () => {
  // Generates a symmetric spherical-cap water lens peaking at the grid center and zero outside the aperture.
  it("produces a centered symmetric spherical-cap heightfield", () => {
    const h = buildGpuLensHeights(33, 0.25, 1.0);
    assert.equal(h.length, 33 * 33);
    assert.equal(h[0], 0);
    const center = h[16 * 33 + 16];
    assert.ok(center > 0.005, `expected positive lens peak, got ${center}`);
    assert.ok(Math.abs(h[16 * 33 + 14] - h[16 * 33 + 18]) < 1e-6);
    assert.ok(Math.abs(h[14 * 33 + 16] - h[18 * 33 + 16]) < 1e-6);
  });
});

describe("createCausticsGpuBridge", () => {
  // Initializes cleanly into CPU fallback mode when WebGPU is absent and exposes path badges.
  it("falls back to CPU path and writes DOM sim-path metadata without WebGPU", async () => {
    const pill = { textContent: "", dataset: {}, title: "" };
    const doc = { body: { dataset: {} }, getElementById: (id) => (id === "r-sim-path" ? pill : null) };
    const bridge = createCausticsGpuBridge({ doc, poolSpan: 1.8, nx: 128, ny: 128, nWater: 1.335 });
    const ok = await bridge.init({ backend: "webgl2" }, { backend: "cpu", fallbackReason: "WebGPU unavailable" });
    assert.equal(ok, false);
    assert.equal(bridge.isActive(), false);
    bridge.setLastCpuStepMs(1.75);
    bridge.resetField("lens", 0.25);
    bridge.sync({ preset: "ripples", basin: "pool", depth: 1.0, sunAltDeg: 75, sunAzDeg: 28, dispersion: 1.0 }, 1);
    bridge.updateBadge();
    assert.equal(doc.body.dataset.simBackend, "cpu");
    assert.equal(doc.body.dataset.simResolution, "128×128");
    assert.equal(doc.body.dataset.simStepMs, "1.750");
  });
});
