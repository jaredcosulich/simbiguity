// charts.js — Canvas 2D scientific charts for the Learn engine demo.

import {
  divergingColor,
  drawAxes,
  scaleLinear,
  setupCanvas,
  strokeLine,
} from "./chart-primitives.js";

export { scaleLinear };

/** Panel 1A: Training loss curves for linear probe vs attentive probe. */
export function drawProbeLossChart(canvas, res) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 60, r: 16, t: 18, b: 36 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const maxStep = res.stepIdx[res.stepIdx.length - 1] || 80;
  const maxLoss = Math.max(
    1.5,
    ...res.linearLoss,
    ...res.attentiveLoss,
  );
  const yMax = Math.ceil(maxLoss * 4) / 4;

  const xTicks = [0, 0.25, 0.5, 0.75, 1].map((f) => ({
    frac: f,
    label: `${Math.round(f * maxStep)}`,
  }));
  const yTicks = [0, 0.25, 0.5, 0.75, 1].map((f) => ({
    frac: f,
    label: (f * yMax).toFixed(2),
  }));
  drawAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Gradient step", "Cross-entropy loss");

  strokeLine(ctx, res.stepIdx, res.linearLoss, 1, maxStep, 0, yMax, pad, plotW, plotH, "#64748b", 2.2);
  strokeLine(ctx, res.stepIdx, res.attentiveLoss, 1, maxStep, 0, yMax, pad, plotW, plotH, "#0f766e", 2.6);

  // Legend
  ctx.save();
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.fillStyle = "#64748b";
  ctx.fillRect(pad.l + plotW - 180, pad.t + 4, 12, 3);
  ctx.fillText("Linear (mean-pool)", pad.l + plotW - 163, pad.t + 9);
  ctx.fillStyle = "#0f766e";
  ctx.fillRect(pad.l + plotW - 180, pad.t + 20, 12, 3);
  ctx.fillText("Attentive probe", pad.l + plotW - 163, pad.t + 25);
  ctx.restore();
}

/** Panel 1B: Attention weights across the 12 tokens of a held-out recording. */
export function drawAttentionChart(canvas, res, taskMode) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 60, r: 16, t: 18, b: 36 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const weights = res.attentionWeights;
  const n = weights.length || 12;
  const xTicks = weights.map((_, i) => ({
    frac: (i + 0.5) / n,
    label: `t${i}`,
  }));
  const yTicks = [0, 0.25, 0.5, 0.75, 1].map((f) => ({
    frac: f,
    label: `${Math.round(f * 100)}%`,
  }));
  drawAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Recording token index", "Attention weight α");

  // Uniform mean-pool reference line (1 / n)
  const yUniform = scaleLinear(1 / n, 0, 1, pad.t + plotH, pad.t);
  ctx.save();
  ctx.strokeStyle = "#94a3b8";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(pad.l, yUniform);
  ctx.lineTo(pad.l + plotW, yUniform);
  ctx.stroke();
  ctx.setLineDash([]);
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillStyle = "#64748b";
  ctx.textAlign = "right";
  ctx.fillText(`Mean-pool weight (1/${n})`, pad.l + plotW - 4, yUniform - 6);

  const barW = (plotW / n) * 0.68;
  for (let i = 0; i < n; i++) {
    const cx = pad.l + ((i + 0.5) / n) * plotW;
    const bh = weights[i] * plotH;
    const isTarget = taskMode === 1 && i === res.metrics.trueEventToken;
    ctx.fillStyle = isTarget ? "#b91c1c" : "#0f766e";
    ctx.fillRect(cx - barW * 0.5, pad.t + plotH - bh, barW, bh);
    if (weights[i] >= 0.15) {
      ctx.fillStyle = "#1b1f27";
      ctx.font = "600 10px system-ui, sans-serif";
      ctx.textAlign = "center";
      ctx.fillText(`${(weights[i] * 100).toFixed(0)}%`, cx, pad.t + plotH - bh - 5);
    }
  }
  if (taskMode === 1) {
    ctx.fillStyle = "#b91c1c";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(`True event token: t${res.metrics.trueEventToken}`, pad.l + 8, pad.t + 12);
  }
  ctx.restore();
}

