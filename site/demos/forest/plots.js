// plots.js — 2D canvas charts for species basal area over time and Yoda's −3/2 rule.

import { STACK_ORDER } from "./readouts.js";

const HISTORY_STRIDE = 12;

/**
 * Draws a stacked area plot of species basal area (m²/ha) from year 0 to the
 * latest recorded year, with a vertical cursor marking `currentYear`.
 */
export function drawBasalAreaPlot(canvas, history, currentYear, maxAxisYear = 500) {
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(120, Math.round(canvas.clientWidth || 300));
  const h = Math.max(90, Math.round(canvas.clientHeight || 160));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  ctx.save();
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, w, h);

  const pad = { left: 36, right: 10, top: 10, bottom: 22 };
  const pw = Math.max(20, w - pad.left - pad.right);
  const ph = Math.max(20, h - pad.top - pad.bottom);

  ctx.fillStyle = "#ffffff";
  ctx.fillRect(pad.left, pad.top, pw, ph);

  const count = history ? Math.floor(history.length / HISTORY_STRIDE) : 0;
  let maxBa = 50;
  let lastYear = 10;
  for (let i = 0; i < count; i++) {
    const off = i * HISTORY_STRIDE;
    const yr = history[off];
    const tot = history[off + 6];
    if (yr > lastYear) lastYear = yr;
    if (tot > maxBa) maxBa = tot;
  }
  const xMax = Math.max(maxAxisYear, lastYear, 50);
  const yMax = Math.ceil((maxBa * 1.12) / 10) * 10;

  const xOf = (yr) => pad.left + (yr / xMax) * pw;
  const yOf = (ba) => pad.top + ph - (ba / yMax) * ph;

  // Horizontal gridlines and y ticks.
  ctx.strokeStyle = "#ece8df";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#6b7280";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  const yTicks = 4;
  for (let t = 0; t <= yTicks; t++) {
    const val = (yMax * t) / yTicks;
    const y = yOf(val);
    ctx.beginPath();
    ctx.moveTo(pad.left, y);
    ctx.lineTo(pad.left + pw, y);
    ctx.stroke();
    ctx.fillText(String(Math.round(val)), pad.left - 4, y);
  }

  // Stacked area ribbons.
  if (count >= 2) {
    const lower = new Float64Array(count);
    const upper = new Float64Array(count);
    for (const layer of STACK_ORDER) {
      for (let i = 0; i < count; i++) {
        upper[i] = lower[i] + Math.max(0, history[i * HISTORY_STRIDE + layer.histIdx]);
      }
      ctx.beginPath();
      for (let i = 0; i < count; i++) {
        const x = xOf(history[i * HISTORY_STRIDE]);
        const y = yOf(upper[i]);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      for (let i = count - 1; i >= 0; i--) {
        ctx.lineTo(xOf(history[i * HISTORY_STRIDE]), yOf(lower[i]));
      }
      ctx.closePath();
      ctx.fillStyle = layer.color;
      ctx.globalAlpha = 0.86;
      ctx.fill();
      ctx.globalAlpha = 1;
      for (let i = 0; i < count; i++) lower[i] = upper[i];
    }
  }

  // Current year cursor line.
  const cx = xOf(Math.min(xMax, Math.max(0, currentYear)));
  ctx.strokeStyle = "#1a1d24";
  ctx.lineWidth = 1.5;
  ctx.setLineDash([3, 3]);
  ctx.beginPath();
  ctx.moveTo(cx, pad.top);
  ctx.lineTo(cx, pad.top + ph);
  ctx.stroke();
  ctx.setLineDash([]);

  // Axes border and X ticks.
  ctx.strokeStyle = "#c8c3b8";
  ctx.lineWidth = 1;
  ctx.strokeRect(pad.left, pad.top, pw, ph);
  ctx.fillStyle = "#586070";
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  const step = xMax <= 200 ? 40 : 100;
  for (let yr = 0; yr <= xMax; yr += step) {
    ctx.fillText(`${yr}`, xOf(yr), pad.top + ph + 4);
  }
  ctx.textAlign = "left";
  ctx.fillText("m²/ha", pad.left + 4, pad.top + 3);
  ctx.restore();
}

