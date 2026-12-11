// charts.js — Canvas 2D scientific charts for the Neurons demo.

import {
  drawGridAndAxes,
  scaleLinear,
  setupCanvas,
  strokeSeries,
  voltageToRgb,
} from "./chart-primitives.js";

export { scaleLinear, voltageToRgb };

/** Draws the Hodgkin-Huxley membrane voltage trace with shaded current pulse(s) and gates. */
export function drawMembraneChart(canvas, hh) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 48, r: 16, t: 14, b: 34 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const tMax = hh.tMs[hh.tMs.length - 1] || 25;
  const vMin = -85;
  const vMax = 50;

  // Shade injected current intervals
  ctx.save();
  ctx.fillStyle = "rgba(185, 28, 28, 0.11)";
  let inPulse = false;
  let pulseStartPx = 0;
  for (let i = 0; i < hh.tMs.length; i++) {
    const active = hh.iExt[i] > 0.01;
    const px = scaleLinear(hh.tMs[i], 0, tMax, pad.l, pad.l + plotW);
    if (active && !inPulse) {
      inPulse = true;
      pulseStartPx = px;
    } else if (!active && inPulse) {
      inPulse = false;
      ctx.fillRect(pulseStartPx, pad.t, Math.max(2, px - pulseStartPx), plotH);
    }
  }
  if (inPulse) {
    ctx.fillRect(pulseStartPx, pad.t, pad.l + plotW - pulseStartPx, plotH);
  }
  ctx.restore();

  const xTicks = [0, 0.2, 0.4, 0.6, 0.8, 1].map((frac) => ({
    frac,
    label: `${(frac * tMax).toFixed(0)}`,
  }));
  const yVals = [-80, -65, -40, 0, 40];
  const yTicks = yVals.map((v) => ({
    frac: (v - vMin) / (vMax - vMin),
    label: `${v}`,
  }));
  drawGridAndAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Time (ms)", "Voltage (mV)");

  // Resting reference line (-65 mV)
  const yRest = scaleLinear(-65, vMin, vMax, pad.t + plotH, pad.t);
  ctx.save();
  ctx.strokeStyle = "#9ca3af";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(pad.l, yRest);
  ctx.lineTo(pad.l + plotW, yRest);
  ctx.stroke();
  ctx.restore();

  strokeSeries(ctx, hh.tMs, hh.vMv, 0, tMax, vMin, vMax, pad, plotW, plotH, "#b91c1c", 2.4);

  // Peak annotation if spike occurred
  if (hh.metrics.peakMv >= 20) {
    let peakIdx = 0;
    for (let i = 1; i < hh.vMv.length; i++) {
      if (hh.vMv[i] > hh.vMv[peakIdx]) peakIdx = i;
    }
    const px = scaleLinear(hh.tMs[peakIdx], 0, tMax, pad.l, pad.l + plotW);
    const py = scaleLinear(hh.vMv[peakIdx], vMin, vMax, pad.t + plotH, pad.t);
    ctx.save();
    ctx.fillStyle = "#b91c1c";
    ctx.beginPath();
    ctx.arc(px, py, 3.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(`+${hh.metrics.peakMv.toFixed(1)} mV`, Math.min(px + 6, w - 68), Math.max(py - 4, 16));
    ctx.restore();
  }
}

/** Draws the Hodgkin-Huxley m, h, n gating variables on [0, 1]. */
export function drawGatesChart(canvas, hh) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 50, r: 16, t: 12, b: 32 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;
  const tMax = hh.tMs[hh.tMs.length - 1] || 25;

  const xTicks = [0, 0.25, 0.5, 0.75, 1].map((frac) => ({
    frac,
    label: `${(frac * tMax).toFixed(0)}`,
  }));
  const yTicks = [0, 0.5, 1].map((v) => ({ frac: v, label: v.toFixed(1) }));
  drawGridAndAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Time (ms)", "Gate prob.");

  strokeSeries(ctx, hh.tMs, hh.m, 0, tMax, 0, 1, pad, plotW, plotH, "#d97706", 2.0);
  strokeSeries(ctx, hh.tMs, hh.h, 0, tMax, 0, 1, pad, plotW, plotH, "#2563eb", 2.0);
  strokeSeries(ctx, hh.tMs, hh.n, 0, tMax, 0, 1, pad, plotW, plotH, "#059669", 2.0);
}