/** Panel 2A: Train vs held-out accuracy across feature counts. */
export function drawOverfitCurveChart(canvas, res) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 60, r: 16, t: 18, b: 36 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const maxF = Math.max(50, res.metrics.selectedFeatures);
  const xTicks = [0, 10, 20, 30, 40, 50].map((v) => ({
    frac: v / maxF,
    label: `${v}`,
  }));
  const yTicks = [0, 0.25, 0.5, 0.75, 1].map((f) => ({
    frac: f,
    label: `${Math.round(f * 100)}%`,
  }));
  drawAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Number of features (p)", "Accuracy");

  // Chance line (50%) and p = nTrain line
  const yChance = scaleLinear(0.5, 0, 1, pad.t + plotH, pad.t);
  const xN = scaleLinear(res.metrics.nTrain, 0, maxF, pad.l, pad.l + plotW);
  ctx.save();
  ctx.strokeStyle = "#94a3b8";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(pad.l, yChance);
  ctx.lineTo(pad.l + plotW, yChance);
  ctx.moveTo(xN, pad.t);
  ctx.lineTo(xN, pad.t + plotH);
  ctx.stroke();
  ctx.setLineDash([]);
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillStyle = "#64748b";
  ctx.textAlign = "left";
  ctx.fillText(`p = N (${res.metrics.nTrain})`, Math.min(xN + 4, pad.l + plotW - 72), pad.t + 12);
  ctx.textAlign = "right";
  ctx.fillText("Chance (50%)", pad.l + plotW - 4, yChance - 5);
  ctx.restore();

  strokeLine(ctx, res.featureCounts, res.trainAcc, 0, maxF, 0, 1, pad, plotW, plotH, "#b91c1c", 2.5);
  strokeLine(ctx, res.featureCounts, res.testAcc, 0, maxF, 0, 1, pad, plotW, plotH, "#0f766e", 2.5);

  // Selected feature count marker
  const sx = scaleLinear(res.metrics.selectedFeatures, 0, maxF, pad.l, pad.l + plotW);
  const syTr = scaleLinear(res.metrics.selectedTrainAcc, 0, 1, pad.t + plotH, pad.t);
  const syTe = scaleLinear(res.metrics.selectedTestAcc, 0, 1, pad.t + plotH, pad.t);
  ctx.save();
  ctx.fillStyle = "#b91c1c";
  ctx.beginPath();
  ctx.arc(sx, syTr, 4.5, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = "#0f766e";
  ctx.beginPath();
  ctx.arc(sx, syTe, 4.5, 0, Math.PI * 2);
  ctx.fill();

  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillStyle = "#b91c1c";
  ctx.fillText("● Training accuracy", pad.l + plotW - 8, pad.t + plotH - 26);
  ctx.fillStyle = "#0f766e";
  ctx.fillText("● Held-out accuracy", pad.l + plotW - 8, pad.t + plotH - 10);
  ctx.restore();
}

/** Panel 2B: Learned feature weights (first 2 signal vs remaining noise features). */
export function drawOverfitWeightsChart(canvas, res) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 60, r: 16, t: 18, b: 36 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const weights = res.weights;
  const n = weights.length || 1;
  const maxAbs = Math.max(0.5, ...weights.map((v) => Math.abs(v)));
  const xTicks = [0, 0.25, 0.5, 0.75, 1].map((f) => ({
    frac: f,
    label: `${Math.max(1, Math.round(f * n))}`,
  }));
  const yTicks = [-1, -0.5, 0, 0.5, 1].map((s) => ({
    frac: (s + 1) * 0.5,
    label: (s * maxAbs).toFixed(1),
  }));
  drawAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Feature index (1–2 signal, 3+ noise)", "Weight w");

  const y0 = scaleLinear(0, -maxAbs, maxAbs, pad.t + plotH, pad.t);
  const barW = Math.max(2, (plotW / n) * 0.72);
  ctx.save();
  for (let i = 0; i < n; i++) {
    const cx = pad.l + ((i + 0.5) / n) * plotW;
    const py = scaleLinear(weights[i], -maxAbs, maxAbs, pad.t + plotH, pad.t);
    ctx.fillStyle = i < 2 ? "#0f766e" : "#dc2626";
    ctx.fillRect(cx - barW * 0.5, Math.min(py, y0), barW, Math.max(1.5, Math.abs(py - y0)));
  }
  ctx.restore();
}

