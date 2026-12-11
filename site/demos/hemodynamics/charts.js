// Canvas 2D scientific plotters for the Hemodynamics demo.
// Light editorial palette matching the simbiguity site style.

export const PALETTE = {
  bg: "#ffffff",
  trackBg: "#f5f4f0",
  grid: "#e8e6df",
  axis: "#8c8a82",
  text: "#2c2f36",
  muted: "#656b78",
  stimulus: "#1b1f27",
  hrf: "#b91c1c",
  hrfFill: "rgba(185, 28, 28, 0.11)",
  balloonBold: "#1d4ed8",
  deconv: "#0f766e",
  flow: "#dc2626",
  volume: "#2563eb",
  deoxy: "#6d28d9",
  arterial: "#be123c",
  arterialFill: "rgba(190, 18, 60, 0.09)",
  compliantRef: "#94a3b8",
  inflow: "#0284c7",
};

export function prepCanvas(canvas) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(300, Math.round(rect.width));
  const h = Math.max(140, Math.round(rect.height));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = PALETTE.bg;
  ctx.fillRect(0, 0, w, h);
  return { ctx, w, h };
}

export function drawPolyline(ctx, xs, ys, color, lineWidth = 2, dash = []) {
  if (xs.length < 2) return;
  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = lineWidth;
  ctx.setLineDash(dash);
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  ctx.beginPath();
  ctx.moveTo(xs[0], ys[0]);
  for (let i = 1; i < xs.length; i++) {
    ctx.lineTo(xs[i], ys[i]);
  }
  ctx.stroke();
  ctx.restore();
}

export { drawTimelineChart } from "./timeline-chart.js";

/**
 * Draws the Balloon–Windkessel normalised state variables:
 * flow `f(t)`, venous volume `v(t)` and deoxyhaemoglobin `q(t)`.
 */
export function drawBalloonChart(canvas, { durationS, dtS, flow, volume, deoxyHb }) {
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 48, right: 16, top: 14, bottom: 26 };
  const plotW = w - pad.left - pad.right;
  const plotH = h - pad.top - pad.bottom;

  let yMin = 0.82;
  let yMax = 1.25;
  for (const arr of [flow, volume, deoxyHb]) {
    for (const v of arr) {
      if (v > yMax) yMax = v;
      if (v < yMin) yMin = v;
    }
  }
  yMax = Math.ceil(yMax * 10 + 0.5) / 10;
  yMin = Math.floor(yMin * 10 - 0.3) / 10;

  const xOf = (t) => pad.left + (t / durationS) * plotW;
  const yOf = (val) => pad.top + ((yMax - val) / (yMax - yMin)) * plotH;

  // Grid
  ctx.strokeStyle = PALETTE.grid;
  ctx.lineWidth = 1;
  for (let t = 0; t <= durationS; t += 10) {
    const x = xOf(t);
    ctx.beginPath();
    ctx.moveTo(x, pad.top);
    ctx.lineTo(x, pad.top + plotH);
    ctx.stroke();
    ctx.fillStyle = PALETTE.muted;
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(`${t} s`, x, h - 8);
  }

  // Baseline = 1.0
  const y1 = yOf(1.0);
  ctx.strokeStyle = PALETTE.axis;
  ctx.beginPath();
  ctx.moveTo(pad.left, y1);
  ctx.lineTo(pad.left + plotW, y1);
  ctx.stroke();

  ctx.fillStyle = PALETTE.muted;
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  for (const tick of [yMax, 1.0, yMin]) {
    ctx.fillText(tick.toFixed(2), pad.left - 6, yOf(tick) + 4);
  }

  const n = flow.length;
  const xs = new Array(n);
  const fYs = new Array(n);
  const vYs = new Array(n);
  const qYs = new Array(n);
  for (let i = 0; i < n; i++) {
    xs[i] = xOf(i * dtS);
    fYs[i] = yOf(flow[i]);
    vYs[i] = yOf(volume[i]);
    qYs[i] = yOf(deoxyHb[i]);
  }

  drawPolyline(ctx, xs, fYs, PALETTE.flow, 2.2);
  drawPolyline(ctx, xs, vYs, PALETTE.volume, 2.2);
  drawPolyline(ctx, xs, qYs, PALETTE.deoxy, 2.2);

  ctx.strokeStyle = "#d5d3cb";
  ctx.strokeRect(pad.left, pad.top, plotW, plotH);
}

