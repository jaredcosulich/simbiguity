import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { COMPLIANT_COMPLIANCE, defaultState, STIFF_COMPLIANCE } from "./state.js";
import { createHemodynamicsCache, memoLast } from "./memo.js";

function createCountingStubEngine() {
  const counts = {
    convolveEvents: 0,
    convolveBlock: 0,
    deconvolve: 0,
    simulateBalloon: 0,
    simulateWindkessel: 0,
  };
  const windkesselArgs = [];

  const resetCounts = () => {
    for (const k of Object.keys(counts)) counts[k] = 0;
    windkesselArgs.length = 0;
  };

  const simulateTotal = () => counts.simulateBalloon + counts.simulateWindkessel;

  const engine = {
    convolveEvents(events) {
      counts.convolveEvents += 1;
      const n = 40;
      const series = new Array(n).fill(0);
      if (events.length > 0) {
        series[8] = 0.2;
        series[25] = -0.03;
      }
      return series;
    },
    convolveBlock(start, dur) {
      counts.convolveBlock += 1;
      const n = 40;
      const series = new Array(n).fill(0);
      series[Math.min(n - 1, Math.floor(start + dur / 2))] = 0.35;
      series[n - 1] = -0.04;
      return series;
    },
    deconvolve(coarse) {
      counts.deconvolve += 1;
      return coarse.map((v) => v * 2.0);
    },
    simulateBalloon(neuralDrive) {
      counts.simulateBalloon += 1;
      const n = neuralDrive.length;
      return {
        flow: new Array(n).fill(1.2),
        volume: new Array(n).fill(1.08),
        deoxyHb: new Array(n).fill(0.92),
        bold: new Array(n).fill(0.02),
        deltaVolMl: new Array(n).fill(4.0),
      };
    },
    simulateWindkessel(params) {
      counts.simulateWindkessel += 1;
      windkesselArgs.push({ ...params });
      const pp = 40 / params.compliance;
      const mean = 95 * params.resistance;
      return {
        arterialPressure: [mean - pp / 2, mean + pp / 2],
        compliancePressure: [mean - pp / 2, mean + pp / 2],
        inflow: [0, 100],
        metrics: {
          systolic: mean + pp / 2,
          diastolic: mean - pp / 2,
          mean,
          pulsePressure: pp,
          tau: params.resistance * params.compliance,
        },
      };
    },
  };

  return { engine, counts, windkesselArgs, resetCounts, simulateTotal };
}

describe("memoLast", () => {
  // Verifies scalar keys skip recomputation on hits and flip .changed on misses.
  it("recomputes only when scalar key changes and tracks changed flag", () => {
    let calls = 0;
    const fn = memoLast(
      (x) => x,
      (x) => {
        calls += 1;
        return x * 10;
      },
    );

    assert.equal(fn(2), 20);
    assert.equal(calls, 1);
    assert.equal(fn.changed, true);

    assert.equal(fn(2), 20);
    assert.equal(calls, 1);
    assert.equal(fn.changed, false);

    assert.equal(fn(3), 30);
    assert.equal(calls, 2);
    assert.equal(fn.changed, true);
  });

  // Verifies array and nested array keys compare recursively by element value.
  it("compares array and nested array keys by value", () => {
    let calls = 0;
    const fn = memoLast(
      (a, b) => [a, [b]],
      (a, b) => {
        calls += 1;
        return `${a}:${b}`;
      },
    );

    assert.equal(fn("events", 4.0), "events:4");
    assert.equal(calls, 1);
    assert.equal(fn.changed, true);

    assert.equal(fn("events", 4.0), "events:4");
    assert.equal(calls, 1);
    assert.equal(fn.changed, false);

    assert.equal(fn("events", 5.0), "events:5");
    assert.equal(calls, 2);
    assert.equal(fn.changed, true);
  });

  // Verifies Object.is semantics so NaN hits cache and -0 differs from +0.
  it("distinguishes signed zero and treats NaN as equal via Object.is", () => {
    let calls = 0;
    const fn = memoLast(
      (x) => x,
      (x) => {
        calls += 1;
        return { x, calls };
      },
    );

    fn(Number.NaN);
    assert.equal(calls, 1);
    fn(Number.NaN);
    assert.equal(calls, 1);
    assert.equal(fn.changed, false);

    fn(0);
    assert.equal(calls, 2);
    fn(-0);
    assert.equal(calls, 3);
    assert.equal(fn.changed, true);
  });

  // Verifies reset clears the cached slot so the next identical key recomputes.
  it("forces recomputation after reset", () => {
    let calls = 0;
    const fn = memoLast(
      (x) => x,
      (x) => {
        calls += 1;
        return x + calls;
      },
    );

    assert.equal(fn(5), 6);
    assert.equal(fn.changed, true);
    fn.reset();
    assert.equal(fn.changed, false);

    assert.equal(fn(5), 7);
    assert.equal(calls, 2);
    assert.equal(fn.changed, true);
  });
});

