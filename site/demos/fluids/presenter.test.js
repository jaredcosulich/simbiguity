// Unit tests for site/demos/fluids/presenter.js and site/demos/fluids/runtime.js:
// RGBA pixel blitting, paced software WebGL2 execution, worker/main-thread
// build and warm-up flows, and input/resize routing.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { FramePacer } from "../../js/frame-pacer.js";
import { blitRgba, createFluidsPresenter } from "./presenter.js";
import { createFluidsRuntime } from "./runtime.js";

describe("blitRgba and createFluidsPresenter", () => {
  // Blits valid RGBA buffers to a 2D canvas and safely ignores empty or zero-sized buffers.
  it("blits RGBA pixel buffers and ignores empty inputs", () => {
    const draws = [];
    const origImageData = globalThis.ImageData;
    globalThis.ImageData = class FakeImageData {
      constructor(data, width, height) {
        this.data = data;
        this.width = width;
        this.height = height;
      }
    };
    try {
      const canvas = {
        width: 0,
        height: 0,
        getContext: () => ({
          putImageData: (img, x, y) => draws.push({ w: img.width, h: img.height, len: img.data.length, x, y }),
        }),
      };
      blitRgba(canvas, null, 4, 4);
      blitRgba(canvas, new Uint8Array(16), 0, 4);
      assert.equal(draws.length, 0);

      blitRgba(canvas, new Uint8Array(2 * 2 * 4).fill(200), 2, 2);
      assert.equal(canvas.width, 2);
      assert.equal(canvas.height, 2);
      assert.deepEqual(draws, [{ w: 2, h: 2, len: 16, x: 0, y: 0 }]);
    } finally {
      globalThis.ImageData = origImageData;
    }
  });

  // Presents 3D room snapshots synchronously on first paint, paces ongoing software frames, and draws main-thread sessions.
  it("presents room snapshots with sync first paint and paced software frames", async () => {
    const viewCanvas = { clientWidth: 640, clientHeight: 400, width: 0, height: 0 };
    const tankCanvas = { width: 0, height: 0, getContext: () => ({ putImageData: () => {} }) };
    const calls = { flush: 0, vol: 0, exec: 0, paced: 0, readouts: [] };
    let finishPaced = null;
    const exec = {
      uploadVolume: () => { calls.vol += 1; },
      execute: () => { calls.exec += 1; },
      executePaced: () => {
        calls.paced += 1;
        return new Promise((r) => { finishPaced = r; });
      },
    };
    const presenter = createFluidsPresenter({
      viewCanvas,
      tankCanvas,
      exec,
      worker: { flushGpuAssets: () => { calls.flush += 1; } },
      readouts: { show: (t) => calls.readouts.push(t) },
      softwareRenderer: true,
      getView: () => "candle",
      getDye0: () => null,
      getDpr: () => 1,
    });

    assert.equal(presenter.presentWorkerSnapshot(null), null);
    assert.equal(presenter.presentWorkerSnapshot({ empty: true }), null);

    const snap = {
      stepMs: 4.5,
      iterations: 6,
      volumeDims: [4, 4, 4],
      buffers: { volume: new Uint8Array(64) },
      commands: new Uint32Array([1, 2]),
      readouts: { time: 1.0, iterations: 6, fastest: 0.4, smoke: 0.5, divergence: 1e-4 },
    };

    assert.equal(presenter.presentWorkerSnapshot(snap, { sync: true }), true);
    assert.equal(calls.exec, 1);
    assert.equal(calls.paced, 0);
    assert.equal(calls.vol, 1);
    assert.equal(presenter.getLastStepMs(), 4.5);

    const p = presenter.presentWorkerSnapshot(snap);
    assert.equal(calls.paced, 1);
    assert.equal(presenter.isDrawInFlight(), true);
    assert.equal(presenter.presentWorkerSnapshot(snap), null);
    finishPaced();
    await p;
    assert.equal(presenter.isDrawInFlight(), false);

    presenter.drawMain({
      volumeDims: () => [4, 4, 4],
      volume: () => new Uint8Array(64),
      frame: () => new Uint32Array([3]),
      readouts: () => snap.readouts,
      lastIterations: () => 4,
    });
    assert.equal(calls.exec, 2);

    // 3D liquid surface snapshots carry commands (ReplaceMesh) without a 3D smoke volume.
    presenter.drawMain({
      gridDims: () => [12, 10, 12],
      frame: () => new Uint32Array([4]),
      readouts: () => snap.readouts,
      lastIterations: () => 3,
    });
    assert.equal(calls.exec, 3);
    assert.equal(calls.vol, 3);
  });
});

