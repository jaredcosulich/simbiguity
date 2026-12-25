// Unit tests for the Fluids GPU smoke config, adaptive budget tracker,
// path badge component, compare-pane controller, and session manager.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { formatSmokeBadge, updateFluidsPathBadge } from "./components/path-badge.js";
import {
  AUTO_FALLBACK_FRAMES,
  DEFAULT_GPU_NX,
  FALLBACK_GPU_NX,
  GPU_STEP_BUDGET_MS,
  copySnapshotCommands,
  createGpuBudgetTracker,
  resolveGpuSmokeConfig,
} from "./gpu-smoke-config.js";
import { createComparePaneController } from "./gpu-smoke-compare.js";
import { createGpuSmokeSessionManager } from "./gpu-smoke.js";

describe("resolveGpuSmokeConfig", () => {
  // Selects GPU 128-wide by default when WebGPU is available and falls back to CPU when forced or unavailable.
  it("resolves default GPU resolution and honors cpu override", () => {
    assert.deepEqual(
      resolveGpuSmokeConfig({ override: { mode: "auto", resolution: null, compare: false }, gpuAvailable: true }),
      { wantGpu: true, nx: DEFAULT_GPU_NX, explicitRes: false, compare: false },
    );
    assert.deepEqual(
      resolveGpuSmokeConfig({ override: { mode: "cpu", resolution: null, compare: true }, gpuAvailable: true }),
      { wantGpu: false, nx: DEFAULT_GPU_NX, explicitRes: false, compare: true },
    );
    assert.equal(resolveGpuSmokeConfig({ gpuAvailable: false }).wantGpu, false);
  });

  // Respects explicit URL resolution overrides and resolution picker 64 tier while ignoring out-of-range values.
  it("honors explicit URL and picker resolutions and ignores out of range sizes", () => {
    const urlRes = resolveGpuSmokeConfig({
      override: { mode: "auto", resolution: 64, compare: true },
      gpuAvailable: true,
    });
    assert.deepEqual(urlRes, { wantGpu: true, nx: 64, explicitRes: true, compare: true });

    const picker64 = resolveGpuSmokeConfig({
      override: { mode: "auto", resolution: null, compare: false },
      opts: { resolution: "64" },
      gpuAvailable: true,
    });
    assert.deepEqual(picker64, { wantGpu: true, nx: FALLBACK_GPU_NX, explicitRes: true, compare: false });

    const tooBig = resolveGpuSmokeConfig({
      override: { mode: "auto", resolution: 1024, compare: false },
      gpuAvailable: true,
    });
    assert.equal(tooBig.nx, DEFAULT_GPU_NX);
    assert.equal(tooBig.explicitRes, false);
  });
});

describe("createGpuBudgetTracker", () => {
  // Triggers adaptive downgrade only after consecutive over-budget p95 frames and resets on recovery or invalid inputs.
  it("tracks p95 over budget streak and resets cleanly", () => {
    const tracker = createGpuBudgetTracker({ budgetMs: GPU_STEP_BUDGET_MS, consecutiveLimit: 5, windowSize: 12 });
    assert.equal(tracker.record(NaN), false);
    assert.equal(tracker.record(0), false);
    assert.equal(tracker.p95(), null);

    // First 9 samples warm the window without counting toward fallback.
    for (let i = 0; i < 9; i++) assert.equal(tracker.record(9.0), false);
    assert.equal(tracker.consecutive(), 0);

    // 5 consecutive over-budget frames trigger fallback.
    for (let i = 0; i < 4; i++) assert.equal(tracker.record(9.0), false);
    assert.equal(tracker.record(9.0), true);
    assert.equal(tracker.shouldFallback(), true);
    assert.ok(tracker.p95() > GPU_STEP_BUDGET_MS);

    tracker.reset();
    assert.equal(tracker.consecutive(), 0);
    assert.equal(tracker.p95(), null);
    assert.equal(AUTO_FALLBACK_FRAMES, 60);
  });
});

describe("copySnapshotCommands", () => {
  // Returns an independent Uint32Array copy from either top-level commands or buffers.commands and handles nulls safely.
  it("copies command arrays defensively and returns null for empty snapshots", () => {
    assert.equal(copySnapshotCommands(null), null);
    assert.equal(copySnapshotCommands({}), null);

    const src = new Uint32Array([1, 2, 3, 4]);
    const copy1 = copySnapshotCommands({ commands: src });
    assert.deepEqual([...copy1], [1, 2, 3, 4]);
    src[0] = 99;
    assert.equal(copy1[0], 1);

    const raw = new Uint8Array(new Uint32Array([7, 8]).buffer);
    const copy2 = copySnapshotCommands({ buffers: { commands: raw } });
    assert.deepEqual([...copy2], [7, 8]);
  });
});

