import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { createRiversGpuBridge, upsampleRiverSnapshotToRgba32f } from "./gpu-compute.js";

describe("upsampleRiverSnapshotToRgba32f", () => {
  // Bilinearly upsamples depth, momentum, and bed elevation while clamping negative depth and tracking bed bounds.
  it("upsamples shallow-water snapshot into RGBA32F state and computes bed bounds", () => {
    const snap = {
      width: 2,
      height: 2,
      depth: new Float64Array([1.0, 2.0, -0.5, 3.0]),
      vx: new Float64Array([2.0, 2.0, 2.0, 2.0]),
      vz: new Float64Array([0.5, 0.5, 0.5, 0.5]),
      bed: new Float64Array([0.0, 4.0, 2.0, 6.0]),
    };
    const { rgba32f, minBed, maxBed } = upsampleRiverSnapshotToRgba32f(snap, 3, 3);
    assert.equal(rgba32f.length, 3 * 3 * 4);
    assert.equal(minBed, 0.0);
    assert.equal(maxBed, 6.0);
    // Corner (0,0): h=1, hu=2, hv=0.5, bed=0
    assert.equal(rgba32f[0], 1.0);
    assert.equal(rgba32f[1], 2.0);
    assert.equal(rgba32f[2], 0.5);
    assert.equal(rgba32f[3], 0.0);
    // Bottom-left corner (0,2): raw depth=-0.5 clamped to 0
    const bl = (2 * 3 + 0) * 4;
    assert.equal(rgba32f[bl], 0.0);
    assert.equal(rgba32f[bl + 3], 2.0);
  });
});

function createEventLog() {
  const entries = [];
  return {
    record(entry) { entries.push(entry); },
    entries() { return entries.slice(); },
  };
}

describe("createRiversGpuBridge", () => {
  // Updates DOM sim-path and grid readouts and responds to grid-selector dropdown changes.
  it("updates river badges and handles CPU and GPU grid selector changes", () => {
    const listeners = {};
    const els = {
      "r-sim-path": { textContent: "", dataset: {}, title: "" },
      "r-grid": { textContent: "" },
      "gpu-grid": {
        value: "gpu-512",
        addEventListener(type, fn) { listeners[type] = fn; },
      },
    };
    const doc = { body: { dataset: {} }, getElementById: (id) => els[id] ?? null };
    const win = { location: { search: "", hash: "#res=512" } };
    const log = createEventLog();

    const bridge = createRiversGpuBridge({
      doc,
      win,
      exec: { backend: "webgl2" },
      gpuCtx: null,
      onAfterSync: (reSync) => log.record(["afterSync", reSync]),
      onCpuSelected: () => log.record(["cpuSelected"]),
    });

    const snap = { width: 64, height: 48, cellSize: 1.0, depth: new Float64Array(4), bed: new Float64Array(4) };
    bridge.syncFromSnapshot(snap, { scene: "dam-break", manningN: 0.03, rain: 0, overlay: "depth" }, 1.2);
    assert.equal(doc.body.dataset.simBackend, "cpu");
    assert.equal(els["r-grid"].textContent, "64×48 CPU ref");

    els["gpu-grid"].value = "cpu";
    listeners.change();
    els["gpu-grid"].value = "gpu-1024";
    listeners.change();
    assert.deepEqual(log.entries(), [["cpuSelected"], ["afterSync", true]]);
    bridge.dispose();
  });
});
