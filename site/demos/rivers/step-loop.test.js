import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createRiverStepLoop, renderRiverViewport } from "./step-loop.js";

describe("renderRiverViewport", () => {
  // Renders a synchronous frame updates readouts GPU badge and returns latest mesh version.
  it("renders a synchronous frame updates readouts badge and returns mesh version", () => {
    const calls = [];
    const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };
    const api = {
      renderFrame: (w, h) => {
        calls.push(["renderFrame", w, h]);
        return new Uint32Array([1, 2, 3]);
      },
    };
    const exec = {
      execute: (words, w, h) => calls.push(["execute", words.length, w, h]),
    };
    const readouts = { show: (txt) => calls.push(["readouts", txt]) };
    const gpuBridge = { updateBadge: (snap, ms) => calls.push(["badge", snap.id, ms]) };
    const snapshot = { id: "s1", readouts: new Float64Array(10) };

    const version = renderRiverViewport({
      canvas,
      profileCanvas: null,
      api,
      exec,
      snapshot,
      uploadedVersion: 1,
      dpr: 1,
      readouts,
      lastStepMs: 4.5,
      gpuBridge,
      computeCanvasDims: () => [400, 300],
      syncSceneAssets: () => 2,
    });

    assert.equal(version, 2);
    assert.equal(canvas.width, 400);
    assert.equal(canvas.height, 300);
    assert.ok(calls.some((c) => c[0] === "execute" && c[1] === 3));
    assert.ok(calls.some((c) => c[0] === "badge" && c[1] === "s1"));
  });
});

describe("createRiverStepLoop", () => {
  // Schedules steps when unpaused skips when paused and cancels cleanly on clear.
  it("schedules simulation steps when unpaused and cancels cleanly on clear", () => {
    const timers = new Map();
    let nextId = 1;
    let paused = false;
    let steps = 0;
    let draws = 0;
    const win = {
      setTimeout: (fn, ms) => {
        const id = nextId++;
        timers.set(id, { fn, ms });
        return id;
      },
      clearTimeout: (id) => timers.delete(id),
    };

    const loop = createRiverStepLoop({
      win,
      isPaced: false,
      stepDt: 0.06,
      intervalMs: 140,
      isPaused: () => paused,
      getSnapshot: () => ({ ok: true }),
      getBuildGen: () => 1,
      onStep: () => { steps += 1; },
      draw: () => { draws += 1; },
    });

    loop.schedule();
    assert.equal(timers.size, 1);
    const [[firstId, first]] = timers.entries();
    assert.equal(first.ms, 140);
    timers.delete(firstId);
    first.fn();
    assert.equal(steps, 1);
    assert.equal(draws, 1);
    assert.equal(timers.size, 1);

    paused = true;
    loop.clear();
    assert.equal(timers.size, 0);
    loop.schedule();
    assert.equal(timers.size, 0);
  });
});
