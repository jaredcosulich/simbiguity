// Unit tests for lightning incremental leader growth, worker presentation,
// controller orchestration, and main-thread per-frame timing budget.

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { instantiate } from "../../js/engines/bridge.js";
import { createLightningAdapter } from "../../js/engines/worker-adapter-lightning.js";
import { TransferPool } from "../../js/engines/worker-protocol.js";
import { DEFAULT_GROWTH_STEPS_PER_FRAME, StormAnimator } from "./animator.js";
import { createLightningController, yieldTask } from "./controller.js";
import { createIncrementalLeaderDriver } from "./incremental-driver.js";
import {
  bindViewportResize,
  computeCanvasDims,
  createLightningWorkerPresenter,
} from "./worker-presenter.js";

const PKG_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "pkg");

function makeRafHarness() {
  const queue = new Map();
  let nextId = 1;
  return {
    queue,
    requestFrame: (cb) => {
      const id = nextId++;
      queue.set(id, cb);
      return id;
    },
    cancelFrame: (id) => {
      queue.delete(id);
    },
    async flushFrame(ts = 16) {
      const entries = Array.from(queue.entries());
      queue.clear();
      for (const [, cb] of entries) cb(ts);
      await Promise.resolve();
      await Promise.resolve();
    },
  };
}

describe("createIncrementalLeaderDriver", () => {
  // Advances stepGrowth across multiple animation frames, tracks frame count, and cancels stale generations cleanly.
  it("pumps incremental growth across frames and cancels stale runs", async () => {
    const raf = makeRafHarness();
    const statuses = [];
    const progress = [];
    let completed = null;
    let finishedScene = null;
    const driver = createIncrementalLeaderDriver({
      requestFrame: raf.requestFrame,
      cancelFrame: raf.cancelFrame,
      onStatus: (s) => statuses.push(s),
    });

    let calls = 0;
    driver.start("storm", {
      stepsPerFrame: 12,
      stepGrowth: async (steps) => {
        calls += 1;
        assert.equal(steps, 12);
        return { done: calls >= 3, stepMs: 1.5, readouts: { thunderDelayS: 2.0, thunderDurationS: 0.6 } };
      },
      onProgress: (r) => progress.push(r),
      onComplete: (r) => { completed = r; },
      onFinish: (scene) => { finishedScene = scene; },
    });

    assert.equal(driver.isActive(), true);
    assert.ok(statuses[0].includes("growing incrementally"));
    await raf.flushFrame(16);
    assert.equal(driver.lastGrowthFrames(), 1);
    assert.equal(completed, null);
    await raf.flushFrame(32);
    assert.equal(driver.lastGrowthFrames(), 2);
    await raf.flushFrame(48);
    assert.equal(driver.lastGrowthFrames(), 3);
    assert.equal(completed.done, true);
    assert.equal(finishedScene, "storm");
    assert.equal(driver.isActive(), false);

    // Starting and stopping immediately cancels any pending frame callback.
    let staleCalls = 0;
    driver.start("rod", {
      stepGrowth: () => {
        staleCalls += 1;
        return { done: false };
      },
    });
    assert.equal(driver.isActive(), true);
    driver.stop();
    assert.equal(driver.isActive(), false);
    await raf.flushFrame(64);
    assert.equal(staleCalls, 0);
  });
});

