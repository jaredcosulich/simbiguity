import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createFrameScheduler } from "../../js/frame-scheduler.js";
import {
  ADAPT_STOP_DELTA_EV,
  MAX_CONSECUTIVE_ERROR_REDRAWS,
  advanceInitialAdaptation,
  createFlagshipLoop,
  needsQualityRecovery,
} from "./loop.js";

function fakeView(initialEv = 4.0, evDeltaPerStep = 0.05) {
  const calls = [];
  let ev100 = initialEv;
  return {
    calls,
    setEvDelta(d) {
      evDeltaPerStep = d;
    },
    setPreset(p) {
      calls.push(["setPreset", p]);
    },
    step(f, s, dt) {
      calls.push(["step", f, s, dt]);
    },
    stepExposure(dt) {
      calls.push(["stepExposure", dt]);
      ev100 += evDeltaPerStep;
    },
    reportFrameMs(ms) {
      calls.push(["reportFrameMs", ms]);
    },
    readouts() {
      return { ev100 };
    },
  };
}

function fakeRecoveryView() {
  const calls = [];
  let rungCode = 5;
  let rung = "probe-gi";
  return {
    calls,
    step(f, s, dt) {
      calls.push(["step", f, s, dt]);
    },
    reportFrameMs(ms) {
      calls.push(["reportFrameMs", ms]);
      rungCode = Math.max(0, rungCode - 3);
      rung = rungCode === 0 ? "full" : "gi-scale";
    },
    readouts() {
      return { ev100: 4.0, qualityRungCode: rungCode, qualityRung: rung };
    },
  };
}

describe("advanceInitialAdaptation", () => {
  // Ignores seeds showcase mode even when to and adapt are present.
  it("does nothing outside room mode", () => {
    const view = fakeView();
    const state = { mode: "seeds", preset: "moonlight", to: "lamplight", adapt: 2 };
    assert.equal(advanceInitialAdaptation(view, state), false);
    assert.deepEqual(view.calls, []);
    assert.equal(state.preset, "moonlight");
  });

  // Switches to target preset and advances exposure in fine steps for short durations.
  it("switches preset and steps short adaptation in 50 ms increments", () => {
    const view = fakeView();
    const state = { mode: "room", preset: "moonlight", to: "lamplight", adapt: 0.4 };
    assert.equal(advanceInitialAdaptation(view, state), true);
    assert.equal(state.preset, "lamplight");
    assert.deepEqual(view.calls[0], ["setPreset", "lamplight"]);
    const dts = view.calls.filter(([op]) => op === "stepExposure").map(([, dt]) => dt);
    const total = dts.reduce((a, b) => a + b, 0);
    assert.ok(Math.abs(total - 0.4) < 1e-9);
    assert.ok(dts.every((dt) => dt <= 0.05 + 1e-9));
  });

  // Uses coarse 1 second steps while over 5 seconds remain so 120 second dark adaptation stays fast.
  it("uses 1 second steps for long dark adaptation durations", () => {
    const view = fakeView();
    const state = { mode: "room", preset: "lamplight", to: "moonlight", adapt: 120 };
    advanceInitialAdaptation(view, state);
    const dts = view.calls.filter(([op]) => op === "stepExposure").map(([, dt]) => dt);
    const total = dts.reduce((a, b) => a + b, 0);
    assert.ok(Math.abs(total - 120) < 1e-9);
    assert.ok(dts[0] === 1.0);
    assert.ok(dts.length < 250);
  });

  // Does not switch preset when target equals current preset or is null.
  it("skips preset switch when target is absent or unchanged", () => {
    const view = fakeView();
    const state = { mode: "room", preset: "noon", to: "noon", adapt: 0 };
    assert.equal(advanceInitialAdaptation(view, state), false);
    assert.deepEqual(view.calls, []);
  });
});

