// Input-keyed single-slot memoisation for the Hemodynamics demo so dragging
// arterial compliance or resistance only re-solves the affected waveforms.

import {
  buildNeuralDrive,
  COMPLIANT_COMPLIANCE,
  findPeakAndUndershoot,
  PULSE_DT_S,
  PULSE_DURATION_S,
  TIMELINE_DT_S,
  TIMELINE_DURATION_S,
} from "./state.js";
import { summarizeBalloon } from "./readouts.js";

function keysEqual(a, b) {
  if (Object.is(a, b)) return true;
  if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (!keysEqual(a[i], b[i])) return false;
  }
  return true;
}

/**
 * Single-slot memoiser keyed by `keyFn(...args)`.
 * Recomputes `computeFn(...args)` only when the key changes, setting `.changed`
 * on the returned function after each invocation.
 */
export function memoLast(keyFn, computeFn) {
  let hasValue = false;
  let lastKey;
  let lastValue;

  const memoised = (...args) => {
    const key = keyFn(...args);
    if (hasValue && keysEqual(lastKey, key)) {
      memoised.changed = false;
      return lastValue;
    }
    lastKey = key;
    lastValue = computeFn(...args);
    hasValue = true;
    memoised.changed = true;
    return lastValue;
  };

  memoised.changed = false;
  memoised.reset = () => {
    hasValue = false;
    lastKey = undefined;
    lastValue = undefined;
    memoised.changed = false;
  };
  return memoised;
}

function computeHrfStage(engine, state) {
  const hrfSeries =
    state.mode === "block"
      ? engine.convolveBlock(
          state.blockStart,
          state.blockDuration,
          1.0,
          TIMELINE_DT_S,
          TIMELINE_DURATION_S,
          false,
        )
      : engine.convolveEvents(
          state.events.map((onset) => ({ onset, amplitude: 1.0 })),
          TIMELINE_DT_S,
          TIMELINE_DURATION_S,
          false,
        );
  const peakInfo = findPeakAndUndershoot(hrfSeries, TIMELINE_DT_S);
  return { hrfSeries, peakInfo };
}

function computeDeconvStage(engine, showDeconvolution, hrfSeries) {
  if (!showDeconvolution) return null;
  const stride = 10;
  const coarse = [];
  for (let i = 0; i < hrfSeries.length; i += stride) coarse.push(hrfSeries[i]);
  const coarseRec = engine.deconvolve(coarse, TIMELINE_DT_S * stride, 0.015);
  const deconvSeries = new Array(hrfSeries.length);
  for (let i = 0; i < hrfSeries.length; i++) {
    const idx = Math.min(coarseRec.length - 1, Math.floor(i / stride));
    deconvSeries[i] = coarseRec[idx];
  }
  return deconvSeries;
}

function computeBalloonStage(engine, state) {
  const neuralDrive = buildNeuralDrive(state, TIMELINE_DURATION_S, TIMELINE_DT_S);
  const balloon = engine.simulateBalloon(
    neuralDrive,
    TIMELINE_DT_S,
    state.restingVolumeMl,
    3.0,
  );
  const balloonBoldPct = balloon.bold.map((b) => b * 100.0);
  const balloonSummary = summarizeBalloon(balloon, balloonBoldPct);
  return { balloon, balloonBoldPct, balloonSummary };
}

function computeWindkesselStage(engine, { resistance, compliance, impedance }) {
  return engine.simulateWindkessel({
    resistance,
    compliance,
    impedance,
    durationSeconds: PULSE_DURATION_S,
    dtSeconds: PULSE_DT_S,
  });
}

/**
 * Builds the five per-stage memos (HRF, deconvolution, Balloon–Windkessel,
 * active pulse wave, and compliant reference pulse) bound to `engine`.
 */
export function createHemodynamicsCache(engine) {
  const hrfMemo = memoLast(
    (state) =>
      state.mode === "block"
        ? ["block", state.blockStart, state.blockDuration]
        : ["events", ...state.events],
    (state) => computeHrfStage(engine, state),
  );

  const deconvMemo = memoLast(
    (showDeconvolution, hrfSeries) => [
      Boolean(showDeconvolution),
      showDeconvolution ? hrfSeries : null,
    ],
    (showDeconvolution, hrfSeries) =>
      computeDeconvStage(engine, showDeconvolution, hrfSeries),
  );

  const balloonMemo = memoLast(
    (state) =>
      state.mode === "block"
        ? ["block", state.blockStart, state.blockDuration, state.restingVolumeMl]
        : ["events", state.restingVolumeMl, ...state.events],
    (state) => computeBalloonStage(engine, state),
  );

  const pulseMemo = memoLast(
    (state) => [state.resistance, state.compliance, state.impedance],
    (state) =>
      computeWindkesselStage(engine, {
        resistance: state.resistance,
        compliance: state.compliance,
        impedance: state.impedance,
      }),
  );

  const compliantRefMemo = memoLast(
    (state) => state.resistance,
    (state) =>
      computeWindkesselStage(engine, {
        resistance: state.resistance,
        compliance: COMPLIANT_COMPLIANCE,
        impedance: 0.05,
      }),
  );

  return {
    evaluate(state) {
      const { hrfSeries, peakInfo } = hrfMemo(state);
      const deconvSeries = deconvMemo(state.showDeconvolution, hrfSeries);
      const { balloon, balloonBoldPct, balloonSummary } = balloonMemo(state);
      const pulse = pulseMemo(state);
      const compliantRef = compliantRefMemo(state);

      const changed = {
        hrf: hrfMemo.changed,
        deconv: deconvMemo.changed,
        balloon: balloonMemo.changed,
        pulse: pulseMemo.changed,
        compliantRef: compliantRefMemo.changed,
        timelineChart: hrfMemo.changed || deconvMemo.changed || balloonMemo.changed,
        balloonChart: balloonMemo.changed,
        pulseChart: pulseMemo.changed || compliantRefMemo.changed,
      };

      return {
        hrfSeries,
        peakInfo,
        deconvSeries,
        balloon,
        balloonBoldPct,
        balloonSummary,
        pulse,
        compliantRef,
        changed,
      };
    },
    reset() {
      hrfMemo.reset();
      deconvMemo.reset();
      balloonMemo.reset();
      pulseMemo.reset();
      compliantRefMemo.reset();
    },
  };
}
