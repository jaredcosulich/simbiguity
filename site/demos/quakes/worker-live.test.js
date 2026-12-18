// Unit tests for site/demos/quakes/live-loop.js and worker-scene-actions.js.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { FramePacer } from "../../js/frame-pacer.js";
import { createQuakesLiveLoop } from "./live-loop.js";
import {
  handleTerrainPickWorker,
  stepAnimationFrameWorker,
  stepInitialSceneWorker,
} from "./worker-scene-actions.js";

function makeFakeWorkerEngine() {
  const calls = [];
  const snap = (scene, timeS = 10, windowS = 45) => ({
    scene,
    gridWidth: 40,
    gridHeight: 40,
    readouts: { timeS, windowS, trueX: 2, trueY: -3 },
  });
  return {
    isWorker: true,
    calls,
    setTimeScale: async (s) => { calls.push(["setTimeScale", s]); },
    setVisualGain: async (g) => { calls.push(["setVisualGain", g]); },
    createScene: async (opts) => { calls.push(["createScene", opts]); return snap(opts.scene); },
    triggerQuake: async (x, y, m) => { calls.push(["triggerQuake", x, y, m]); return snap("trig"); },
    setStation: async (i, x, y) => { calls.push(["setStation", i, x, y]); return snap("station"); },
    step: async (n, dt) => { calls.push(["step", n, dt]); return snap("stepped"); },
    sample: () => ({ seq: 1, alpha: 1, commands: new Uint32Array([1, 2]), curr: { stepMs: 2, encodeMs: 1, meta: { ok: true } } }),
    unpackEntry: () => ({ readouts: { timeS: 12 } }),
    startLoop: async (opts) => { calls.push(["startLoop", opts]); },
    stopLoop: async () => { calls.push(["stopLoop"]); },
  };
}

describe("quakes worker-scene-actions", () => {
  // Runs initial scene creation and pre-stepping across all five scenes in worker mode.
  it("initializes and presteps all five quakes scenes asynchronously", async () => {
    for (const scene of ["block", "ofc", "triangulate", "waves", "town"]) {
      const eng = makeFakeWorkerEngine();
      const res = await stepInitialSceneWorker(eng, {
        scene, blocks: 5, speed: 0.2, alpha: 0.2, magnitude: 6.5, seed: 42,
        epiX: 1, epiY: 2, steps: 0, timeScale: 0.5, visualGain: 1.0,
      });
      assert.equal(res.scene, "stepped");
      assert.ok(eng.calls.some((c) => c[0] === "createScene" && c[1].scene === scene));
    }
  });

  // Steps animation frames and re-triggers quakes when timeS reaches windowS.
  it("advances worker animation frames and retriggers past windowS", async () => {
    const eng = makeFakeWorkerEngine();
    await stepAnimationFrameWorker(eng, { scene: "block", magnitude: 6 }, null);
    await stepAnimationFrameWorker(eng, { scene: "triangulate", magnitude: 6.2 }, { readouts: { timeS: 60, windowS: 60, trueX: 3, trueY: 4 } });
    await stepAnimationFrameWorker(eng, { scene: "town", magnitude: 6.4 }, { readouts: { timeS: 50, windowS: 45 } });
    assert.ok(eng.calls.some((c) => c[0] === "triggerQuake" && c[1] === 3 && c[2] === 4));
    assert.ok(eng.calls.some((c) => c[0] === "triggerQuake" && c[1] === -10));
  });

  // Routes 3D terrain picks for triangulate stations/epicentres, OFC grid cells, and town/waves.
  it("routes terrain picks across triangulate ofc town and unknown scenes", async () => {
    const eng = makeFakeWorkerEngine();
    const st = { index: 0 };
    const state = { scene: "triangulate", tool: "station", magnitude: 6.0, epiX: 0, epiY: 0 };
    await handleTerrainPickWorker(eng, state, { gridWidth: 40, gridHeight: 40 }, { xKm: 1.6, yKm: -1.6 }, st);
    assert.equal(st.index, 1);

    state.tool = "quake";
    await handleTerrainPickWorker(eng, state, { gridWidth: 40, gridHeight: 40 }, { xKm: 1.6, yKm: 0 }, st);
    assert.equal(state.epiX, 10);

    await handleTerrainPickWorker(eng, { scene: "ofc" }, { gridWidth: 40, gridHeight: 40 }, { xKm: 0, yKm: 0 }, st);
    await handleTerrainPickWorker(eng, { scene: "town", magnitude: 6.1 }, { gridWidth: 40, gridHeight: 40 }, { xKm: 5, yKm: -2 }, st);
    assert.equal(await handleTerrainPickWorker(eng, { scene: "block" }, {}, { xKm: 0, yKm: 0 }, st), null);
  });
});

describe("createQuakesLiveLoop", () => {
  // Drives worker interpolated loop, renders frames, updates HUD snap, and stops cleanly.
  it("schedules worker live loop renders frames and stops cleanly", async () => {
    const origWin = globalThis.window;
    const origRaf = globalThis.requestAnimationFrame;
    const origCancel = globalThis.cancelAnimationFrame;
    let rafCb = null;
    globalThis.window = { setTimeout, clearTimeout };
    globalThis.requestAnimationFrame = (cb) => { rafCb = cb; return 1; };
    globalThis.cancelAnimationFrame = () => {};
    try {
      const eng = makeFakeWorkerEngine();
      const rendered = [];
      const huds = [];
      let curSnap = null;
      const loop = createQuakesLiveLoop({
        engine: eng,
        viewport: {
          measureViewport: () => [640, 400],
          drawInFlight: false,
          renderFrame: async (cmds) => rendered.push(cmds),
        },
        pacer: new FramePacer(),
        getState: () => ({ play: true, scene: "town", magnitude: 6.0 }),
        getSnap: () => curSnap,
        setSnap: (next) => { curSnap = next; },
        draw: async () => {},
        drawHud: (s) => huds.push(s),
        intervalMs: 100,
      });

      loop.scheduleNext();
      assert.ok(eng.calls.some((c) => c[0] === "startLoop"));
      if (rafCb) rafCb(16);
      await new Promise((r) => setTimeout(r, 0));
      assert.equal(rendered.length, 1);
      assert.equal(huds.length, 1);
      loop.stop();
      assert.ok(eng.calls.some((c) => c[0] === "stopLoop"));
    } finally {
      globalThis.window = origWin;
      globalThis.requestAnimationFrame = origRaf;
      globalThis.cancelAnimationFrame = origCancel;
    }
  });
});