/**
 * Draws the arterial Windkessel pressure waveform alongside a compliant-artery
 * reference waveform so pulse-pressure doubling is visually unmistakable.
 */
export function drawPulseChart(canvas, {
  durationS,
  dtS,
  arterialPressure,
  referencePressure,
  metrics,
}) {
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 52, right: 16, top: 14, bottom: 26 };
  const plotW = w - pad.left - pad.right;
  const plotH = h - pad.top - pad.bottom;

  let yMin = 40;
  let yMax = 160;
  for (const arr of [arterialPressure, referencePressure]) {
    for (const v of arr) {
      if (v > yMax) yMax = v;
      if (v < yMin) yMin = v;
    }
  }
  yMax = Math.ceil((yMax + 10) / 20) * 20;
  yMin = Math.max(0, Math.floor((yMin - 10) / 20) * 20);

  const xOf = (t) => pad.left + (t / durationS) * plotW;
  const yOf = (val) => pad.top + ((yMax - val) / (yMax - yMin)) * plotH;

  // Grid
  ctx.strokeStyle = PALETTE.grid;
  ctx.lineWidth = 1;
  for (let p = yMin; p <= yMax; p += 20) {
    const y = yOf(p);
    ctx.beginPath();
    ctx.moveTo(pad.left, y);
    ctx.lineTo(pad.left + plotW, y);
    ctx.stroke();
    ctx.fillStyle = PALETTE.muted;
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "right";
    ctx.fillText(`${p}`, pad.left - 6, y + 4);
  }
  for (let t = 0; t <= durationS + 1e-6; t += 0.5) {
    const x = xOf(t);
    ctx.beginPath();
    ctx.moveTo(x, pad.top);
    ctx.lineTo(x, pad.top + plotH);
    ctx.stroke();
    ctx.fillStyle = PALETTE.muted;
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(`${t.toFixed(1)} s`, x, h - 8);
  }

  // MAP line
  const mapY = yOf(metrics.mean);
  ctx.save();
  ctx.strokeStyle = "#cbd5e1";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(pad.left, mapY);
  ctx.lineTo(pad.left + plotW, mapY);
  ctx.stroke();
  ctx.restore();

  const n = arterialPressure.length;
  const xs = new Array(n);
  const pYs = new Array(n);
  const refYs = new Array(n);
  for (let i = 0; i < n; i++) {
    xs[i] = xOf(i * dtS);
    pYs[i] = yOf(arterialPressure[i]);
    refYs[i] = yOf(referencePressure[i] ?? arterialPressure[i]);
  }

  // Shaded pulse band between diastolic and systolic
  const sysY = yOf(metrics.systolic);
  const diaY = yOf(metrics.diastolic);
  ctx.fillStyle = PALETTE.arterialFill;
  ctx.fillRect(pad.left, sysY, plotW, diaY - sysY);

  // Compliant reference (dashed grey) and active arterial wave (crimson)
  drawPolyline(ctx, xs, refYs, PALETTE.compliantRef, 1.8, [5, 4]);
  drawPolyline(ctx, xs, pYs, PALETTE.arterial, 2.4);

  // Right-side pulse pressure bracket label
  ctx.fillStyle = PALETTE.arterial;
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillText(`ΔP = ${metrics.pulsePressure.toFixed(0)} mmHg`, pad.left + plotW - 6, sysY + 13);

  ctx.strokeStyle = "#d5d3cb";
  ctx.strokeRect(pad.left, pad.top, plotW, plotH);
}