/**
 * Draws the Yoda −3/2 log-log self-thinning trajectory (`log10(stems/ha)` vs
 * `log10(mean mass kg)`) alongside a reference −3/2 slope line.
 */
export function drawYodaPlot(canvas, history, yodaSlope) {
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(120, Math.round(canvas.clientWidth || 300));
  const h = Math.max(90, Math.round(canvas.clientHeight || 145));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  ctx.save();
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, w, h);

  const pad = { left: 40, right: 18, top: 12, bottom: 24 };
  const pw = Math.max(20, w - pad.left - pad.right);
  const ph = Math.max(20, h - pad.top - pad.bottom);

  ctx.fillStyle = "#ffffff";
  ctx.fillRect(pad.left, pad.top, pw, ph);

  const count = history ? Math.floor(history.length / HISTORY_STRIDE) : 0;
  const pts = [];
  for (let i = 0; i < count; i++) {
    const off = i * HISTORY_STRIDE;
    const dens = history[off + 8];
    const mass = history[off + 9];
    if (dens > 10 && mass > 0.5) {
      pts.push({ lx: Math.log10(dens), ly: Math.log10(mass), year: history[off] });
    }
  }

  const lxMin = 2.0;
  const lxMax = 4.0;
  const lyMin = 0.0;
  const lyMax = 3.4;
  const xOf = (lx) => pad.left + ((lx - lxMin) / (lxMax - lxMin)) * pw;
  const yOf = (ly) => pad.top + ph - ((ly - lyMin) / (lyMax - lyMin)) * ph;

  // Grid.
  ctx.strokeStyle = "#ece8df";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#6b7280";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  for (const ly of [0, 1, 2, 3]) {
    const y = yOf(ly);
    ctx.beginPath();
    ctx.moveTo(pad.left, y);
    ctx.lineTo(pad.left + pw, y);
    ctx.stroke();
    ctx.fillText(`10^${ly}`, pad.left - 4, y);
  }
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  for (const lx of [2, 2.5, 3, 3.5, 4]) {
    const x = xOf(lx);
    ctx.beginPath();
    ctx.moveTo(x, pad.top);
    ctx.lineTo(x, pad.top + ph);
    ctx.stroke();
    if (Number.isInteger(lx)) ctx.fillText(`10^${lx}`, x, pad.top + ph + 4);
  }

  // Theoretical −3/2 reference line anchored near the active thinning cloud.
  if (pts.length >= 2) {
    const anchor = pts[Math.min(pts.length - 1, Math.floor(pts.length * 0.72))];
    const cRef = anchor.ly + 1.5 * anchor.lx;
    const lxA = Math.max(lxMin, (lyMax - cRef) / -1.5);
    const lxB = Math.min(lxMax, (lyMin - cRef) / -1.5);
    ctx.strokeStyle = "#b5451b";
    ctx.lineWidth = 1.4;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(xOf(lxA), yOf(cRef - 1.5 * lxA));
    ctx.lineTo(xOf(lxB), yOf(cRef - 1.5 * lxB));
    ctx.stroke();
    ctx.setLineDash([]);

    // Actual stand trajectory.
    ctx.strokeStyle = "#2c6e49";
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    for (let i = 0; i < pts.length; i++) {
      const x = xOf(Math.max(lxMin, Math.min(lxMax, pts[i].lx)));
      const y = yOf(Math.max(lyMin, Math.min(lyMax, pts[i].ly)));
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    const last = pts[pts.length - 1];
    ctx.fillStyle = "#1a1d24";
    ctx.beginPath();
    ctx.arc(xOf(last.lx), yOf(last.ly), 3.5, 0, Math.PI * 2);
    ctx.fill();
  }

  ctx.strokeStyle = "#c8c3b8";
  ctx.lineWidth = 1;
  ctx.strokeRect(pad.left, pad.top, pw, ph);

  ctx.fillStyle = "#1a1d24";
  ctx.textAlign = "right";
  ctx.textBaseline = "top";
  const label =
    Number.isFinite(yodaSlope) && Math.abs(yodaSlope) > 0.05
      ? `slope ${yodaSlope.toFixed(2)} (Yoda −1.50)`
      : "Yoda −3/2 reference";
  ctx.fillText(label, pad.left + pw - 5, pad.top + 4);
  ctx.restore();
}