describe("formatSmokeBadge and updateFluidsPathBadge", () => {
  // Formats GPU, auto-scaled GPU, and CPU resolution labels and toggles badge, dataset, and compare-pane DOM state.
  it("formats path badges and updates badge dataset and compare grid visibility", () => {
    assert.equal(formatSmokeBadge({ backend: "gpu", dims: [128, 213, 128] }), "GPU 128×213×128");
    assert.equal(formatSmokeBadge({ backend: "gpu", dims: [64, 107, 64], autoScaled: true }), "GPU 64×107×64 (auto-scaled)");
    assert.equal(formatSmokeBadge({ backend: "cpu", dims: [24, 40, 24] }), "CPU 24×40×24");
    assert.equal(formatSmokeBadge({ backend: "cpu", dims: null }), "CPU 24×40×24");

    const badge = { hidden: false, textContent: "", dataset: {} };
    const pill = { textContent: "", dataset: {}, title: "" };
    const primaryLabel = { hidden: true, textContent: "" };
    const comparePane = { hidden: true };
    const classes = new Set();
    const grid = { classList: { toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)) } };
    const els = {
      "sim-badge": badge,
      "r-sim-path": pill,
      "view-grid": grid,
      "compare-primary-label": primaryLabel,
      "compare-pane": comparePane,
    };
    const doc = { body: { dataset: {} }, getElementById: (id) => els[id] ?? null };

    updateFluidsPathBadge(doc, {
      backend: "gpu",
      dims: [128, 213, 128],
      sharedDevice: true,
      stepMs: 3.2,
      compare: true,
      is3d: true,
    });
    assert.equal(badge.hidden, false);
    assert.equal(badge.textContent, "GPU 128×213×128");
    assert.equal(badge.dataset.backend, "gpu");
    assert.equal(doc.body.dataset.simBackend, "gpu");
    assert.equal(classes.has("comparing"), true);
    assert.equal(primaryLabel.hidden, false);
    assert.equal(comparePane.hidden, false);

    updateFluidsPathBadge(doc, {
      backend: "cpu",
      dims: [24, 40, 24],
      compare: true,
      is3d: false,
    });
    assert.equal(badge.hidden, true);
    assert.equal(classes.has("comparing"), false);
    assert.equal(comparePane.hidden, true);
  });
});

describe("createComparePaneController", () => {
  // Returns false cleanly when no compare canvas is provided and safely no-ops lifecycle calls.
  it("handles missing compare canvas and no-op lifecycle safely", async () => {
    const ctrl = createComparePaneController({ compareCanvas: null, fluids: null });
    assert.equal(await ctrl.start("candle", () => true), false);
    ctrl.advance(2);
    ctrl.orbit(1, 2);
    ctrl.zoom(0.9);
    ctrl.draw();
    ctrl.disposeRoom();
    ctrl.destroyAll();
  });
});

describe("createGpuSmokeSessionManager", () => {
  // Instantiates the GPU smoke session manager, verifies initial inactive state and safe no-op controls, and tears down cleanly.
  it("initializes inactive manager and handles safe lifecycle and control no-ops", () => {
    const mgr = createGpuSmokeSessionManager({
      doc: null,
      exec: { backend: "webgpu", execute() {}, uploadMesh() {} },
      viewCanvas: { hidden: false, width: 320, height: 240 },
      compareCanvas: null,
      presenter: { applyViewSize: () => [320, 240], measureViewDims: () => [320, 240] },
      pacer: null,
      controls: { paused: false },
      readouts: { show() {} },
      sceneCopy: { show() {} },
      tabs: { show() {} },
      fluids: null,
      isWorker: false,
      worker: null,
      onReady: () => {},
    });
    assert.equal(mgr.isActive(), false);
    assert.deepEqual(mgr.activeDims(), [DEFAULT_GPU_NX, 213, DEFAULT_GPU_NX]);
    mgr.orbit(5, -2);
    mgr.zoom(0.9);
    mgr.handleResize();
    mgr.drawIfPaused();
    mgr.dispose();
    mgr.destroyAll();
  });
});
