// Unit tests for site/demos/forest/worker-playback.js: fingerprint formatting,
// thread metadata publishing, paced frame submission, and worker stand init.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { FramePacer } from "../../js/frame-pacer.js";
import {
  createForestWorkerPlayback,
  formatFpHex,
  syncForestThreadMeta,
} from "./worker-playback.js";

describe("formatFpHex and syncForestThreadMeta", () => {
  // Formats 64-bit BigInt, numeric, and nullish fingerprints cleanly.
  it("formats bigint numeric and missing fingerprints to hex", () => {
    assert.equal(formatFpHex(0x299533903ec6cff1n), "299533903ec6cff1");
    assert.equal(formatFpHex(0xabc), "00000abc");
    assert.equal(formatFpHex(null), "–");
  });

  // Publishes worker and main-thread DOM dataset metadata and debug handle.
  it("publishes simThread and fingerprint metadata to document and window", () => {
    const origDoc = globalThis.document;
    const origWin = globalThis.window;
    const texts = new Map();
    globalThis.document = {
      body: { dataset: {} },
      getElementById: (id) => ({
        set textContent(v) { texts.set(id, v); },
      }),
    };
    globalThis.window = {};
    try {
      const pacer = new FramePacer();
      const ctrl = {
        stand: { isWorker: true, fingerprintHex: () => "0123456789abcdef", client: { lastStepMs: 2, lastEncodeMs: 1 } },
        state: { year: 120 },
        lastReadouts: { year: 120 },
        isPlaying: () => false,
        togglePlay: () => {},
        stopPlay: () => {},
        orbitCamera: () => {},
      };
      const fp = syncForestThreadMeta(ctrl, pacer, "–");
      assert.equal(fp, "0123456789abcdef");
      assert.equal(globalThis.document.body.dataset.simThread, "worker");
      assert.equal(globalThis.document.body.dataset.fingerprint, "0123456789abcdef");
      assert.equal(texts.get("r-sim-thread"), "Worker (ping-pong)");
      assert.equal(globalThis.window.__forestDebug.mode, "worker");
    } finally {
      globalThis.document = origDoc;
      globalThis.window = origWin;
    }
  });
});

describe("createForestWorkerPlayback", () => {
  // Initializes worker stand, submits paced frames, coalesces overlapping draws, and detaches listeners.
  it("initializes worker stand submits paced frames and detaches listeners", async () => {
    const origDoc = globalThis.document;
    globalThis.document = { getElementById: () => null, querySelectorAll: () => [] };
    let flushed = 0;
    let paced = 0;
    let charts = 0;
    let unsubCalls = 0;
    let savedFp = "";
    let stateCb = null;
    let doneCb = null;
    let stopped = 0;

    const stand = {
      isWorker: true,
      init: async () => ({
        readouts: { year: 300 },
        buffers: { instances: new Float32Array([1, 2]) },
        commands: new Uint32Array([1, 2, 3]),
        fingerprintHex: "deadbeef00000001",
      }),
      onState: (fn) => { stateCb = fn; return () => { unsubCalls += 1; }; },
      onLoopDone: (fn) => { doneCb = fn; return () => { unsubCalls += 1; }; },
      latest: () => ({ readouts: { year: 500 }, fingerprintHex: "0000000000000500" }),
      flushGpuAssets: () => { flushed += 1; },
      sample: () => ({ commands: new Uint32Array([4, 5]), alpha: 1, seq: 2 }),
    };
    let playing = false;
    const ctrl = {
      stand,
      state: { preset: "succession", year: 300, sunHour: 14, doy: 185, tempC: 22, tool: "orbit", cam: "canopy" },
      lastReadouts: null,
      lastInstances: new Float32Array(0),
      stopPlay: () => { playing = false; stopped += 1; },
    };
    let fenceSignaled = true;
    const exec = {
      gl: {
        SYNC_GPU_COMMANDS_COMPLETE: 0x9117,
        SYNC_FLUSH_COMMANDS_BIT: 1,
        ALREADY_SIGNALED: 0x911a,
        CONDITION_SATISFIED: 0x911c,
        TIMEOUT_EXPIRED: 0x911b,
        WAIT_FAILED: 0x911d,
        fenceSync: () => ({}),
        flush: () => {},
        deleteSync: () => {},
        clientWaitSync: () => (fenceSignaled ? 0x911a : 0x911b),
      },
      executePaced: async () => { paced += 1; },
      execute: () => {},
    };

    try {
      const pb = createForestWorkerPlayback({
        exec,
        pacer: new FramePacer(),
        yodaCard: { hidden: true },
        getCtrl: () => ctrl,
        isPlaying: () => playing,
        sizeCanvas: () => [640, 400],
        drawChartsAndReadouts: () => { charts += 1; },
        setFingerprintHex: (hex) => { savedFp = hex; },
      });

      await pb.initWorkerStand(null);
      await new Promise((r) => setTimeout(r, 0));
      assert.equal(savedFp, "deadbeef00000001");
      assert.equal(flushed, 1);
      assert.equal(paced, 1);
      assert.equal(charts, 1);

      // Passive state update triggers paced submission and readout sync.
      stateCb({ commands: new Uint32Array([7, 8]), readouts: { year: 305 }, fingerprintHex: "0000000000000002" });
      await new Promise((r) => setTimeout(r, 0));
      assert.equal(ctrl.state.year, 305);
      assert.equal(paced, 2);

      // Hold drawInFlight while WebGL2 fence is pending so overlapping submits coalesce.
      fenceSignaled = false;
      assert.equal(pb.submitFrame(new Uint32Array([7, 8]), { paced: true }), true);
      assert.equal(pb.submitFrame(new Uint32Array([9, 10]), { paced: true }), false);
      fenceSignaled = true;
      await new Promise((r) => setTimeout(r, 80));
      assert.equal(paced, 4);

      // Loop completion flushes the final worker readout before stopping playback,
      // including when the stand only exposes client.latest() without a direct latest() method.
      playing = true;
      doneCb();
      assert.equal(ctrl.state.year, 500);
      assert.equal(stopped, 1);

      delete stand.latest;
      stand.client = { latest: () => ({ readouts: { year: 499 }, fingerprintHex: "0000000000000499" }) };
      playing = true;
      doneCb();
      assert.equal(ctrl.state.year, 499);
      assert.equal(stopped, 2);

      // waitForGpuIdle resolves only after the active WebGL2 fence signals.
      fenceSignaled = false;
      assert.equal(pb.submitFrame(new Uint32Array([11, 12]), { paced: true }), true);
      await new Promise((r) => setTimeout(r, 0));
      let idleResolved = false;
      const idleP = pb.waitForGpuIdle().then(() => { idleResolved = true; });
      await new Promise((r) => setTimeout(r, 30));
      assert.equal(idleResolved, false);
      fenceSignaled = true;
      await idleP;
      assert.equal(idleResolved, true);

      assert.equal(pb.submitFrame(new Uint32Array(0)), false);
      pb.detachListeners();
      assert.equal(unsubCalls, 2);
    } finally {
      globalThis.document = origDoc;
    }
  });
});