describe("createFlagshipLoop", () => {
  // Walking keys step the character controller, report frame timing, draw, and keep looping.
  it("steps movement and reports frame time while walk keys are held", () => {
    const view = fakeView();
    const keys = new Set(["KeyW"]);
    const rafs = [];
    let draws = 0;
    let telemetrySyncs = 0;
    const loop = createFlagshipLoop({
      getView: () => view,
      getState: () => ({ mode: "room" }),
      getLastFrameMs: () => 8.5,
      keys,
      draw: () => {
        draws += 1;
      },
      onSyncGiTelemetry: () => {
        telemetrySyncs += 1;
      },
      now: () => 1000,
      raf: (fn) => rafs.push(fn),
    });
    loop.startLoop();
    assert.equal(loop.isRunning(), true);
    rafs.shift()(1020);
    assert.deepEqual(view.calls[0], ["step", 1, 0, 0.02]);
    assert.deepEqual(view.calls[1], ["reportFrameMs", 8.5]);
    assert.equal(draws, 1);
    assert.equal(telemetrySyncs, 1);
    // Also supports analog touch stick vectors without keyboard input.
    keys.clear();
    const touchLoop = createFlagshipLoop({
      getView: () => view,
      getState: () => ({ mode: "room" }),
      getLastFrameMs: () => 0,
      keys,
      getTouchVector: () => ({ forward: 0.75, strafe: -0.5 }),
      draw: () => {},
      now: () => 2000,
      raf: (fn) => rafs.push(fn),
    });
    touchLoop.startLoop();
    rafs.pop()(2020);
    assert.deepEqual(view.calls.at(-1), ["step", 0.75, -0.5, 0.02]);
  });

  // Auto-exposure loops while EV changes above threshold and stops cleanly once converged.
  it("steps auto-exposure until EV change falls below threshold", () => {
    const view = fakeView(2.0, 0.05);
    const rafs = [];
    let draws = 0;
    const loop = createFlagshipLoop({
      getView: () => view,
      getState: () => ({ mode: "room" }),
      getLastFrameMs: () => 0,
      keys: new Set(),
      draw: () => {
        draws += 1;
      },
      now: () => 100,
      raf: (fn) => rafs.push(fn),
    });
    loop.setAdapting(true);
    assert.equal(rafs.length, 1);
    rafs.shift()(120);
    assert.equal(draws, 1);
    assert.equal(rafs.length, 1);

    // Once EV change drops below ADAPT_STOP_DELTA_EV, draw one final frame and stop looping.
    view.setEvDelta(ADAPT_STOP_DELTA_EV * 0.1);
    rafs.shift()(140);
    assert.equal(draws, 2);
    assert.equal(rafs.length, 0);
    assert.equal(loop.isRunning(), false);
  });

  // Toggling curtain breeze starts the loop and returns the updated active flag.
  it("toggles curtain breeze and starts the loop when enabled", () => {
    const view = fakeView();
    const rafs = [];
    const loop = createFlagshipLoop({
      getView: () => view,
      getState: () => ({ mode: "room" }),
      getLastFrameMs: () => 0,
      keys: new Set(),
      draw: () => {},
      now: () => 0,
      raf: (fn) => rafs.push(fn),
    });
    assert.equal(loop.toggleBreeze(), true);
    assert.equal(loop.isBreezeActive(), true);
    assert.equal(rafs.length, 1);
    assert.equal(loop.toggleBreeze(), false);
    assert.equal(loop.isBreezeActive(), false);
  });

  // Continues stepping still frames after walking stops until the quality ladder climbs back to full.
  it("keeps stepping still frames until quality ladder recovers to full", () => {
    const view = fakeRecoveryView();
    const rafs = [];
    let draws = 0;
    const loop = createFlagshipLoop({
      getView: () => view,
      getState: () => ({ mode: "room" }),
      getLastFrameMs: () => 14.0,
      keys: new Set(),
      draw: () => { draws += 1; },
      now: () => 100,
      raf: (fn) => rafs.push(fn),
    });
    loop.startLoop();
    rafs.shift()(116);
    assert.equal(draws, 1);
    assert.equal(rafs.length, 1);
    assert.equal(view.calls[0][0], "step");
    assert.equal(view.calls[0][1], 0);
    assert.deepEqual(view.calls[1], ["reportFrameMs", 14.0]);
    assert.equal(view.readouts().qualityRung, "gi-scale");

    rafs.shift()(132);
    assert.equal(draws, 2);
    assert.equal(rafs.length, 1);
    assert.equal(view.readouts().qualityRung, "full");

    // Once qualityRung reaches full, the idle tick stops the rAF loop cleanly.
    rafs.shift()(148);
    assert.equal(rafs.length, 0);
    assert.equal(loop.isRunning(), false);
  });

  // Throttles breeze trace-scene refits to every Nth animation tick and ignores walk-only ticks.
  it("throttles onBreezeRefit by breezeRefitInterval and skips walk-only ticks", () => {
    const view = fakeView();
    const rafs = [];
    const keys = new Set(["KeyW"]);
    let refits = 0;
    const loop = createFlagshipLoop({
      getView: () => view,
      getState: () => ({ mode: "room" }),
      getLastFrameMs: () => 0,
      keys,
      draw: () => {},
      onBreezeRefit: () => {
        refits += 1;
      },
      breezeRefitInterval: 2,
      now: () => 0,
      raf: (fn) => rafs.push(fn),
    });

    // Walking without breeze never triggers breeze refit.
    loop.startLoop();
    rafs.shift()(16);
    rafs.shift()(32);
    assert.equal(refits, 0);

    // Enabling breeze fires on tick 1, skips tick 2, fires on tick 3, skips tick 4.
    keys.clear();
    loop.toggleBreeze();
    rafs.shift()(48);
    assert.equal(refits, 1);
    rafs.shift()(64);
    assert.equal(refits, 1);
    rafs.shift()(80);
    assert.equal(refits, 2);
    rafs.shift()(96);
    assert.equal(refits, 2);

    // Toggling off and back on resets the stride counter so tick 1 refits immediately.
    loop.toggleBreeze();
    loop.toggleBreeze();
    rafs.shift()(112);
    assert.equal(refits, 3);
  });

  // Recovers an idle loop after a WebGPU uncapturederror by incrementing gpuErrors, drawing once, and capping runaway loops.
  it("recovers idle loop on device uncapturederror and detaches on dispose", () => {
    const view = fakeView();
    const rafs = [];
    let draws = 0;
    let errorCounts = [];
    const listeners = new Map();
    const device = {
      addEventListener(type, fn) {
        listeners.set(type, fn);
      },
      removeEventListener(type, fn) {
        if (listeners.get(type) === fn) listeners.delete(type);
      },
    };
    const loop = createFlagshipLoop({
      getView: () => view,
      getState: () => ({ mode: "room" }),
      getLastFrameMs: () => 0,
      keys: new Set(),
      draw: () => {
        draws += 1;
      },
      now: () => 100,
      raf: (fn) => rafs.push(fn),
      device,
      onGpuError: (count) => {
        errorCounts = errorCounts.concat([count]);
      },
      maxErrorRedraws: 2,
    });
    assert.equal(MAX_CONSECUTIVE_ERROR_REDRAWS, 4);
    assert.equal(loop.isRunning(), false);
    assert.equal(loop.gpuErrors(), 0);

    listeners.get("uncapturederror")({ error: { message: "Destroyed texture" } });
    assert.equal(loop.gpuErrors(), 1);
    assert.deepEqual(errorCounts, [1]);
    assert.equal(loop.isRunning(), true);
    assert.equal(rafs.length, 1);

    // Idle tick executes the recovery redraw and stops cleanly.
    rafs.shift()(116);
    assert.equal(draws, 1);
    assert.equal(loop.isRunning(), false);

    // Second error also triggers a redraw, third stops at cap without looping.
    listeners.get("uncapturederror")({});
    rafs.shift()(132);
    assert.equal(draws, 2);
    listeners.get("uncapturederror")({});
    assert.equal(loop.gpuErrors(), 3);
    assert.equal(rafs.length, 0);

    // markDirty overrides cap and schedules a fresh draw.
    loop.markDirty();
    assert.equal(rafs.length, 1);
    rafs.shift()(148);
    assert.equal(draws, 3);

    loop.dispose();
    assert.equal(listeners.has("uncapturederror"), false);
  });

  // One fake rAF tick while walking produces exactly 1 view.step and 1 draw in the same animation frame via requestFrame.
  it("flagship_loop_steps_and_draws_in_the_same_animation_frame", () => {
    const view = fakeView();
    const keys = new Set(["KeyW"]);
    const pendingRaf = [];
    let order = [];
    let draws = 0;
    const scheduler = createFrameScheduler({
      draw: (ts) => {
        draws += 1;
        order = order.concat([["draw", ts]]);
      },
      raf: (fn) => {
        pendingRaf.push(fn);
        return pendingRaf.length;
      },
      cancelRaf: () => {},
    });
    const origStep = view.step;
    view.step = (f, s, dt) => {
      order = order.concat([["step", f, s]]);
      origStep(f, s, dt);
    };
    const loop = createFlagshipLoop({
      getView: () => view,
      getState: () => ({ mode: "room" }),
      getLastFrameMs: () => 8.0,
      keys,
      draw: scheduler.requestRedraw,
      requestFrame: scheduler.requestRedraw,
      now: () => 1000,
    });

    loop.startLoop();
    assert.equal(pendingRaf.length, 1);
    assert.equal(draws, 0);

    // A single animation frame callback runs view.step and draw together, and schedules the next frame.
    pendingRaf.shift()(1016.7);
    assert.equal(view.calls.filter(([op]) => op === "step").length, 1);
    assert.equal(draws, 1);
    assert.deepEqual(order, [
      ["step", 1, 0],
      ["draw", 1016.7],
    ]);
    assert.equal(pendingRaf.length, 1);

    // Releasing walk keys stops scheduling after the trailing idle tick.
    keys.clear();
    pendingRaf.shift()(1033.4);
    assert.equal(loop.isRunning(), false);
    assert.equal(pendingRaf.length, 0);
  });
});

describe("needsQualityRecovery", () => {
  // Returns false for missing or full-quality readouts and true for lowered numeric or string rungs.
  it("detects degraded quality rungs from numeric codes and string labels", () => {
    assert.equal(needsQualityRecovery(null), false);
    assert.equal(needsQualityRecovery(undefined), false);
    assert.equal(needsQualityRecovery({ qualityRungCode: 0, qualityRung: "full" }), false);
    assert.equal(needsQualityRecovery({ qualityRungCode: 2, qualityRung: "full" }), true);
    assert.equal(needsQualityRecovery({ qualityRungCode: 0, qualityRung: "gi-scale" }), true);
    assert.equal(needsQualityRecovery({ qualityRung: "probe-gi" }), true);
    // Laptop and Phone tier ceilings stop recovery once the ladder reaches the tier ceiling.
    assert.equal(needsQualityRecovery({ qualityRungCode: 1, qualityRung: "gi-scale" }, 1), false);
    assert.equal(needsQualityRecovery({ qualityRungCode: 2, qualityRung: "gi-samples" }, 1), true);
    assert.equal(needsQualityRecovery({ qualityRungCode: 5, qualityRung: "probe-gi" }, 5), false);
  });
});