describe("StormAnimator incremental strike", () => {
  // Target acceptance test lightning_main_thread_ms_per_frame: drives real simbiguity_lightning_wasm incremental leader growth through createLightningAdapter + StormAnimator + createLightningWorkerPresenter and pins main-thread per-frame dispatch + presentation cost <= 4 ms.
  it("lightning_main_thread_ms_per_frame", async () => {
    const wasmBytes = await readFile(path.join(PKG_DIR, "simbiguity_lightning_wasm.wasm"));
    const { exports } = await instantiate(wasmBytes);
    const adapter = createLightningAdapter(exports, new TransferPool(4), () => performance.now());

    // Simulate off-thread worker execution: stepGrowth runs on the worker thread;
    // main thread only dispatches the frame and presents the returned snapshot.
    const initSnap = adapter.handleCmd(
      "createScene",
      { scene: "storm", eta: 2.0, seed: 42, incremental: true, width: 320, height: 200 },
      [],
    );
    assert.equal(initSnap.growthDone, false);

    const canvas = { clientWidth: 320, clientHeight: 200, width: 0, height: 0 };
    let executedFrames = 0;
    const exec = {
      uploadVolume() {},
      uploadMesh() {},
      uploadTexture() {},
      execute(cmds) {
        if (cmds && cmds.length > 0) executedFrames += 1;
      },
    };
    const presenter = createLightningWorkerPresenter({
      canvas,
      exec,
      worker: { flushGpuAssets() {} },
      readouts: { show() {} },
      softwareRenderer: false,
      getScene: () => "storm",
      getDpr: () => 1,
    });
    const unpackSnap = (raw) => ({
      ...raw,
      commands: raw.buffers?.commands ?? raw.commands ?? null,
    });
    presenter.present(unpackSnap(initSnap), { sync: true });

    const raf = makeRafHarness();
    let clock = 1000;
    const leaderStarts = [];
    const anim = new StormAnimator({
      onTick: () => {},
      onLeaderStart: (t) => leaderStarts.push(t),
      onStatus: () => {},
      playThunder: () => true,
      now: () => clock,
      requestFrame: raf.requestFrame,
      cancelFrame: raf.cancelFrame,
      setTimer: () => 1,
      clearTimer: () => {},
    });

    assert.equal(DEFAULT_GROWTH_STEPS_PER_FRAME, 16);
    // Pre-step the real worker snapshots off the main thread so we measure the
    // real main-thread rAF dispatch + presenter replay cost per growth frame.
    const workerFrames = [];
    let guard = 0;
    while (guard < 200) {
      const snap = unpackSnap(
        adapter.handleCmd(
          "stepGrowth",
          { steps: DEFAULT_GROWTH_STEPS_PER_FRAME, width: 320, height: 200 },
          [],
        ),
      );
      workerFrames.push(snap);
      guard += 1;
      if (snap.growthDone) break;
    }
    assert.ok(workerFrames.length >= 2, `expected multi-frame incremental growth, got ${workerFrames.length}`);
    assert.equal(workerFrames.at(-1).growthDone, true);
    assert.ok(workerFrames.at(-1).segmentCount > 0);

    let frameIdx = 0;
    let completed = false;
    const mainThreadCostsMs = [];

    anim.startIncrementalStrike("storm", {
      stepsPerFrame: DEFAULT_GROWTH_STEPS_PER_FRAME,
      stepGrowth: async () => {
        const snap = workerFrames[Math.min(frameIdx++, workerFrames.length - 1)];
        presenter.present(snap);
        return { done: Boolean(snap.growthDone), readouts: snap.readouts, stepMs: snap.stepMs };
      },
      onComplete: () => { completed = true; },
    });

    for (let i = 0; i < workerFrames.length; i++) {
      clock += 16.67;
      const t0 = performance.now();
      await raf.flushFrame(clock);
      mainThreadCostsMs.push(performance.now() - t0);
    }

    assert.equal(completed, true);
    assert.equal(anim.lastGrowthFrames, workerFrames.length);
    assert.equal(anim.lastLeaderStart, 0);
    assert.equal(anim.isFlashing(), true);
    assert.equal(leaderStarts.length, 1);
    assert.equal(executedFrames, workerFrames.length + 1);
    const sorted = mainThreadCostsMs.slice().sort((a, b) => a - b);
    const p95MainMs = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))];
    assert.ok(
      p95MainMs <= 4.0,
      `expected main-thread p95 <= 4 ms across ${workerFrames.length} real WASM frames, got ${p95MainMs.toFixed(3)} ms`,
    );
    anim.dispose();
    adapter.dispose();
  });
});

