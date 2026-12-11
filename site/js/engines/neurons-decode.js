// neurons-decode.js — pure decoders for simbiguity-neurons-wasm flat f64 buffers.

/**
 * Decodes interleaved `[t, v, m, h, n, iExt]` Hodgkin-Huxley trace data
 * and its 8-element summary metrics array.
 */
export function decodeHh(flat, met, n) {
  const tMs = new Array(n);
  const vMv = new Array(n);
  const m = new Array(n);
  const h = new Array(n);
  const nGate = new Array(n);
  const iExt = new Array(n);
  for (let i = 0; i < n; i++) {
    const b = i * 6;
    tMs[i] = flat[b];
    vMv[i] = flat[b + 1];
    m[i] = flat[b + 2];
    h[i] = flat[b + 3];
    nGate[i] = flat[b + 4];
    iExt[i] = flat[b + 5];
  }
  return {
    tMs,
    vMv,
    m,
    h,
    n: nGate,
    iExt,
    metrics: {
      restMv: met[0],
      peakMv: met[1],
      minMv: met[2],
      spikeCount: met[3],
      firstSpikeMs: met[4] >= 0 ? met[4] : null,
      secondSpikeMs: met[5] >= 0 ? met[5] : null,
      phiTemp: met[6],
    },
  };
}

/**
 * Decodes interleaved `[currentNa, simulatedHz, analyticHz]` LIF f-I curve
 * points and its 8-element summary metrics array.
 */
export function decodeFiCurve(flat, met, n) {
  const currentsNa = new Array(n);
  const simulatedHz = new Array(n);
  const analyticHz = new Array(n);
  for (let i = 0; i < n; i++) {
    const b = i * 3;
    currentsNa[i] = flat[b];
    simulatedHz[i] = flat[b + 1];
    analyticHz[i] = flat[b + 2];
  }
  return {
    currentsNa,
    simulatedHz,
    analyticHz,
    metrics: {
      rheobaseNa: met[0],
      rateAt2NaHz: met[1],
      capacitanceNf: met[2],
      maxRateHz: met[3],
    },
  };
}

/**
 * Decodes packed axon propagation spacetime output buffer and metrics.
 */
export function decodeAxonPropagate(flat, met) {
  const nComp = Math.round(met[0]);
  const nFrames = Math.round(met[1]);
  const elecA = Math.round(met[2]);
  const elecB = Math.round(met[3]);

  let off = 0;
  const positionsMm = flat.slice(off, off + nComp);
  off += nComp;
  const isActive = flat.slice(off, off + nComp).map((v) => v > 0.5);
  off += nComp;
  const frameTimesMs = flat.slice(off, off + nFrames);
  off += nFrames;
  const voltageMatrix = new Array(nFrames);
  for (let f = 0; f < nFrames; f++) {
    voltageMatrix[f] = flat.slice(off + f * nComp, off + (f + 1) * nComp);
  }
  off += nFrames * nComp;
  const elecAV = new Array(nFrames);
  const elecBV = new Array(nFrames);
  for (let f = 0; f < nFrames; f++) {
    elecAV[f] = flat[off + f * 2];
    elecBV[f] = flat[off + f * 2 + 1];
  }

  return {
    positionsMm,
    isActive,
    frameTimesMs,
    voltageMatrix,
    elecAV,
    elecBV,
    metrics: {
      nComp,
      nFrames,
      elecA,
      elecB,
      elecAPosMm: positionsMm[elecA] ?? 0,
      elecBPosMm: positionsMm[elecB] ?? 0,
      arrivalAMs: met[4] >= 0 ? met[4] : null,
      arrivalBMs: met[5] >= 0 ? met[5] : null,
      velocityMPerS: met[6],
      totalLengthMm: met[7],
    },
  };
}

/**
 * Decodes interleaved `[tMs, nearTraceMv, farTraceMv]` Helmholtz experiment
 * output and its 8-element summary metrics array.
 */
export function decodeHelmholtz(flat, met, n) {
  const tMs = new Array(n);
  const nearTraceMv = new Array(n);
  const farTraceMv = new Array(n);
  for (let i = 0; i < n; i++) {
    const b = i * 3;
    tMs[i] = flat[b];
    nearTraceMv[i] = flat[b + 1];
    farTraceMv[i] = flat[b + 2];
  }
  return {
    tMs,
    nearTraceMv,
    farTraceMv,
    metrics: {
      separationMm: met[0],
      nearLatencyMs: met[1] >= 0 ? met[1] : null,
      farLatencyMs: met[2] >= 0 ? met[2] : null,
      deltaLatencyMs: met[3],
      velocityMPerS: met[4],
      nearPosMm: met[5],
      farPosMm: met[6],
      recPosMm: met[7],
    },
  };
}

/**
 * Decodes interleaved `[tMs, vAMv, vBMv, gAB, gBA]` half-centre oscillator
 * output and its 8-element summary metrics array.
 */
export function decodeOscillator(flat, met, n) {
  const tMs = new Array(n);
  const vAMv = new Array(n);
  const vBMv = new Array(n);
  const gAB = new Array(n);
  const gBA = new Array(n);
  for (let i = 0; i < n; i++) {
    const b = i * 5;
    tMs[i] = flat[b];
    vAMv[i] = flat[b + 1];
    vBMv[i] = flat[b + 2];
    gAB[i] = flat[b + 3];
    gBA[i] = flat[b + 4];
  }
  return {
    tMs,
    vAMv,
    vBMv,
    gAB,
    gBA,
    metrics: {
      spikesA: Math.round(met[0]),
      spikesB: Math.round(met[1]),
      alternations: Math.round(met[2]),
      meanPeriodMs: met[3],
    },
  };
}