/** Panel 3A: Side-by-side Original | Masked | Restored 8-channel × 12-step heatmaps. */
export function drawMaskedHeatmaps(canvas, res) {
  const { ctx, w, h } = setupCanvas(canvas);
  const { channels, timeSteps, original, mask, restored } = res;
  const maxAbs = Math.max(1.0, ...original.map((v) => Math.abs(v)));

  const titles = [
    "1. Original recording",
    `2. Masked (${Math.round(res.metrics.maskRatio * 100)}% hidden)`,
    `3. Restored (R² = ${res.metrics.maskedR2.toFixed(2)})`,
  ];
  const gap = 16;
  const padL = 30;
  const padR = 12;
  const padT = 26;
  const padB = 22;
  const panelW = (w - padL - padR - gap * 2) / 3;
  const panelH = h - padT - padB;
  const cellW = panelW / timeSteps;
  const cellH = panelH / channels;

  ctx.save();
  for (let p = 0; p < 3; p++) {
    const ox = padL + p * (panelW + gap);
    ctx.fillStyle = "#1b1f27";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(titles[p], ox, 16);

    for (let t = 0; t < timeSteps; t++) {
      for (let ch = 0; ch < channels; ch++) {
        const idx = t * channels + ch;
        const x = ox + t * cellW;
        const y = padT + ch * cellH;
        if (p === 1 && mask[idx]) {
          ctx.fillStyle = "#e5e3dc";
          ctx.fillRect(x + 0.5, y + 0.5, cellW - 1, cellH - 1);
          ctx.strokeStyle = "#c7c4ba";
          ctx.lineWidth = 0.8;
          ctx.beginPath();
          ctx.moveTo(x + 1, y + 1);
          ctx.lineTo(x + cellW - 1, y + cellH - 1);
          ctx.stroke();
        } else {
          const val = p === 0 ? original[idx] : p === 1 ? original[idx] : restored[idx];
          ctx.fillStyle = divergingColor(val, maxAbs);
          ctx.fillRect(x + 0.5, y + 0.5, cellW - 1, cellH - 1);
        }
      }
    }
    ctx.strokeStyle = "#cbd5e1";
    ctx.lineWidth = 1;
    ctx.strokeRect(ox, padT, panelW, panelH);
  }

  ctx.fillStyle = "#5b6170";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  for (let ch = 0; ch < channels; ch++) {
    ctx.fillText(`c${ch + 1}`, padL - 5, padT + (ch + 0.5) * cellH);
  }
  ctx.restore();
}

/** Panel 3B: RVQ per-level MSE bar chart showing strict error reduction. */
export function drawRvqErrorChart(canvas, res) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 62, r: 16, t: 18, b: 36 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const mses = res.rvqMses;
  const n = mses.length || 1;
  const yMax = Math.max(0.1, ...mses) * 1.15;
  const xTicks = mses.map((_, i) => ({
    frac: (i + 0.5) / n,
    label: `Level ${i + 1}`,
  }));
  const yTicks = [0, 0.25, 0.5, 0.75, 1].map((f) => ({
    frac: f,
    label: (f * yMax).toFixed(2),
  }));
  drawAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "RVQ codebook depth", "Quantisation MSE");

  const barW = Math.min(54, (plotW / n) * 0.55);
  ctx.save();
  for (let i = 0; i < n; i++) {
    const cx = pad.l + ((i + 0.5) / n) * plotW;
    const bh = (mses[i] / yMax) * plotH;
    ctx.fillStyle = "#0f766e";
    ctx.fillRect(cx - barW * 0.5, pad.t + plotH - bh, barW, bh);
    ctx.fillStyle = "#1b1f27";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(mses[i].toFixed(3), cx, pad.t + plotH - bh - 6);
  }
  ctx.restore();
}