describe("createFluidsRuntime", () => {
  // Runs worker session build with chunked warm-up, frame loop consumption, and input routing.
  it("builds worker fluids sessions with warm-up and routes user inputs", async () => {
    const cmds = [];
    const inputs = [];
    const ready = [];
    const rafs = [];
    let latestSnap = { seq: 1, stepMs: 3.1, encodeMs: 0.5, readouts: { time: 0.5 } };
    const worker = {
      resetGpuAssets: () => cmds.push("resetGpuAssets"),
      clearState: () => cmds.push("clearState"),
      stopLoop: async () => cmds.push("stopLoop"),
      startLoop: async () => cmds.push("startLoop"),
      onState: (fn) => {
        fn({ stepMs: 3.1 });
        return () => cmds.push("unsub");
      },
      latest: () => latestSnap,
      sendInput: (inp) => inputs.push(inp),
      cmd: async (op, args) => {
        cmds.push(op);
        return { dt: 1 / 30, stepMs: 3.0, iterations: 5, readouts: { time: 0.5, smoke: 1.0 }, args };
      },
    };
    const state = { view: "candle", warm: 0.5, swirl: false };
    const opts = { resolution: "standard", solver: "mg", debugBand: false };
    const presenter = {
      measureViewDims: () => [640, 400],
      resetMetrics: () => {},
      setLastStepMs: () => {},
      getLastStepMs: () => 3.0,
      updateReadoutsFrom: () => {},
      presentWorkerSnapshot: () => true,
      drawMain: () => {},
    };
    const runtime = createFluidsRuntime({
      fluids: null,
      isWorker: true,
      worker,
      exec: {},
      pacer: new FramePacer({ budgetMs: 1000 / 60 }),
      presenter,
      viewCanvas: { hidden: false, width: 320, height: 240 },
      tankCanvas: { hidden: true },
      tabs: { show: () => {} },
      sceneCopy: { show: () => {} },
      controls: { paused: false },
      getState: () => state,
      getOpts: () => opts,
      setDye0: () => {},
      onReady: (v) => ready.push(v),
      loopOpts: { raf: (cb) => rafs.push(cb), now: () => 100 },
    });

    await runtime.build();
    assert.ok(cmds.includes("create"));
    assert.ok(cmds.includes("advance"));
    assert.ok(cmds.includes("startLoop"));
    assert.equal(ready.at(-1), true);

    // One rAF tick consumes latest worker snapshot once and ignores duplicate seq.
    rafs.shift()(116);
    latestSnap = { seq: 1, stepMs: 3.1 };
    rafs.shift()(132);

    runtime.swirl();
    runtime.setPaused(true);
    runtime.cameraTarget().orbit(4, -2);
    runtime.cameraTarget().zoom(1.1);
    runtime.dropTarget().drop(0.4);
    runtime.handleResize();
    assert.ok(inputs.some((i) => i.swirl === 0.3));
    assert.ok(inputs.some((i) => i.paused === true));
    assert.ok(inputs.some((i) => i.dYawDeg === 4));
    assert.ok(inputs.some((i) => i.zoomFactor === 1.1));
    assert.ok(inputs.some((i) => i.drop === 0.4));
    assert.ok(inputs.some((i) => i.width === 640));

    runtime.stopLoops();
    assert.ok(cmds.includes("unsub"));
  });

  // Runs main-thread fallback session build, stepping, and teardown cleanly.
  it("builds and steps main-thread fallback fluids sessions", async () => {
    const rafs = [];
    let clock = 0;
    let advanced = 0;
    let freed = 0;
    const sim = {
      meshes: () => [{ id: 0, vertices: new Float32Array(3), indices: new Uint32Array(3) }],
      readouts: () => ({ time: 0, smoke: 1.0 }),
      lastIterations: () => 2,
      dt: () => 1 / 60,
      advance: (n) => { advanced += n; },
      orbit: () => {},
      zoom: () => {},
      swirl: () => {},
      setDebug: () => {},
      free: () => { freed += 1; },
    };
    const runtime = createFluidsRuntime({
      fluids: { room: () => sim, tank: () => sim, pool: () => sim },
      isWorker: false,
      worker: null,
      exec: { uploadMesh: () => {} },
      pacer: new FramePacer({ budgetMs: 1000 / 60 }),
      presenter: {
        measureViewDims: () => [640, 400],
        resetMetrics: () => {},
        setLastStepMs: () => {},
        getLastStepMs: () => 1.0,
        updateReadoutsFrom: () => {},
        presentWorkerSnapshot: () => true,
        drawMain: () => {},
      },
      viewCanvas: { hidden: false, width: 640, height: 400 },
      tankCanvas: { hidden: true },
      tabs: { show: () => {} },
      sceneCopy: { show: () => {} },
      controls: { paused: false },
      getState: () => ({ view: "candle", warm: 0, swirl: false }),
      getOpts: () => ({ resolution: "standard", solver: "mg", debugBand: false }),
      setDye0: () => {},
      onReady: () => {},
      now: () => clock,
      loopOpts: { raf: (cb) => rafs.push(cb), now: () => clock },
    });

    await runtime.build();
    // First rAF initializes lastTs; second rAF at 20 ms (> 1/60 s) advances 1 step.
    rafs.shift()(0);
    clock = 20;
    rafs.shift()(20);
    assert.equal(advanced, 1);
    await runtime.build();
    assert.equal(freed, 1);
    runtime.stopLoops();
  });

  // Builds cylinder wake tank sessions on main thread and worker and forwards live Re updates and Strouhal readouts.
  it("builds cylinder wake sessions and updates Reynolds number and Strouhal readouts", async () => {
    const shown = [];
    const calls = [];
    const sim = {
      draw: () => calls.push("draw"),
      readouts: () => ({ time: 4.0, iterations: 6, divergence: 1e-7, smoke: 0.5, fastest: 0.3 }),
      lastIterations: () => 6,
      dt: () => 1 / 100,
      advance: () => {},
      setReynolds: (re) => calls.push(["setReynolds", re]),
      strouhal: () => 0.165,
      williamsonStrouhal: () => 0.164335,
      free: () => {},
    };
    const presenter = createFluidsPresenter({
      viewCanvas: { clientWidth: 640, clientHeight: 400, width: 0, height: 0 },
      tankCanvas: { width: 0, height: 0, getContext: () => ({ putImageData: () => {} }) },
      exec: {},
      worker: null,
      readouts: { show: (t) => shown.push(t) },
      getView: () => "tank",
      getTankOpts: () => ({ preset: "cylinder", re: 100 }),
      getDye0: () => null,
    });
    const runtime = createFluidsRuntime({
      fluids: {
        cylinderWake: (opts) => { calls.push(["cylinderWake", opts]); return sim; },
      },
      isWorker: false,
      worker: null,
      exec: {},
      pacer: new FramePacer({ budgetMs: 1000 / 60 }),
      presenter,
      viewCanvas: { hidden: false, width: 640, height: 400 },
      tankCanvas: { hidden: true },
      tabs: { show: () => {} },
      sceneCopy: { show: () => {} },
      controls: { paused: true },
      getState: () => ({ view: "tank", warm: 0, swirl: false }),
      getOpts: () => ({ resolution: "standard", solver: "multigrid", debugBand: false }),
      getTankOpts: () => ({ preset: "cylinder", re: 100 }),
      setDye0: () => {},
      onReady: () => {},
      loopOpts: { raf: () => {}, now: () => 0 },
    });

    await runtime.build();
    assert.deepEqual(calls[0], ["cylinderWake", { scale: 1, preconditioner: "multigrid", re: 100 }]);
    assert.equal(shown.at(-1).strouhal, "0.165");
    assert.equal(shown.at(-1).williamson, "0.164");
    runtime.setReynolds(150);
    assert.ok(calls.some((c) => Array.isArray(c) && c[0] === "setReynolds" && c[1] === 150));
    runtime.stopLoops();
  });
});