describe("createHemodynamicsCache", () => {
  // Dragging arterial compliance re-solves exactly one Windkessel pulse and skips balloon, HRF, deconv, and compliant reference.
  it("compliance_change_reruns_one_windkessel_only", () => {
    const { engine, counts, windkesselArgs, resetCounts, simulateTotal } =
      createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("single");

    const initial = cache.evaluate(state);
    assert.equal(counts.convolveEvents, 1);
    assert.equal(counts.simulateBalloon, 1);
    assert.equal(counts.simulateWindkessel, 2);
    assert.equal(initial.changed.timelineChart, true);
    assert.equal(initial.changed.balloonChart, true);
    assert.equal(initial.changed.pulseChart, true);

    resetCounts();
    state.compliance = STIFF_COMPLIANCE;
    const afterDrag = cache.evaluate(state);

    assert.equal(simulateTotal(), 1);
    assert.equal(counts.simulateWindkessel, 1);
    assert.equal(counts.simulateBalloon, 0);
    assert.equal(counts.convolveEvents, 0);
    assert.equal(counts.convolveBlock, 0);
    assert.equal(counts.deconvolve, 0);
    assert.equal(windkesselArgs[0].compliance, STIFF_COMPLIANCE);

    assert.equal(afterDrag.changed.pulse, true);
    assert.equal(afterDrag.changed.compliantRef, false);
    assert.equal(afterDrag.changed.pulseChart, true);
    assert.equal(afterDrag.changed.timelineChart, false);
    assert.equal(afterDrag.changed.balloonChart, false);
    assert.equal(afterDrag.compliantRef, initial.compliantRef);
    assert.equal(afterDrag.balloon, initial.balloon);
    assert.equal(afterDrag.hrfSeries, initial.hrfSeries);
  });

  // Dragging arterial resistance re-solves both active and compliant reference pulses and skips balloon, HRF, and deconv.
  it("resistance_change_reruns_both_pulses_only", () => {
    const { engine, counts, windkesselArgs, resetCounts, simulateTotal } =
      createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("stiff-artery");

    const initial = cache.evaluate(state);
    resetCounts();

    state.resistance = 1.45;
    const afterDrag = cache.evaluate(state);

    assert.equal(simulateTotal(), 2);
    assert.equal(counts.simulateWindkessel, 2);
    assert.equal(counts.simulateBalloon, 0);
    assert.equal(counts.convolveEvents, 0);
    assert.equal(counts.convolveBlock, 0);
    assert.equal(counts.deconvolve, 0);
    assert.equal(windkesselArgs[0].resistance, 1.45);
    assert.equal(windkesselArgs[0].compliance, state.compliance);
    assert.equal(windkesselArgs[1].resistance, 1.45);
    assert.equal(windkesselArgs[1].compliance, COMPLIANT_COMPLIANCE);
    assert.equal(windkesselArgs[1].impedance, 0.05);

    assert.equal(afterDrag.changed.pulse, true);
    assert.equal(afterDrag.changed.compliantRef, true);
    assert.equal(afterDrag.changed.pulseChart, true);
    assert.equal(afterDrag.changed.timelineChart, false);
    assert.equal(afterDrag.changed.balloonChart, false);
    assert.equal(afterDrag.balloon, initial.balloon);
    assert.equal(afterDrag.hrfSeries, initial.hrfSeries);
  });

  // Adding a timeline event re-runs HRF and Balloon-Windkessel while keeping both arterial pulse waves cached.
  it("event edit reruns HRF and balloon without re-solving pulses", () => {
    const { engine, counts, resetCounts } = createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("single");

    const initial = cache.evaluate(state);
    resetCounts();

    state.events = [4.0, 12.0];
    const next = cache.evaluate(state);

    assert.equal(counts.convolveEvents, 1);
    assert.equal(counts.simulateBalloon, 1);
    assert.equal(counts.simulateWindkessel, 0);
    assert.equal(next.changed.hrf, true);
    assert.equal(next.changed.balloon, true);
    assert.equal(next.changed.timelineChart, true);
    assert.equal(next.changed.balloonChart, true);
    assert.equal(next.changed.pulseChart, false);
    assert.equal(next.pulse, initial.pulse);
    assert.equal(next.compliantRef, initial.compliantRef);
  });

  // Switching to block mode or editing block timing invokes convolveBlock and balloon without re-solving pulses.
  it("block parameter change uses convolveBlock and leaves pulses cached", () => {
    const { engine, counts, resetCounts } = createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("block");

    cache.evaluate(state);
    assert.equal(counts.convolveBlock, 1);
    assert.equal(counts.convolveEvents, 0);
    resetCounts();

    state.blockDuration = 16.0;
    const next = cache.evaluate(state);

    assert.equal(counts.convolveBlock, 1);
    assert.equal(counts.simulateBalloon, 1);
    assert.equal(counts.simulateWindkessel, 0);
    assert.equal(next.changed.timelineChart, true);
    assert.equal(next.changed.balloonChart, true);
    assert.equal(next.changed.pulseChart, false);
  });

  // Changing resting venous volume invalidates only the Balloon-Windkessel ODE stage.
  it("resting volume change reruns only the balloon stage", () => {
    const { engine, counts, resetCounts } = createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("single");

    cache.evaluate(state);
    resetCounts();

    state.restingVolumeMl = 80.0;
    const next = cache.evaluate(state);

    assert.equal(counts.simulateBalloon, 1);
    assert.equal(counts.convolveEvents, 0);
    assert.equal(counts.simulateWindkessel, 0);
    assert.equal(next.changed.balloon, true);
    assert.equal(next.changed.hrf, false);
    assert.equal(next.changed.balloonChart, true);
    assert.equal(next.changed.timelineChart, true);
    assert.equal(next.changed.pulseChart, false);
  });

  // Toggling deconvolution runs deconvolve only when enabled, upsamples to full length, and flags only the timeline chart.
  it("toggling deconvolution runs deconvolve and flags only timeline chart", () => {
    const { engine, counts, resetCounts } = createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("single");

    const off = cache.evaluate(state);
    assert.equal(off.deconvSeries, null);
    assert.equal(counts.deconvolve, 0);
    resetCounts();

    state.showDeconvolution = true;
    const on = cache.evaluate(state);
    assert.equal(counts.deconvolve, 1);
    assert.equal(counts.simulateBalloon, 0);
    assert.equal(counts.simulateWindkessel, 0);
    assert.equal(on.deconvSeries.length, on.hrfSeries.length);
    assert.equal(on.changed.deconv, true);
    assert.equal(on.changed.timelineChart, true);
    assert.equal(on.changed.balloonChart, false);
    assert.equal(on.changed.pulseChart, false);

    resetCounts();
    state.compliance = 1.1;
    const afterCompliance = cache.evaluate(state);
    assert.equal(counts.deconvolve, 0);
    assert.equal(afterCompliance.changed.deconv, false);
    assert.equal(afterCompliance.changed.timelineChart, false);

    resetCounts();
    state.showDeconvolution = false;
    const backOff = cache.evaluate(state);
    assert.equal(counts.deconvolve, 0);
    assert.equal(backOff.deconvSeries, null);
    assert.equal(backOff.changed.deconv, true);
    assert.equal(backOff.changed.timelineChart, true);
  });

  // Changing characteristic impedance re-solves only the active pulse wave and not the compliant reference.
  it("impedance change reruns only the active pulse wave", () => {
    const { engine, counts, resetCounts } = createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("single");

    cache.evaluate(state);
    resetCounts();

    state.impedance = 0.09;
    const next = cache.evaluate(state);

    assert.equal(counts.simulateWindkessel, 1);
    assert.equal(counts.simulateBalloon, 0);
    assert.equal(next.changed.pulse, true);
    assert.equal(next.changed.compliantRef, false);
    assert.equal(next.changed.pulseChart, true);
    assert.equal(next.changed.timelineChart, false);
  });

  // Re-evaluating unchanged state runs zero engine calls so resize redraws cost zero WASM work.
  it("unchanged state re-evaluation performs zero engine calls", () => {
    const { engine, counts, resetCounts } = createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("single");

    cache.evaluate(state);
    resetCounts();

    const same = cache.evaluate(state);
    assert.equal(counts.convolveEvents, 0);
    assert.equal(counts.convolveBlock, 0);
    assert.equal(counts.deconvolve, 0);
    assert.equal(counts.simulateBalloon, 0);
    assert.equal(counts.simulateWindkessel, 0);
    assert.equal(same.changed.timelineChart, false);
    assert.equal(same.changed.balloonChart, false);
    assert.equal(same.changed.pulseChart, false);
  });

  // Reset clears all five stage caches so the next evaluate recomputes every active stage.
  it("reset invalidates all five stage caches", () => {
    const { engine, counts, resetCounts } = createCountingStubEngine();
    const cache = createHemodynamicsCache(engine);
    const state = defaultState("single");
    state.showDeconvolution = true;

    cache.evaluate(state);
    resetCounts();
    cache.reset();

    const afterReset = cache.evaluate(state);
    assert.equal(counts.convolveEvents, 1);
    assert.equal(counts.deconvolve, 1);
    assert.equal(counts.simulateBalloon, 1);
    assert.equal(counts.simulateWindkessel, 2);
    assert.equal(afterReset.changed.timelineChart, true);
    assert.equal(afterReset.changed.balloonChart, true);
    assert.equal(afterReset.changed.pulseChart, true);
  });
});
