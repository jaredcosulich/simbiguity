// Unit tests for site/demos/gaits/paddock-worker.js: worker paddock sizing,
// rebuild, soft-change routing, stepping, and display-rate loop wiring.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { FramePacer } from "../../js/frame-pacer.js";
import {
  applyWorkerPaddockSoftChange,
  paddockEntrySize,
  rebuildWorkerPaddock,
  startWorkerPaddockLoop,
  stepWorkerPaddock,
} from "./paddock-worker.js";

describe("paddock-worker helpers", () => {
  // Measures canvas entry dimensions cleanly and falls back to default size when missing.
  it("computes paddock entry dimensions and defaults when entry is null", () => {
    assert.deepEqual(paddockEntrySize(null), [960, 410]);
    const [w, h] = paddockEntrySize({ canvas: { clientWidth: 800, clientHeight: 400 }, backingScale: 1 });
    assert.equal(w, 800);
    assert.equal(h, 400);
  });

  // Rebuilds a worker paddock, routes playing vs paused soft changes, steps, and starts live loop.
  it("rebuilds routes soft changes steps and starts worker paddock loop", async () => {
    const calls = [];
    let stateCb = null;
    const fakeSim = {
      isWorker: true,
      init: async (opts) => { calls.push(["init", opts]); return { commands: new Uint32Array([1]), readouts: { time: 2.6 } }; },
      onState: (fn) => { stateCb = fn; return () => calls.push(["unsub"]); },
      sendInput: (inp, opts) => calls.push(["sendInput", inp, opts]),
      update: async (patch) => { calls.push(["update", patch]); return { commands: new Uint32Array([2]), readouts: { time: 3.5 } }; },
      advance: async (dt, extra) => { calls.push(["advance", dt, extra]); return { commands: new Uint32Array([3]), readouts: { time: 3.6 } }; },
      startLoop: async (opts) => calls.push(["startLoop", opts]),
      sample: () => ({ seq: 1, alpha: 1, commands: new Uint32Array([4]), curr: { stepMs: 1, encodeMs: 0.5, readouts: { time: 3.7 } } }),
    };
    const api = { paddock: (opts) => { calls.push(["paddock", opts]); return fakeSim; } };
    const entry = {
      canvas: { clientWidth: 640, clientHeight: 320 },
      backingScale: 1,
      exec: { executePaced: async () => calls.push(["execPaced"]) },
    };
    const state = { panel: "horse", terrain: "flat", seed: 42, speed: 2.5, gait: "auto", follow: true, cam: "side", slowmo: true };

    const passive = [];
    const built = await rebuildWorkerPaddock({
      api,
      entry,
      panel: "horse",
      state,
      warmup: 2.6,
      onPassiveState: (item) => passive.push(item),
    });
    assert.equal(built.sim, fakeSim);
    stateCb({ commands: new Uint32Array([9]) });
    assert.equal(passive.length, 1);

    const draws = [];
    const drawActive = async (cmds, snap) => draws.push([cmds, snap]);
    applyWorkerPaddockSoftChange({ active: fakeSim, entry, state, opts: { terrainChanged: true }, playing: true, drawActive });
    assert.ok(calls.some((c) => c[0] === "sendInput" && c[1].slowmo === true));

    applyWorkerPaddockSoftChange({ active: fakeSim, entry, state, opts: { camChanged: false }, playing: false, drawActive });
    await new Promise((r) => setTimeout(r, 0));
    assert.ok(calls.some((c) => c[0] === "update" && c[1].advanceSec === 0.9));

    await stepWorkerPaddock({ active: fakeSim, entry, state, elapsedSec: 0.04, drawActive });
    assert.ok(calls.some((c) => c[0] === "advance" && Math.abs(c[1] - 0.01) < 1e-9));

    const origRaf = globalThis.requestAnimationFrame;
    const origCancel = globalThis.cancelAnimationFrame;
    let rafCb = null;
    globalThis.requestAnimationFrame = (cb) => { rafCb = cb; return 1; };
    globalThis.cancelAnimationFrame = () => {};
    try {
      const loop = startWorkerPaddockLoop({
        active: fakeSim,
        activePanel: "horse",
        entry,
        state,
        pacer: new FramePacer(),
        syncResources: () => calls.push(["syncResources"]),
        syncReadouts: () => calls.push(["syncReadouts"]),
        isPlaying: () => true,
        isDrawInFlight: () => false,
        setDrawInFlight: () => {},
      });
      if (rafCb) rafCb(16);
      await new Promise((r) => setTimeout(r, 0));
      loop.stop();
      assert.ok(calls.some((c) => c[0] === "startLoop"));
      assert.ok(calls.some((c) => c[0] === "execPaced"));
    } finally {
      globalThis.requestAnimationFrame = origRaf;
      globalThis.cancelAnimationFrame = origCancel;
    }
  });
});
