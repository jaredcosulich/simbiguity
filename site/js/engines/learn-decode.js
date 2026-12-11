// learn-decode.js — pure decoders for simbiguity-learn-wasm output buffers.

/** Decodes `learn_probe_compare` output + metrics. */
export function decodeProbeCompare(out, metrics) {
  const steps = Math.round(metrics[5] || 0);
  const seqLen = Math.round(metrics[6] || 12);
  const channels = 8;

  const stepIdx = [];
  const linearLoss = [];
  const attentiveLoss = [];
  let cursor = 0;
  for (let i = 0; i < steps; i++) {
    stepIdx.push(out[cursor++]);
    linearLoss.push(out[cursor++]);
    attentiveLoss.push(out[cursor++]);
  }

  const attentionWeights = [];
  for (let t = 0; t < seqLen; t++) {
    attentionWeights.push(out[cursor++] ?? 0);
  }

  const sampleRecording = [];
  for (let t = 0; t < seqLen; t++) {
    const row = [];
    for (let ch = 0; ch < channels; ch++) {
      row.push(out[cursor++] ?? 0);
    }
    sampleRecording.push(row);
  }

  return {
    stepIdx,
    linearLoss,
    attentiveLoss,
    attentionWeights,
    sampleRecording,
    metrics: {
      linearTrainAcc: metrics[0],
      linearTestAcc: metrics[1],
      attentiveTrainAcc: metrics[2],
      attentiveTestAcc: metrics[3],
      shuffledAcc: metrics[4],
      steps,
      seqLen,
      trueEventToken: Math.round(metrics[7] || 0),
      peakAttentionToken: Math.round(metrics[8] || 0),
      peakAttentionWeight: metrics[9],
    },
  };
}

/** Decodes `learn_overfit_sweep` output + metrics. */
export function decodeOverfitSweep(out, metrics) {
  const selectedFeatures = Math.round(metrics[0] || 0);
  const nPoints = Math.round(metrics[6] || 0);
  const featureCounts = [];
  const trainAcc = [];
  const testAcc = [];
  let cursor = 0;
  for (let i = 0; i < nPoints; i++) {
    featureCounts.push(out[cursor++]);
    trainAcc.push(out[cursor++]);
    testAcc.push(out[cursor++]);
  }
  const weights = [];
  for (let j = 0; j < selectedFeatures; j++) {
    weights.push(out[cursor++] ?? 0);
  }

  return {
    featureCounts,
    trainAcc,
    testAcc,
    weights,
    metrics: {
      selectedFeatures,
      nTrain: Math.round(metrics[1] || 0),
      selectedTrainAcc: metrics[2],
      selectedTestAcc: metrics[3],
      shuffledTestAcc: metrics[4],
      l2: metrics[5],
      nPoints,
    },
  };
}

/** Decodes `learn_masked_restore` output + metrics. */
export function decodeMaskedRestore(out, metrics) {
  const totalCells = Math.round(metrics[4] || 96);
  const rvqLevels = Math.round(metrics[5] || 3);
  const channels = Math.round(metrics[8] || 8);
  const timeSteps = Math.round(metrics[9] || 12);

  let cursor = 0;
  const original = out.slice(cursor, cursor + totalCells);
  cursor += totalCells;
  const mask = out.slice(cursor, cursor + totalCells).map((v) => v > 0.5);
  cursor += totalCells;
  const masked = out.slice(cursor, cursor + totalCells);
  cursor += totalCells;
  const restored = out.slice(cursor, cursor + totalCells);
  cursor += totalCells;
  const rvqMses = out.slice(cursor, cursor + rvqLevels);

  return {
    original,
    mask,
    masked,
    restored,
    rvqMses,
    channels,
    timeSteps,
    metrics: {
      maskRatio: metrics[0],
      maskedR2: metrics[1],
      maskedMse: metrics[2],
      hiddenCount: Math.round(metrics[3] || 0),
      totalCells,
      rvqLevels,
      rvqMseLevel1: metrics[6],
      rvqMseLast: metrics[7],
    },
  };
}

/** Decodes `learn_scaling_law` output + metrics. */
export function decodeScalingLaw(out, metrics) {
  const count = Math.round(metrics[6] || 5);
  const paramCounts = [];
  const testLosses = [];
  const testAccs = [];
  const fittedLosses = [];
  let cursor = 0;
  for (let i = 0; i < count; i++) {
    paramCounts.push(out[cursor++]);
    testLosses.push(out[cursor++]);
    testAccs.push(out[cursor++]);
    fittedLosses.push(out[cursor++]);
  }
  return {
    paramCounts,
    testLosses,
    testAccs,
    fittedLosses,
    metrics: {
      coeff: metrics[0],
      exponent: metrics[1],
      rSquared: metrics[2],
      minLoss: metrics[3],
      maxLoss: metrics[4],
      bestAcc: metrics[5],
      count,
    },
  };
}
