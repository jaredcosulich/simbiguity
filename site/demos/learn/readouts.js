// readouts.js — pure metric readout formatters and panel defaults for the Learn demo.

export function defaultPresetForPanel(panel) {
  if (panel === "probes") return "clean-probes";
  if (panel === "overfit") return "overfitting";
  if (panel === "masked") return "masked-restore";
  return "scaling-law";
}

export function formatProbeReadouts(metrics) {
  return {
    "ro-lin-acc": `${(metrics.linearTestAcc * 100).toFixed(1)}%`,
    "ro-att-acc": `${(metrics.attentiveTestAcc * 100).toFixed(1)}%`,
    "ro-shuf-acc": `${(metrics.shuffledAcc * 100).toFixed(1)}%`,
    "ro-peak-attn": `t${metrics.peakAttentionToken} (${(metrics.peakAttentionWeight * 100).toFixed(0)}%)`,
  };
}

export function formatOverfitReadouts(metrics) {
  const gapPp = (metrics.selectedTrainAcc - metrics.selectedTestAcc) * 100;
  return {
    "ro-of-train": `${(metrics.selectedTrainAcc * 100).toFixed(1)}%`,
    "ro-of-test": `${(metrics.selectedTestAcc * 100).toFixed(1)}%`,
    "ro-of-gap": `${gapPp.toFixed(1)} pp`,
    "ro-of-shuf": `${(metrics.shuffledTestAcc * 100).toFixed(1)}%`,
  };
}

export function formatMaskedReadouts(metrics) {
  return {
    "ro-mask-r2": metrics.maskedR2.toFixed(3),
    "ro-mask-mse": metrics.maskedMse.toFixed(3),
    "ro-mask-hidden": `${metrics.hiddenCount} / ${metrics.totalCells}`,
    "ro-rvq-drop": `${metrics.rvqMseLevel1.toFixed(3)} → ${metrics.rvqMseLast.toFixed(3)}`,
  };
}

export function formatScalingReadouts(metrics) {
  return {
    "ro-scale-exp": metrics.exponent.toFixed(3),
    "ro-scale-r2": metrics.rSquared.toFixed(3),
    "ro-scale-loss": `${metrics.maxLoss.toFixed(2)} → ${metrics.minLoss.toFixed(2)}`,
    "ro-scale-best": `${(metrics.bestAcc * 100).toFixed(1)}%`,
  };
}