describe("worker-presenter and controller", () => {
  // Computes clamped canvas dimensions, presents worker snapshots with software pacing vs sync first paint, and observes resize.
  it("presents lightning worker snapshots with sync first paint and paced software frames", async () => {
    assert.deepEqual(computeCanvasDims({ clientWidth: 1200, clientHeight: 800 }, 2), [960, 640]);
    assert.deepEqual(computeCanvasDims({ clientWidth: 100, clientHeight: 80 }, 1), [320, 240]);

    const canvas = { clientWidth: 640, clientHeight: 400, width: 0, height: 0 };
    const calls = { volumes: 0, flush: 0, exec: 0, paced: 0, readouts: [] };
    let resolvePaced = null;
    const exec = {
      uploadVolume: () => { calls.volumes += 1; },
      execute: () => { calls.exec += 1; },
      executePaced: () => {
        calls.paced += 1;
        return new Promise((r) => { resolvePaced = r; });
      },
    };
    const presenter = createLightningWorkerPresenter({
      canvas,
      exec,
      worker: { flushGpuAssets: () => { calls.flush += 1; } },
      readouts: { show: (t) => calls.readouts.push(t) },
      softwareRenderer: true,
      getScene: () => "storm",
      getDpr: () => 1,
    });

    assert.equal(presenter.present(null), null);
    assert.equal(presenter.present({ empty: true }), null);

    const snap = {
      stepMs: 3.2,
      cloudVolume: { size: 4 },
      buffers: { cloudVolume: new Uint8Array(64) },
      commands: new Uint32Array([1, 2]),
      readouts: {
        eta: 2, segmentCount: 20, mainChannelSegments: 10, strikeX: 0, strikeY: 0,
        contacted: true, struckStructureId: 0, fractalDimension: 1.4, fractalR2: 0.99,
        thunderDelayS: 3, thunderDurationS: 1, houseProtected: true, totalStrikes: 1,
        primaryTargetHits: 1, rodHeight: 18, sphereRadius: 45, fractalDimension3d: 1.5,
      },
    };

    // Sync first paint executes immediately without waiting on executePaced.
    assert.equal(presenter.present(snap, { sync: true }), true);
    assert.equal(calls.volumes, 1);
    assert.equal(calls.exec, 1);
    assert.equal(calls.paced, 0);
    assert.equal(presenter.getLastElapsedMs(), 3.2);

    // Ongoing frame on software renderer uses executePaced and drops overlapping frames while in flight.
    const p = presenter.present(snap);
    assert.equal(calls.paced, 1);
    assert.equal(presenter.isDrawInFlight(), true);
    assert.equal(presenter.present(snap), null);
    resolvePaced();
    await p;
    assert.equal(presenter.isDrawInFlight(), false);

    // bindViewportResize tolerates missing ResizeObserver cleanly.
    bindViewportResize(canvas, () => {}, () => true);
    await yieldTask();
  });

  // Routes createLightningController build, incremental strike, params, batch, view flags, orbit, zoom, and resize across worker and main modes.
  it("orchestrates lightning controller actions across worker and main paths", async () => {
    const cmds = [];
    const snap = {
      growthDone: true,
      stepMs: 2.0,
      readouts: { eta: 2, segmentCount: 10, mainChannelSegments: 5, contacted: true },
    };
    let state = {
      scene: "storm", eta: 2.0, seed: 42, rodHeight: 18, sphereRadius: 45,
      listenerDist: 1029, showSphere: false, showField: false, batch: 0, grow: true,
    };
    const readyLog = [];
    const presented = [];
    const raf = makeRafHarness();
    const controller = createLightningController({
      api: {
        isWorker: true,
        worker: {
          resetGpuAssets: () => cmds.push("resetGpuAssets"),
          cmd: async (op, args) => {
            cmds.push(op);
            return { ...snap, growthDone: op === "stepGrowth", args };
          },
        },
      },
      viewport: null,
      presenter: {
        measureDims: () => [640, 400],
        present: (s) => presented.push(s),
        setLastElapsedMs: () => {},
        getLastElapsedMs: () => 2.0,
      },
      readouts: { show: () => {} },
      tabs: { show: () => {} },
      sceneCopy: { show: () => {} },
      controls: { sync: () => {} },
      getState: () => state,
      setState: (next) => { state = next; return state; },
      syncUrl: () => {},
      onReady: (v) => readyLog.push(v),
      yieldFn: async () => {},
    });
    const anim = new StormAnimator({
      onTick: controller.onTick,
      onLeaderStart: controller.onLeaderStart,
      onStatus: () => {},
      playThunder: () => true,
      requestFrame: raf.requestFrame,
      cancelFrame: raf.cancelFrame,
      setTimer: () => 1,
      clearTimer: () => {},
    });
    controller.attachAnimator(anim);

    await controller.build();
    assert.ok(cmds.includes("createScene"));
    assert.equal(controller.hasSnapshot(), true);
    await raf.flushFrame(16);
    assert.ok(cmds.includes("stepGrowth"));
    assert.ok(controller.consumePendingRender() !== null);
    assert.equal(readyLog.at(-1), true);

    await controller.applyParams({ eta: 2.5 }, true);
    await controller.triggerNewStrike();
    await controller.runBatch(5);
    await controller.toggleViewFlag({ showField: true });
    controller.cameraTarget().orbit(5, -2);
    controller.cameraTarget().zoom(1.1);
    controller.handleResize(800, 500);
    await Promise.resolve();
    assert.ok(cmds.includes("setParams"));
    assert.ok(cmds.includes("beginStrike"));
    assert.ok(cmds.includes("runBatch"));
    assert.ok(cmds.includes("setViewFlags"));
    assert.ok(cmds.includes("orbit"));
    assert.ok(cmds.includes("zoom"));
    assert.ok(cmds.includes("encode"));
    anim.dispose();
  });
});