/** Draws the LIF firing-rate vs current (f-I) curve with rheobase and 2 nA callouts. */
export function drawFiCurveChart(canvas, fi) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 48, r: 16, t: 14, b: 34 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const iMin = fi.currentsNa[0] ?? 0;
  const iMax = fi.currentsNa[fi.currentsNa.length - 1] ?? 4;
  const yMax = Math.max(120, Math.ceil((fi.metrics.maxRateHz * 1.1) / 25) * 25);

  const xTicks = [0, 1, 2, 3, 4].map((v) => ({
    frac: (v - iMin) / (iMax - iMin),
    label: `${v}`,
  }));
  const yTicks = [0, 0.25, 0.5, 0.75, 1].map((frac) => ({
    frac,
    label: `${Math.round(frac * yMax)}`,
  }));
  drawGridAndAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Injected current (nA)", "Firing rate (Hz)");

  // Rheobase vertical marker
  const rhX = scaleLinear(fi.metrics.rheobaseNa, iMin, iMax, pad.l, pad.l + plotW);
  ctx.save();
  ctx.strokeStyle = "#9ca3af";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(rhX, pad.t);
  ctx.lineTo(rhX, pad.t + plotH);
  ctx.stroke();
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(`I_rh = ${fi.metrics.rheobaseNa.toFixed(2)} nA`, rhX + 4, pad.t + 12);
  ctx.restore();

  // Analytic curve (solid) + simulated points (dots)
  strokeSeries(ctx, fi.currentsNa, fi.analyticHz, iMin, iMax, 0, yMax, pad, plotW, plotH, "#0f766e", 2.2);

  ctx.save();
  ctx.fillStyle = "#1b1f27";
  for (let i = 0; i < fi.currentsNa.length; i += 2) {
    const px = scaleLinear(fi.currentsNa[i], iMin, iMax, pad.l, pad.l + plotW);
    const py = scaleLinear(fi.simulatedHz[i], 0, yMax, pad.t + plotH, pad.t);
    ctx.beginPath();
    ctx.arc(px, py, 2.5, 0, Math.PI * 2);
    ctx.fill();
  }

  // Highlight 2.0 nA textbook benchmark
  const x2 = scaleLinear(2.0, iMin, iMax, pad.l, pad.l + plotW);
  const y2 = scaleLinear(fi.metrics.rateAt2NaHz, 0, yMax, pad.t + plotH, pad.t);
  ctx.fillStyle = "#b91c1c";
  ctx.beginPath();
  ctx.arc(x2, y2, 4, 0, Math.PI * 2);
  ctx.fill();
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(`${fi.metrics.rateAt2NaHz.toFixed(1)} Hz @ 2 nA`, x2 + 8, y2 + 16);
  ctx.restore();
}