/** Panel 4A: Log–log scaling law plot L(C) = a · C^p. */
export function drawScalingLawChart(canvas, res) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 64, r: 20, t: 18, b: 38 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const logC = res.paramCounts.map((c) => Math.log10(Math.max(1, c)));
  const logL = res.testLosses.map((l) => Math.log10(Math.max(1e-4, l)));
  const logFit = res.fittedLosses.map((l) => Math.log10(Math.max(1e-4, l)));

  const x0 = Math.min(...logC) - 0.1;
  const x1 = Math.max(...logC) + 0.1;
  const y0 = Math.min(...logL, ...logFit) - 0.1;
  const y1 = Math.max(...logL, ...logFit) + 0.1;

  const xTicks = res.paramCounts.map((c, i) => ({
    frac: (logC[i] - x0) / (x1 - x0),
    label: `${Math.round(c)}`,
  }));
  const yTicks = [0, 0.33, 0.67, 1].map((f) => {
    const val = Math.pow(10, y0 + f * (y1 - y0));
    return {
      frac: f,
      label: val < 0.1 ? val.toFixed(3) : val.toFixed(2),
    };
  });
  drawAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Model parameters C (log scale)", "Held-out loss L (log)");

  // Fitted power-law line
  strokeLine(ctx, logC, logFit, x0, x1, y0, y1, pad, plotW, plotH, "#b91c1c", 2.2);

  // Measured points
  ctx.save();
  for (let i = 0; i < logC.length; i++) {
    const px = scaleLinear(logC[i], x0, x1, pad.l, pad.l + plotW);
    const py = scaleLinear(logL[i], y0, y1, pad.t + plotH, pad.t);
    ctx.fillStyle = "#0f766e";
    ctx.beginPath();
    ctx.arc(px, py, 5, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.5;
    ctx.stroke();
  }
  ctx.fillStyle = "#b91c1c";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillText(
    `L = ${res.metrics.coeff.toFixed(2)} · C^(${res.metrics.exponent.toFixed(3)})  (R² = ${res.metrics.rSquared.toFixed(3)})`,
    pad.l + plotW - 6,
    pad.t + 14,
  );
  ctx.restore();
}

/** Panel 4B: Held-out accuracy across the five model sizes. */
export function drawScalingAccuracyChart(canvas, res) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 60, r: 16, t: 18, b: 36 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const n = res.paramCounts.length || 5;
  const xTicks = res.paramCounts.map((c, i) => ({
    frac: (i + 0.5) / n,
    label: `${Math.round(c)}p`,
  }));
  const yTicks = [0, 0.25, 0.5, 0.75, 1].map((f) => ({
    frac: f,
    label: `${Math.round(f * 100)}%`,
  }));
  drawAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "MLP size (parameter count)", "Held-out accuracy");

  const barW = Math.min(48, (plotW / n) * 0.58);
  ctx.save();
  for (let i = 0; i < n; i++) {
    const cx = pad.l + ((i + 0.5) / n) * plotW;
    const bh = res.testAccs[i] * plotH;
    ctx.fillStyle = "#0f766e";
    ctx.fillRect(cx - barW * 0.5, pad.t + plotH - bh, barW, bh);
    ctx.fillStyle = "#1b1f27";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(`${(res.testAccs[i] * 100).toFixed(0)}%`, cx, pad.t + plotH - bh - 5);
  }
  ctx.restore();
}
