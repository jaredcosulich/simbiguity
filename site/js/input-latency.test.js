import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DEFAULT_REFRESH_MS,
  LATENCY_HISTOGRAM_MAX_MS,
  createInputLatencyTracker,
  publishLatencyProbe,
} from "./input-latency.js";

describe("createInputLatencyTracker", () => {
  // Fake clock: input at 0, consumed at 2, GPU done at 10, vsyncs every 16.7 ms -> snapped to 16.7 + 16.7 refresh = 33.4 ms.
  it("input_latency_tracker_measures_event_to_estimated_present", () => {
    let clock = 0;
    const tracker = createInputLatencyTracker({
      now: () => clock,
      refreshMs: 16.7,
    });

    tracker.vsync(0);
    const noted = tracker.noteInput({ type: "keydown", timeStamp: 0 });
    assert.equal(noted.seq, 1);
    assert.equal(noted.kind, "keydown");

    clock = 2;
    const token = tracker.consume();
    assert.equal(token.consumedAt, 2);
    assert.equal(token.inputs.length, 1);

    clock = 10;
    const early = tracker.gpuDone(token, 10);
    assert.deepEqual(early, []);
    assert.equal(tracker.hasPendingVsync(), true);

    clock = 16.7;
    const settled = tracker.vsync(16.7);
    assert.equal(settled.length, 1);
    assert.ok(Math.abs(settled[0].latencyMs - 33.4) <= 1e-9);
    assert.ok(Math.abs(settled[0].estimatedPresentAt - 33.4) <= 1e-9);
    assert.equal(tracker.hasPendingVsync(), false);

    const stats = tracker.stats();
    assert.equal(stats.count, 1);
    assert.ok(Math.abs(stats.max - 33.4) <= 1e-9);
    assert.ok(Math.abs(stats.lastLatencyMs - 33.4) <= 1e-9);
    assert.equal(stats.byKind.keydown.count, 1);
    assert.ok(Math.abs(stats.byKind.keydown.max - 33.4) <= 1e-9);
  });

  // Coalesces 5 pointermove events between frames into 1 latency sample timed from the oldest move.
  it("input_latency_tracker_attributes_coalesced_moves_to_first_consuming_frame", () => {
    let clock = 10;
    const tracker = createInputLatencyTracker({
      now: () => clock,
      refreshMs: 16.7,
    });

    const first = tracker.noteInput({ type: "pointermove", timeStamp: 1.0 });
    const dup1 = tracker.noteInput({ type: "pointermove", timeStamp: 3.0 });
    const dup2 = tracker.noteInput({ type: "pointermove", timeStamp: 5.0 });
    const dup3 = tracker.noteInput({ type: "pointermove", timeStamp: 7.0 });
    const dup4 = tracker.noteInput({ type: "pointermove", timeStamp: 9.0 });
    assert.notEqual(first, null);
    assert.equal(first.t, 1.0);
    assert.equal(dup1, null);
    assert.equal(dup2, null);
    assert.equal(dup3, null);
    assert.equal(dup4, null);

    const token = tracker.consume();
    assert.equal(token.inputs.length, 1);
    assert.equal(token.inputs[0].t, 1.0);

    tracker.gpuDone(token, 12.0);
    const settled = tracker.vsync(16.7);
    assert.equal(settled.length, 1);
    assert.ok(Math.abs(settled[0].latencyMs - (16.7 + 16.7 - 1.0)) <= 1e-9);

    const stats = tracker.stats();
    assert.equal(stats.count, 1);
    assert.equal(stats.byKind.pointermove.count, 1);

    // After consume, the next pointermove starts a fresh coalescing window.
    const nextMove = tracker.noteInput({ type: "pointermove", timeStamp: 20.0 });
    assert.ok(nextMove !== null);
    assert.equal(nextMove.t, 20.0);
  });

  // Ignores keydown repeats, untracked event kinds, null events, and empty consume tokens.
  it("ignores keydown repeats untracked events and empty tokens", () => {
    let clock = 5;
    const tracker = createInputLatencyTracker({ now: () => clock, refreshMs: 16.0 });

    assert.equal(tracker.noteInput(null), null);
    assert.equal(tracker.noteInput({ type: "keyup", timeStamp: 1 }), null);
    assert.equal(tracker.noteInput({ type: "keydown", repeat: true, timeStamp: 2 }), null);
    assert.equal(tracker.noteInput({ type: "pointerdown", timeStamp: Number.NaN }).t, 5);

    const token = tracker.consume();
    assert.equal(token.inputs.length, 1);
    const emptyToken = tracker.consume();
    assert.equal(emptyToken.inputs.length, 0);
    assert.deepEqual(tracker.gpuDone(emptyToken, 10), []);
    assert.deepEqual(tracker.gpuDone(null, 10), []);
    assert.deepEqual(tracker.vsync(Number.NaN), []);
  });

  // Snaps gpuDone immediately when a recent vsync at or after tDone was already recorded.
  it("snaps gpuDone against an already recorded vsync and tracks multiple pending frames", () => {
    let clock = 0;
    const tracker = createInputLatencyTracker({ now: () => clock, refreshMs: 16.0 });

    tracker.vsync(16.0);
    tracker.noteInput({ type: "keydown", timeStamp: 0 });
    const t1 = tracker.consume();
    const immediate = tracker.gpuDone(t1, 14.0);
    assert.equal(immediate.length, 1);
    assert.ok(Math.abs(immediate[0].latencyMs - 32.0) <= 1e-9);

    tracker.noteInput({ type: "pointerdown", timeStamp: 20.0 });
    const t2 = tracker.consume();
    tracker.gpuDone(t2, 40.0);
    // Vsync at 32.0 is earlier than tDone 40.0 so frame stays pending until 48.0.
    assert.deepEqual(tracker.vsync(32.0), []);
    assert.equal(tracker.hasPendingVsync(), true);
    const settled = tracker.vsync(48.0);
    assert.equal(settled.length, 1);
    assert.ok(Math.abs(settled[0].latencyMs - (48.0 + 16.0 - 20.0)) <= 1e-9);
    assert.equal(tracker.stats().count, 2);
  });

  // Estimates display refresh interval from observed vsync deltas when no fixed refreshMs is supplied and resets cleanly.
  it("estimates refreshMs from vsync cadence and clears state on reset", () => {
    assert.equal(LATENCY_HISTOGRAM_MAX_MS, 200);
    assert.ok(Math.abs(DEFAULT_REFRESH_MS - 1000 / 60) < 1e-9);

    let clock = 0;
    const tracker = createInputLatencyTracker({ now: () => clock });
    assert.ok(Math.abs(tracker.refreshMs() - DEFAULT_REFRESH_MS) < 1e-9);

    // Feed 120 Hz vsync timestamps (8.33 ms apart).
    for (let i = 0; i < 6; i += 1) {
      tracker.vsync(i * 8.333);
    }
    assert.ok(Math.abs(tracker.refreshMs() - 8.333) < 0.05);

    tracker.noteInput({ type: "keydown", timeStamp: 50 });
    const tok = tracker.consume();
    tracker.gpuDone(tok, 54);
    tracker.vsync(58.333);
    assert.equal(tracker.stats().count, 1);

    tracker.reset();
    assert.equal(tracker.stats().count, 0);
    assert.equal(tracker.stats().lastLatencyMs, null);
    assert.deepEqual(tracker.stats().byKind, {});
    assert.equal(tracker.hasPendingVsync(), false);
  });
});

describe("publishLatencyProbe", () => {
  // Attaches the tracker to window.__inputLatency and ignores missing targets safely.
  it("publishes tracker on target object and tolerates null target", () => {
    const tracker = createInputLatencyTracker({ now: () => 0, refreshMs: 16.7 });
    const win = {};
    publishLatencyProbe(tracker, win);
    assert.equal(win.__inputLatency, tracker);
    assert.doesNotThrow(() => publishLatencyProbe(tracker, null));
  });
});