/** Draws the axon spacetime voltage heatmap (x = distance along axon, y = time). */
export function drawAxonSpacetime(canvas, prop) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 48, r: 16, t: 18, b: 34 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const { positionsMm, isActive, frameTimesMs, voltageMatrix, metrics } = prop;
  const nComp = metrics.nComp;
  const nFrames = metrics.nFrames;
  const xMax = metrics.totalLengthMm || 1;
  const tMax = frameTimesMs[nFrames - 1] || 1;

  // Render cells cleanly
  const cellH = plotH / Math.max(1, nFrames);
  for (let f = 0; f < nFrames; f++) {
    const y = pad.t + (f / nFrames) * plotH;
    const row = voltageMatrix[f];
    for (let j = 0; j < nComp; j++) {
      const x0 =
        j === 0
          ? 0
          : 0.5 * (positionsMm[j - 1] + positionsMm[j]);
      const x1 =
        j === nComp - 1
          ? xMax
          : 0.5 * (positionsMm[j] + positionsMm[j + 1]);
      const px0 = scaleLinear(x0, 0, xMax, pad.l, pad.l + plotW);
      const px1 = scaleLinear(x1, 0, xMax, pad.l, pad.l + plotW);
      const [r, g, b] = voltageToRgb(row[j]);
      ctx.fillStyle = `rgb(${r},${g},${b})`;
      ctx.fillRect(px0, y, Math.max(1.5, px1 - px0 + 0.5), cellH + 0.6);
    }
  }

  // Mark nodes of Ranvier along top edge for myelinated axons
  const hasPassive = isActive.some((a) => !a);
  if (hasPassive) {
    ctx.save();
    ctx.fillStyle = "#f59e0b";
    for (let j = 0; j < nComp; j++) {
      if (isActive[j]) {
        const px = scaleLinear(positionsMm[j], 0, xMax, pad.l, pad.l + plotW);
        ctx.fillRect(px - 1.5, pad.t - 6, 3, 6);
      }
    }
    ctx.restore();
  }

  // Mark Electrodes A and B vertical lines
  const drawElec = (posMm, label, color) => {
    const px = scaleLinear(posMm, 0, xMax, pad.l, pad.l + plotW);
    ctx.save();
    ctx.strokeStyle = color;
    ctx.lineWidth = 1.6;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(px, pad.t);
    ctx.lineTo(px, pad.t + plotH);
    ctx.stroke();
    ctx.fillStyle = color;
    ctx.font = "700 11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(label, px, pad.t - 5);
    ctx.restore();
  };
  drawElec(metrics.elecAPosMm, "A", "#ffffff");
  drawElec(metrics.elecBPosMm, "B", "#fef08a");

  // Axes ticks (time increases top -> bottom)
  ctx.save();
  ctx.strokeStyle = "#bdb9ae";
  ctx.strokeRect(pad.l, pad.t, plotW, plotH);
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  for (const frac of [0, 0.25, 0.5, 0.75, 1]) {
    const x = pad.l + frac * plotW;
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    ctx.fillText(`${(frac * xMax).toFixed(1)}`, x, pad.t + plotH + 5);

    const y = pad.t + frac * plotH;
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    ctx.fillText(`${(frac * tMax).toFixed(1)}`, pad.l - 6, y);
  }
  ctx.textAlign = "center";
  ctx.textBaseline = "bottom";
  ctx.fillText("Position along axon (mm)", pad.l + plotW / 2, h - 2);
  ctx.save();
  ctx.translate(12, pad.t + plotH / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  ctx.fillText("Time (ms)", 0, 0);
  ctx.restore();
  ctx.restore();
}

