import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  attachForestTextureStream,
  createMainThreadTicker,
  rebuildForestStand,
} from "./viewport-stream.js";

describe("attachForestTextureStream", () => {
  // Returns null and leaves gpuSync untouched when stand exposes no texture bindings.
  it("returns null when texture bindings are absent or empty", () => {
    let marked = 0;
    const gpuSync = { markStreamedBindings: () => { marked += 1; } };
    assert.equal(attachForestTextureStream({}, {}, gpuSync), null);
    assert.equal(attachForestTextureStream({}, { textureBindings: () => [] }, gpuSync), null);
    assert.equal(marked, 0);
  });

  // Marks streamed bindings on gpuSync and triggers onUpgrade only when canUpgrade allows it.
  it("marks streamed texture bindings and gates upgrade callbacks cleanly", () => {
    const bindings = [{ albedo: 2, surface: 3, detail: 4, source: "foliage" }];
    let marked = null;
    let streamOpts = null;
    let upgrades = 0;
    let allowed = true;
    const fakeStreamer = { cancel: () => {} };

    const res = attachForestTextureStream(
      { id: "exec" },
      { textureBindings: () => bindings },
      { markStreamedBindings: (b) => { marked = b; } },
      {
        streamFn: (_exec, b, opts) => {
          streamOpts = { b, opts };
          return fakeStreamer;
        },
        canUpgrade: () => allowed,
        onUpgrade: () => { upgrades += 1; },
      },
    );

    assert.equal(res, fakeStreamer);
    assert.deepEqual(marked, bindings);
    assert.deepEqual(streamOpts.b, bindings);
    assert.equal(streamOpts.opts.enableProceduralWorker, false);

    streamOpts.opts.onUpgrade();
    assert.equal(upgrades, 1);
    allowed = false;
    streamOpts.opts.onUpgrade();
    assert.equal(upgrades, 1);
  });
});

describe("createMainThreadTicker", () => {
  // Advances main-thread stand years on interval, records pacer stats, and stops at maxYear.
  it("steps stand on elapsed interval and stops cleanly at max year", () => {
    let playing = true;
    let stepped = 0;
    let rendered = 0;
    let stopped = 0;
    let pacerFrames = 0;
    const scheduled = [];
    const cancelled = [];

    const ctrl = {
      state: { preset: "plantation", year: 158 },
      stand: { step: (y) => { stepped += y; ctrl.state.year += y; } },
      render: () => { rendered += 1; },
      stopPlay: () => { playing = false; stopped += 1; },
    };

    const ticker = createMainThreadTicker({
      getCtrl: () => ctrl,
      isPlaying: () => playing,
      pacer: { frame: () => { pacerFrames += 1; } },
      requestFrame: (fn) => { scheduled.push(fn); return scheduled.length; },
      cancelFrame: (id) => { cancelled.push(id); },
      nowMs: () => 10,
    });

    ticker.start();
    assert.equal(scheduled.length, 1);

    // Below interval: schedules next frame without stepping.
    ticker.tick(40);
    assert.equal(stepped, 0);
    assert.equal(rendered, 0);

    // At interval: steps 2 years (158 -> 160), renders, and records pacer frame.
    ticker.tick(100);
    assert.equal(stepped, 2);
    assert.equal(rendered, 1);
    assert.equal(pacerFrames, 1);

    // At maxYear (160 for plantation): stops playback cleanly.
    ticker.tick(200);
    assert.equal(stopped, 1);
    assert.equal(playing, false);

    ticker.stop();
    assert.ok(cancelled.length >= 1);
  });
});

describe("rebuildForestStand", () => {
  // Cancels prior stream, frees old stand, builds new stand, and attaches texture streaming.
  it("tears down prior stand initializes new stand and attaches texture stream", async () => {
    const events = [];
    let rebuilding = false;
    let lastSizeKey = "";
    let texStreamer = { cancel: () => events.push("cancel-old") };
    const newStand = {
      isWorker: false,
      textureBindings: () => [{ albedo: 1, surface: 2, detail: 3 }],
      free: () => events.push("free-new"),
    };
    const ctrl = {
      state: { preset: "succession", seed: 7, cam: "backlit" },
      stand: { free: () => events.push("free-old") },
      stopPlay: () => events.push("stop-play"),
      renderFrameOnly: () => events.push("render-only"),
    };

    const origDoc = globalThis.document;
    globalThis.document = { getElementById: () => null };
    try {
      await rebuildForestStand(ctrl, {
        plants: { forest: (preset, opts) => { events.push(`forest:${preset}:${opts.seed}`); return newStand; } },
        exec: {},
        gpuSync: {
          reset: () => events.push("gpu-reset"),
          markStreamedBindings: () => events.push("mark-bindings"),
        },
        standCanvas: { clientWidth: 800, clientHeight: 500 },
        workerPlayback: { detachListeners: () => events.push("detach") },
        initMainThread: async (cam) => { events.push(`init-main:${cam ? "custom" : "default"}`); },
        yieldTask: async () => {},
        setRebuilding: (v) => { rebuilding = v; },
        isRebuilding: () => rebuilding,
        setLastSizeKey: (k) => { lastSizeKey = k; },
        getTexStreamer: () => texStreamer,
        setTexStreamer: (s) => { texStreamer = s; },
        streamFn: (_e, _b, opts) => {
          events.push("stream-start");
          return { trigger: () => opts.onUpgrade(), cancel: () => {} };
        },
      });
    } finally {
      globalThis.document = origDoc;
    }

    assert.equal(ctrl.stand, newStand);
    assert.equal(rebuilding, false);
    assert.equal(lastSizeKey, "800x500");
    assert.equal(events.length, 9);
    assert.equal(
      events.join(","),
      "stop-play,cancel-old,detach,free-old,gpu-reset,forest:succession:7,init-main:custom,mark-bindings,stream-start",
    );
    texStreamer.trigger();
    assert.equal(events[events.length - 1], "render-only");
  });
});
