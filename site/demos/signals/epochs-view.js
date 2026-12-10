// epochs-view.js — View 3 renderer: Event-locked trial averaging & root-N noise law.

import { drawAxes, drawPolyline, linearTicks, prepCanvas } from "./charts.js";
import { epochsInsightText, formatEpochsStats } from "./readouts.js";

const byId = (id) => document.getElementById(id);

function drawEvokedTrace(canvas, summary, trueErp, trial1, avgN) {
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 52, right: 24, top: 16, bottom: 38 };
  const pw = w - pad.left - pad.right;
  const ph = h - pad.top - pad.bottom;

  let maxAbs = 1.5;
  for (let i = 0; i < trial1.length; i++) {
    maxAbs = Math.max(maxAbs, Math.abs(trial1[i]) * 0.75, Math.abs(avgN[i]) * 1.15);
  }
  maxAbs = Math.max(1.5, Math.min(6.0, Math.ceil(maxAbs * 2) / 2));

  const zeroFrac = summary.baselineLen / (summary.epochLen - 1);
  ctx.fillStyle = "#f1f3f5";
  ctx.fillRect(pad.left, pad.top, pw * zeroFrac, ph);

  const xTicks = [
    { frac: 0, label: "-200" },
    { frac: 0.25, label: "0 ms" },
    { frac: 0.5, label: "+200" },
    { frac: 0.75, label: "+400" },
    { frac: 1.0, label: "+600" },
  ];
  const yTicks = linearTicks(-maxAbs, maxAbs, 5, (v) => v.toFixed(1));
  drawAxes(ctx, pad, w, h, "Time Relative to Event (ms)", "Amplitude", xTicks, yTicks);

  const zeroX = pad.left + pw * zeroFrac;
  ctx.save();
  ctx.strokeStyle = "#868e96";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(zeroX, pad.top);
  ctx.lineTo(zeroX, pad.top + ph);
  ctx.stroke();
  ctx.restore();

  drawPolyline(ctx, pad, w, h, trial1, -maxAbs, maxAbs, "#ced4da", 1.2);
  drawPolyline(ctx, pad, w, h, trueErp, -maxAbs, maxAbs, "#2b8a3e", 1.8, [5, 4]);
  drawPolyline(ctx, pad, w, h, avgN, -maxAbs, maxAbs, "#1971c2", 2.4);
}

function drawRootNLaw(canvas, summary, curve) {
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 52, right: 20, top: 16, bottom: 38 };
  const pw = w - pad.left - pad.right;
  const ph = h - pad.top - pad.bottom;
  const yMax = summary.noiseAmp * 1.15;
  const logMax = Math.log10(200);

  const xTicks = [1, 2, 5, 10, 20, 50, 100, 200].map((k) => ({
    frac: Math.log10(k) / logMax,
    label: `${k}`,
  }));
  const yTicks = linearTicks(0, yMax, 5, (v) => v.toFixed(2));
  drawAxes(ctx, pad, w, h, "Number of Averaged Trials N (log scale)", "Noise RMS", xTicks, yTicks);

  ctx.save();
  ctx.strokeStyle = "#495057";
  ctx.lineWidth = 1.8;
  ctx.setLineDash([5, 4]);
  ctx.beginPath();
  for (let i = 0; i <= 100; i++) {
    const frac = i / 100;
    const k = Math.pow(10, frac * logMax);
    const rmsVal = summary.noiseAmp / Math.sqrt(k);
    const px = pad.left + pw * frac;
    const py = pad.top + ph * (1 - Math.min(1, rmsVal / yMax));
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.stroke();
  ctx.restore();

  ctx.strokeStyle = "#e8590c";
  ctx.lineWidth = 2;
  ctx.beginPath();
  curve.forEach((pt, idx) => {
    const px = pad.left + pw * (Math.log10(pt.k) / logMax);
    const py = pad.top + ph * (1 - Math.min(1, pt.measuredRms / yMax));
    if (idx === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  });
  ctx.stroke();

  ctx.fillStyle = "#e8590c";
  for (const pt of curve) {
    const px = pad.left + pw * (Math.log10(pt.k) / logMax);
    const py = pad.top + ph * (1 - Math.min(1, pt.measuredRms / yMax));
    ctx.beginPath();
    ctx.arc(px, py, 4, 0, Math.PI * 2);
    ctx.fill();
  }

  const curX = pad.left + pw * (Math.log10(Math.max(1, summary.numTrials)) / logMax);
  const curY = pad.top + ph * (1 - Math.min(1, summary.avgRms / yMax));
  ctx.fillStyle = "#1971c2";
  ctx.strokeStyle = "#ffffff";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.arc(curX, curY, 6.5, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();
}

export function renderEpochsView(res) {
  const { summary, trueErp, trial1, avgN, curve } = res;
  const stats = formatEpochsStats(summary);
  byId("stat-e-rms1").textContent = stats.rms1;
  byId("stat-e-rmsn").textContent = stats.rmsN;
  byId("stat-e-theory").textContent = stats.theory;
  byId("stat-e-snr").textContent = stats.snr;

  drawEvokedTrace(byId("epochs-trace-canvas"), summary, trueErp, trial1, avgN);
  drawRootNLaw(byId("epochs-law-canvas"), summary, curve);
  byId("epochs-insight").textContent = epochsInsightText(summary);
}