/** Draws Electrode A vs B traces, or Helmholtz Near vs Far subtraction traces. */
export function drawAxonTraces(canvas, { times, traceA, traceB, labelA, labelB, tA, tB }) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 48, r: 16, t: 14, b: 34 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const tMax = times[times.length - 1] || 6;
  const vMin = -85;
  const vMax = 55;

  const xTicks = [0, 0.25, 0.5, 0.75, 1].map((frac) => ({
    frac,
    label: `${(frac * tMax).toFixed(1)}`,
  }));
  const yTicks = [-80, -65, 0, 40].map((v) => ({
    frac: (v - vMin) / (vMax - vMin),
    label: `${v}`,
  }));
  drawGridAndAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Time (ms)", "Voltage (mV)");

  strokeSeries(ctx, times, traceA, 0, tMax, vMin, vMax, pad, plotW, plotH, "#0f766e", 2.2);
  strokeSeries(ctx, times, traceB, 0, tMax, vMin, vMax, pad, plotW, plotH, "#b91c1c", 2.2);

  // Latency bracket between arrivals (cleanly drawn above waveforms)
  if (tA != null && tB != null && Number.isFinite(tA) && Number.isFinite(tB)) {
    const x1 = scaleLinear(Math.min(tA, tB), 0, tMax, pad.l, pad.l + plotW);
    const x2 = scaleLinear(Math.max(tA, tB), 0, tMax, pad.l, pad.l + plotW);
    const y0 = scaleLinear(0, vMin, vMax, pad.t + plotH, pad.t);
    const label = `Δt = ${Math.abs(tB - tA).toFixed(2)} ms`;
    ctx.save();
    ctx.strokeStyle = "#1b1f27";
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(x1, y0);
    ctx.lineTo(x2, y0);
    ctx.moveTo(x1, y0 - 5);
    ctx.lineTo(x1, y0 + 5);
    ctx.moveTo(x2, y0 - 5);
    ctx.lineTo(x2, y0 + 5);
    ctx.stroke();
    ctx.font = "600 11px system-ui, sans-serif";
    const tw = ctx.measureText(label).width;
    const cx = Math.min(w - pad.r - tw / 2 - 6, Math.max(pad.l + tw / 2 + 6, (x1 + x2) / 2));
    const ly = pad.t + 16;
    ctx.fillStyle = "rgba(255,255,255,0.92)";
    ctx.fillRect(cx - tw / 2 - 4, ly - 9, tw + 8, 16);
    ctx.fillStyle = "#1b1f27";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(label, cx, ly);
    ctx.restore();
  }

  // Inline legend top-right
  ctx.save();
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillStyle = "#0f766e";
  ctx.fillText(`— ${labelA}`, w - 18, pad.t + 12);
  ctx.fillStyle = "#b91c1c";
  ctx.fillText(`— ${labelB}`, w - 18, pad.t + 26);
  ctx.restore();
}

/** Draws the two-neuron half-centre oscillator voltage traces. */
export function drawNetworkVoltages(canvas, osc) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 48, r: 16, t: 14, b: 34 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const tMax = osc.tMs[osc.tMs.length - 1] || 80;
  const vMin = -85;
  const vMax = 50;

  const xTicks = [0, 0.25, 0.5, 0.75, 1].map((frac) => ({
    frac,
    label: `${(frac * tMax).toFixed(0)}`,
  }));
  const yTicks = [-80, -65, 0, 40].map((v) => ({
    frac: (v - vMin) / (vMax - vMin),
    label: `${v}`,
  }));
  drawGridAndAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Time (ms)", "Voltage (mV)");

  strokeSeries(ctx, osc.tMs, osc.vAMv, 0, tMax, vMin, vMax, pad, plotW, plotH, "#b91c1c", 2.2);
  strokeSeries(ctx, osc.tMs, osc.vBMv, 0, tMax, vMin, vMax, pad, plotW, plotH, "#0f766e", 2.2);
}

/** Draws the reciprocal inhibitory alpha-synapse conductances g_AB and g_BA. */
export function drawNetworkConductances(canvas, osc) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 48, r: 16, t: 12, b: 32 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const tMax = osc.tMs[osc.tMs.length - 1] || 80;
  const gMax = Math.max(0.5, ...osc.gAB, ...osc.gBA) * 1.15;

  const xTicks = [0, 0.25, 0.5, 0.75, 1].map((frac) => ({
    frac,
    label: `${(frac * tMax).toFixed(0)}`,
  }));
  const yTicks = [0, 0.5, 1].map((frac) => ({
    frac,
    label: (frac * gMax).toFixed(1),
  }));
  drawGridAndAxes(ctx, pad, plotW, plotH, xTicks, yTicks, "Time (ms)", "g_inh (mS/cm²)");

  strokeSeries(ctx, osc.tMs, osc.gAB, 0, tMax, 0, gMax, pad, plotW, plotH, "#b91c1c", 1.9);
  strokeSeries(ctx, osc.tMs, osc.gBA, 0, tMax, 0, gMax, pad, plotW, plotH, "#0f766e", 1.9, [5, 3]);
}
