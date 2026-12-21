import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { createCanvasResizer, createDrawQueue } from "./draw-queue.js";

function makeDrawHarness({ isWorker = false, blockFirst = false } = {}) {
  const canvas = { clientWidth: 320, clientHeight: 200, width: 0, height: 0 };
  const exec = { backend: isWorker ? "webgpu" : "webgl2", syncedWords: [], pacedWords: [] };
  const trace = [];
  let releaseFirst = null;
  let frameCall = 0;
  let tick = 0;
  const view = {
    isWorker,
    frame(w, h) {
      const n = ++frameCall;
      trace.push(`frame-start-${n}:${w}x${h}`);
      if (!isWorker) return new Uint32Array([n, w]);
      return (async () => {
        if (blockFirst && n === 1) await new Promise((r) => { releaseFirst = r; });
        trace.push(`frame-end-${n}`);
        return new Uint32Array([n]);
      })();
    },
    readouts() { return { preset: "noon", frameCall }; },
  };
  const queue = createDrawQueue(
    canvas,
    exec,
    null,
    () => view,
    (ms) => trace.push(`ms:${ms}`),
    isWorker ? null : async () => trace.push("before"),
    {
      doc: {},
      drawImpl: (e, words) => {
        e.syncedWords.push(words[0]);
        trace.push(`sync-${words[0]}`);
      },
      drawPacedImpl: async (e, words) => {
        e.pacedWords.push(words[0]);
        trace.push(`paced-${words[0]}`);
      },
      writeReadoutsImpl: (_d, r, ms) => trace.push(`readouts:${r.preset}:${ms}`),
      nowMs: () => {
        tick += 5;
        return tick;
      },
      getDpr: () => 1,
    },
  );
  return {
    canvas,
    exec,
    queue,
    trace,
    resetTrace() { trace.length = 0; frameCall = 0; },
    release() { releaseFirst?.(); },
  };
}

describe("createCanvasResizer", () => {
  // Computes backing dimensions from CSS size and DPR and caps DPR to 1 on software executors.
  it("resizes canvas according to DPR and software executor cap", () => {
    const canvas = { clientWidth: 400, clientHeight: 250, width: 0, height: 0 };
    const hwExec = { backend: "webgpu", adapterInfo: { isFallbackAdapter: false } };
    const swExec = { backend: "webgpu", adapterInfo: { isFallbackAdapter: true } };

    const hwResize = createCanvasResizer(canvas, hwExec, { getDpr: () => 2 });
    assert.deepEqual(hwResize(), [800, 500]);
    assert.equal(canvas.width, 800);
    assert.equal(canvas.height, 500);
    assert.deepEqual(hwResize(), [800, 500]);

    const swResize = createCanvasResizer(canvas, swExec, { getDpr: () => 2 });
    assert.deepEqual(swResize(), [400, 250]);
    assert.equal(canvas.width, 400);
    assert.equal(canvas.height, 250);
  });
});

describe("createDrawQueue", () => {
  // Runs draw synchronously for non-worker views and invokes beforeDraw and readout callbacks on async draw.
  it("draws synchronously on main-thread views and paces async draws", async () => {
    const h = makeDrawHarness({ isWorker: false });
    const syncRet = h.queue.drawSync();
    assert.equal(syncRet, undefined);
    assert.equal(h.canvas.width, 320);
    assert.equal(h.canvas.height, 200);
    assert.deepEqual(h.exec.syncedWords, [1]);
    assert.deepEqual(h.trace, ["frame-start-1:320x200", "sync-1", "ms:5", "readouts:noon:5"]);

    h.resetTrace();
    await h.queue.draw();
    assert.deepEqual(h.exec.pacedWords, [1]);
    assert.deepEqual(h.trace, ["before", "frame-start-1:320x200", "paced-1", "ms:5", "readouts:noon:5"]);
  });

  // Serializes worker drawSync after in-flight draw and coalesces burst scheduleDraw calls into one trailing draw.
  it("coalesces burst scheduleDraw requests and serializes worker drawSync", async () => {
    const h = makeDrawHarness({ isWorker: true, blockFirst: true });
    const p1 = h.queue.draw();
    h.queue.scheduleDraw();
    h.queue.requestRedraw();
    const pSync = h.queue.drawSync();
    h.release();
    await Promise.all([p1, pSync]);

    assert.deepEqual(h.exec.pacedWords, [1]);
    assert.deepEqual(h.exec.syncedWords, [2]);
    assert.deepEqual(h.trace.filter((x) => !x.startsWith("ms:") && !x.startsWith("readouts:")), [
      "frame-start-1:320x200",
      "frame-end-1",
      "paced-1",
      "frame-start-2:320x200",
      "frame-end-2",
      "sync-2",
    ]);

    // Burst scheduleDraw without drawSync coalesces into exactly one trailing redraw.
    h.resetTrace();
    h.exec.pacedWords.length = 0;
    const pFirst = h.queue.draw();
    h.queue.scheduleDraw();
    h.queue.scheduleDraw();
    h.release();
    await pFirst;
    await new Promise((r) => setTimeout(r, 15));
    assert.deepEqual(h.exec.pacedWords, [1, 2]);
    assert.deepEqual(h.trace.filter((x) => !x.startsWith("ms:") && !x.startsWith("readouts:")), [
      "frame-start-1:320x200",
      "frame-end-1",
      "paced-1",
      "frame-start-2:320x200",
      "frame-end-2",
      "paced-2",
    ]);
  });

  // Runs a paced frame via drawSettlingFrame when idle and skips overlapping settling work while another draw is in flight.
  it("runs drawSettlingFrame when idle and skips overlapping settling calls while busy", async () => {
    const h = makeDrawHarness({ isWorker: true, blockFirst: true });
    const pFirst = h.queue.draw();
    const pSettlingDuringBusy = h.queue.drawSettlingFrame();
    h.release();
    await Promise.all([pFirst, pSettlingDuringBusy]);
    assert.deepEqual(h.exec.pacedWords, [1]);

    await h.queue.drawSettlingFrame();
    assert.deepEqual(h.exec.pacedWords, [1, 2]);
  });
});
