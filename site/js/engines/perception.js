// perception.js — browser API for simbiguity-perception-wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";

/** Export prefix of the perception bridge. */
export const ENGINE = "perception";

/** Browser ABI version spoken by this module (`perception_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of `simbiguity_perception_wasm.wasm`, checked at load time. */
export const EXPORTS = Object.freeze([
  "perception_abi_version",
  "perception_alloc_f64",
  "perception_donders_from_samples",
  "perception_free_f64",
  "perception_last_error_len",
  "perception_last_error_ptr",
  "perception_out_len",
  "perception_out_ptr",
  "perception_reaction_eval",
  "perception_retinotopy_compare",
  "perception_retinotopy_forward",
  "perception_retinotopy_inverse",
  "perception_retinotopy_point",
  "perception_sdt_eval",
  "perception_sdt_from_rates",
  "perception_staircase_replay",
  "perception_staircase_run",
  "perception_weber_eval",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the perception WASM bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} [source]
 */
export async function loadPerception(
  source = new URL("../../pkg/simbiguity_perception_wasm.wasm", import.meta.url),
) {
  return perceptionApi(await loadBridge(source, SPEC));
}

/** Wraps already-instantiated exports after ABI checks. */
export function perceptionFromExports(exports) {
  return perceptionApi(bridgeFromExports(exports, SPEC));
}

/** Encodes a hemisphere string (`"left"` | `"right"`) into the WASM ABI code. */
export function encodeHemisphere(hemisphere) {
  return hemisphere === "right" ? 1 : 0;
}

/** Encodes a monocular eye string (`"none"` | `"left"` | `"right"`) into the WASM ABI code. */
export function encodeMonocularEye(monocularEye) {
  return monocularEye === "left" ? 1 : monocularEye === "right" ? 2 : 0;
}

/** Decodes raw output from `perception_sdt_eval`. */
export function decodeSdtOutput(raw, dPrime, critA, critB) {
  const [hitA, faA, betaA, hitB, faB, betaB, auc, twoAfcPc] = raw;
  const nRoc = Math.round(raw[8]);
  const roc = [];
  let idx = 9;
  for (let i = 0; i < nRoc; i++) {
    roc.push({ fa: raw[idx++], hit: raw[idx++] });
  }
  const nPdf = Math.round(raw[idx++]);
  const pdf = [];
  for (let i = 0; i < nPdf; i++) {
    pdf.push({ x: raw[idx++], noise: raw[idx++], signal: raw[idx++] });
  }
  return {
    observerA: { criterion: critA, hitRate: hitA, falseAlarmRate: faA, beta: betaA },
    observerB: { criterion: critB, hitRate: hitB, falseAlarmRate: faB, beta: betaB },
    dPrime,
    auc,
    twoAfcPc,
    roc,
    pdf,
  };
}

function decodeTrialHistory(raw, startIdx, count) {
  const history = [];
  let idx = startIdx;
  for (let i = 0; i < count; i++) {
    history.push({
      trial: i + 1,
      stimulus: raw[idx++],
      correct: raw[idx++] >= 0.5,
      reversal: raw[idx++] >= 0.5,
    });
  }
  return history;
}

/** Decodes raw output from `perception_staircase_run`. */
export function decodeStaircaseRunOutput(raw) {
  const [targetProp, trueStimulus, estimatedThreshold, evalAtEstimate, reversalCount, n] = raw;
  return {
    targetProp,
    trueStimulus,
    estimatedThreshold,
    evalAtEstimate,
    reversalCount: Math.round(reversalCount),
    history: decodeTrialHistory(raw, 6, Math.round(n)),
  };
}

/** Decodes raw output from `perception_staircase_replay`. */
export function decodeStaircaseReplayOutput(raw) {
  const [nextStimulus, est, reversalCount, n] = raw;
  return {
    nextStimulus,
    estimatedThreshold: Number.isFinite(est) ? est : null,
    reversalCount: Math.round(reversalCount),
    history: decodeTrialHistory(raw, 4, Math.round(n)),
  };
}

/** Decodes raw output from `perception_reaction_eval`. */
export function decodeReactionOutput(raw) {
  const [simpleMean, choiceMean, decisionTime, stdError, simpleTheoMean, choiceTheoMean] = raw;
  const hick = [];
  for (let i = 0; i < 8; i++) {
    hick.push({ choices: i + 1, rt: raw[6 + i] });
  }
  let idx = 14;
  const nPdf = Math.round(raw[idx++]);
  const pdf = [];
  for (let i = 0; i < nPdf; i++) {
    pdf.push({ t: raw[idx++], simple: raw[idx++], choice: raw[idx++] });
  }
  const nSamples = Math.round(raw[idx++]);
  const simpleSamples = new Array(nSamples);
  const choiceSamples = new Array(nSamples);
  for (let i = 0; i < nSamples; i++) {
    simpleSamples[i] = raw[idx++];
    choiceSamples[i] = raw[idx++];
  }
  return {
    simpleMean,
    choiceMean,
    decisionTime,
    stdError,
    simpleTheoMean,
    choiceTheoMean,
    hick,
    pdf,
    simpleSamples,
    choiceSamples,
  };
}

/** Decodes raw output from `perception_retinotopy_forward`. */
export function decodeRetinotopyForwardOutput(raw) {
  const [projX, projY, projEcc, mag, dist10, n] = raw;
  const points = [];
  let idx = 6;
  for (let i = 0; i < Math.round(n); i++) {
    points.push({ x: raw[idx++], y: raw[idx++], flag: Math.round(raw[idx++]) });
  }
  return {
    projectedCenter: Number.isFinite(projX) ? { x: projX, y: projY, ecc: projEcc, magnification: mag } : null,
    dist10Mm: dist10,
    points,
  };
}

/** Decodes raw output from `perception_retinotopy_inverse`. */
export function decodeRetinotopyInverseOutput(raw) {
  const count = Math.round(raw[0]);
  const candidates = [];
  let idx = 1;
  for (let i = 0; i < count; i++) {
    candidates.push({
      hemisphere: raw[idx++] < 0.5 ? "left" : "right",
      uMm: raw[idx++],
      vMm: raw[idx++],
      radiusMm: raw[idx++],
      iou: raw[idx++],
      extendsBeyond: raw[idx++] >= 0.5,
    });
  }
  return candidates;
}

/** Decodes raw output from `perception_retinotopy_compare`. */
export function decodeRetinotopyCompareOutput(raw) {
  const [iou, countA, countB, n] = raw;
  const points = [];
  let idx = 4;
  for (let i = 0; i < Math.round(n); i++) {
    points.push({ x: raw[idx++], y: raw[idx++], mask: Math.round(raw[idx++]) });
  }
  return { iou, countA: Math.round(countA), countB: Math.round(countB), points };
}

function withF64Array(bridge, values, fn) {
  const w = bridge.exports;
  const len = values.length;
  const ptr = len > 0 ? w.perception_alloc_f64(len) : 0;
  if (len > 0) bridge.f64(ptr, len).set(values);
  try {
    return fn(ptr, len);
  } finally {
    if (len > 0) w.perception_free_f64(ptr, len);
  }
}

function readOut(bridge) {
  const w = bridge.exports;
  const ptr = w.perception_out_ptr();
  const len = w.perception_out_len();
  return len > 0 ? Array.from(bridge.f64(ptr, len)) : [];
}

function perceptionApi(bridge) {
  const w = bridge.exports;
  return {
    bridge,

    weberEval(intensity, weberK, thresholdI0 = 1.0, stevensExp = 1.0) {
      bridge.check(w.perception_weber_eval(intensity, weberK, thresholdI0, stevensExp));
      const [jndVal, fechner, stevens] = readOut(bridge);
      return { jnd: jndVal, fechner, stevens };
    },

    sdtEval(dPrime, critA, critB, rocPoints = 65) {
      bridge.check(w.perception_sdt_eval(dPrime, critA, critB, rocPoints));
      return decodeSdtOutput(readOut(bridge), dPrime, critA, critB);
    },

    sdtFromRates(hitRate, falseAlarmRate) {
      bridge.check(w.perception_sdt_from_rates(hitRate, falseAlarmRate));
      const [dPrime, criterion, beta, auc] = readOut(bridge);
      return { dPrime, criterion, beta, auc };
    },

    runStaircase(o = {}) {
      bridge.check(
        w.perception_staircase_run(
          o.down ?? 2, o.up ?? 1, o.initial ?? 0.35, o.stepDelta ?? 0.02,
          o.minStim ?? 0.01, o.maxStim ?? 0.5, o.obsThreshold ?? 0.08,
          o.obsSigma ?? 0.04, o.guess ?? 0.5, o.trials ?? 60, (o.seed ?? 42) >>> 0,
        ),
      );
      return decodeStaircaseRunOutput(readOut(bridge));
    },

    replayStaircase(responses, o = {}) {
      const nums = responses.map((r) => (r ? 1.0 : 0.0));
      return withF64Array(bridge, nums, (ptr, len) => {
        bridge.check(
          w.perception_staircase_replay(
            ptr, len, o.down ?? 2, o.up ?? 1, o.initial ?? 0.24,
            o.stepDelta ?? 0.02, o.minStim ?? 0.01, o.maxStim ?? 0.45,
          ),
        );
        return decodeStaircaseReplayOutput(readOut(bridge));
      });
    },

    reactionEval(o = {}) {
      bridge.check(
        w.perception_reaction_eval(
          o.simpleMu ?? 0.175, o.simpleSigma ?? 0.014, o.simpleTau ?? 0.025,
          o.choiceMu ?? 0.24, o.choiceSigma ?? 0.018, o.choiceTau ?? 0.04,
          o.trials ?? 200, (o.seed ?? 7) >>> 0, o.hickA ?? 0.2, o.hickB ?? 0.15,
        ),
      );
      return decodeReactionOutput(readOut(bridge));
    },

    dondersFromSamples(simpleSeconds, choiceSeconds) {
      return withF64Array(bridge, simpleSeconds, (sPtr, sLen) =>
        withF64Array(bridge, choiceSeconds, (cPtr, cLen) => {
          bridge.check(w.perception_donders_from_samples(sPtr, sLen, cPtr, cLen));
          const [simpleMean, choiceMean, decisionTime, stdError] = readOut(bridge);
          return { simpleMean, choiceMean, decisionTime, stdError };
        }),
      );
    },

    retinotopyPoint(xDeg, yDeg) {
      bridge.check(w.perception_retinotopy_point(xDeg, yDeg));
      const [hemi, uMm, vMm, magnification] = readOut(bridge);
      return { hemisphere: hemi < 0.5 ? "left" : "right", uMm, vMm, magnification };
    },

    retinotopyForward(o = {}) {
      bridge.check(
        w.perception_retinotopy_forward(
          encodeHemisphere(o.hemisphere ?? "left"),
          o.uMm ?? 12.0, o.vMm ?? 0.0, o.radiusMm ?? 7.0,
          encodeMonocularEye(o.monocularEye ?? "none"),
          o.gridRadiusDeg ?? 24.0, o.gridStepDeg ?? 0.75,
        ),
      );
      return decodeRetinotopyForwardOutput(readOut(bridge));
    },

    retinotopyInverse(visualPoints, o = {}) {
      const flat = [];
      for (const p of visualPoints) flat.push(p.x, p.y);
      return withF64Array(bridge, flat, (ptr) => {
        bridge.check(
          w.perception_retinotopy_inverse(
            ptr, visualPoints.length, encodeMonocularEye(o.monocularEye ?? "none"),
            o.gridRadiusDeg ?? 24.0, o.gridStepDeg ?? 1.0,
          ),
        );
        return decodeRetinotopyInverseOutput(readOut(bridge));
      });
    },

    retinotopyCompare(o) {
      bridge.check(
        w.perception_retinotopy_compare(
          encodeHemisphere(o.hemisphere ?? "left"),
          o.lesionA.uMm, o.lesionA.vMm, o.lesionA.radiusMm,
          o.lesionB.uMm, o.lesionB.vMm, o.lesionB.radiusMm,
          encodeMonocularEye(o.monocularEye ?? "none"),
          o.gridRadiusDeg ?? 24.0, o.gridStepDeg ?? 0.75,
        ),
      );
      return decodeRetinotopyCompareOutput(readOut(bridge));
    },
  };
}
