// Unit tests for site/demos/sea/worker-loop.js: worker ocean initialization
// and interpolated display-rate loop driver.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { FramePacer } from "../../js/frame-pacer.js";
import { initWorkerOceanState, startSeaWorkerLoop } from "./worker-loop.js";

describe("sea worker-loop helpers", () => {
  // Initializes worker ocean, uploads static meshes to primary and CPU executors, and wires state updates.
  it("initializes worker ocean uploads meshes and subscribes to state updates", async () => {
    const primaryExec = { name: "primary", meshUploads: 0 };
    const cpuExec = { name: "cpu", meshUploads: 0 };
    let initArgs = null;
    let lastEntry = null;
    let stateCb = null;
    const ocean = {
      isWorker: true,
      subscribed: false,
      init: async (opts) => {
        initArgs = opts;
        return { simTime: opts.settleSeconds, stepMs: 2.25 };
      },
      uploadMeshes: (ex) => { ex.meshUploads += 1; },
      onState: (fn) => {
        stateCb = fn;
        ocean.subscribed = true;
        return () => { ocean.subscribed = false; };
      },
    };

    const res = await initWorkerOceanState({
      ocean,
      state: { weatherWind: true },
      camera: { yaw: 0, pitch: 0.2, distance: 20, targetY: 0 },
      settleSeconds: 4.5,
      measureCanvas: () => [640, 360],
      exec: primaryExec,
      activeCpuExec: cpuExec,
      onStateEntry: (e) => { lastEntry = e; },
    });

    assert.equal(initArgs.width, 640);
    assert.equal(initArgs.height, 360);
    assert.equal(initArgs.weatherWind, true);
    assert.equal(res.simTime, 4.5);
    assert.equal(res.stepMs, 2.25);
    assert.equal(primaryExec.meshUploads, 1);
    assert.equal(cpuExec.meshUploads, 1);
    assert.equal(ocean.subscribed, true);
    stateCb({ simTime: 5.0 });
    assert.equal(lastEntry.simTime, 5.0);
    res.unsub();
    assert.equal(ocean.subscribed, false);
  });

  // Runs startSeaWorkerLoop, draws interpolated command buffers, and avoids duplicate redraws on identical samples.
  it("runs interpolated display loop and skips redundant samples", () => {
    const drawn = [];
    let startedLoopArgs = null;
    let rafCb = null;
    let now = 100;
    const sampleVal = { seq: 1, alpha: 0.5, commands: new Uint32Array([1, 2, 3]), curr: { stepMs: 1.5, encodeMs: 0.5 } };
    const ocean = {
      isWorker: true,
      sample: () => sampleVal,
      startLoop: async (opts) => { startedLoopArgs = opts; },
    };

    const loop = startSeaWorkerLoop({
      ocean,
      pacer: new FramePacer(),
      measureCanvas: () => [800, 450],
      scheduleFrame: (cb) => { rafCb = cb; return 1; },
      nowMs: () => now,
      isFrozen: () => false,
      draw: (cmds) => drawn.push(cmds),
    });

    assert.equal(startedLoopArgs.loopArgs.width, 800);
    rafCb(now);
    assert.equal(drawn.length, 1);
    // Identical seq & alpha does not trigger a redundant draw.
    now += 16;
    rafCb(now);
    assert.equal(drawn.length, 1);
    loop.stop();
  });
});
