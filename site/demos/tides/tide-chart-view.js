// tide-chart-view.js — Multi-day harmonic tide curve & comparison chart component.

import { prepareCanvas } from "./canvas-utils.js";

/**
 * Draws a 30-day (or multi-day) station harmonic prediction curve with high/low
 * turning point dots, lunar phase markers (New / Quarter / Full), and the active
 * scrub cursor.
 *
 * @param {HTMLCanvasElement} canvas
 * @param {object} snap decoded output of `sky.evalStation`
 * @param {number} cursorHours active time cursor in hours from start
 */
export function drawMonthTideChart(canvas, snap, cursorHours) {
  const { ctx, width: w, height: h } = prepareCanvas(canvas, 960, 250);
  if (!ctx || !snap || !snap.curve || snap.curve.length < 2) return;

  const pad = { left: 48, right: 18, top: 34, bottom: 28 };
  const plotW = w - pad.left - pad.right;
  const plotH = h - pad.top - pad.bottom;

  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  const maxHour = snap.curve[snap.curve.length - 1].hours || 720;
  let minY = Infinity;
  let maxY = -Infinity;
  for (const p of snap.curve) {
    if (p.heightM < minY) minY = p.heightM;
    if (p.heightM > maxY) maxY = p.heightM;
  }
  const margin = Math.max(0.2, (maxY - minY) * 0.15);
  minY -= margin;
  maxY += margin;

  const xOf = (hr) => pad.left + (hr / maxHour) * plotW;
  const yOf = (m) => pad.top + ((maxY - m) / Math.max(0.2, maxY - minY)) * plotH;

  // Horizontal grid + Y labels
  ctx.strokeStyle = "#e5e7eb";
  ctx.lineWidth = 1;
  ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#64748b";
  ctx.textAlign = "right";
  const yTicks = 4;
  for (let i = 0; i <= yTicks; i++) {
    const m = minY + ((maxY - minY) * i) / yTicks;
    const y = yOf(m);
    ctx.beginPath();
    ctx.moveTo(pad.left, y);
    ctx.lineTo(w - pad.right, y);
    ctx.stroke();
    ctx.fillText(`${m.toFixed(1)}m`, pad.left - 6, y + 3);
  }

  // Day ticks along X axis
  ctx.textAlign = "center";
  const totalDays = Math.round(maxHour / 24);
  const dayStep = totalDays > 14 ? 5 : 1;
  for (let d = 0; d <= totalDays; d += dayStep) {
    const x = xOf(d * 24);
    ctx.strokeStyle = "#f1f5f9";
    ctx.beginPath();
    ctx.moveTo(x, pad.top);
    ctx.lineTo(x, h - pad.bottom);
    ctx.stroke();
    ctx.fillStyle = "#64748b";
    ctx.fillText(`Day ${d}`, x, h - 8);
  }

  // Lunar phase milestones (New / 1Q / Full / 3Q) along the top rail
  if (snap.lunarDays && snap.lunarDays.length > 2) {
    const milestones = [
      { target: 0, label: "New (Spring)", fill: "#0f172a" },
      { target: 90, label: "1Q (Neap)", fill: "#64748b" },
      { target: 180, label: "Full (Spring)", fill: "#f59e0b" },
      { target: 270, label: "3Q (Neap)", fill: "#64748b" },
    ];
    for (const ms of milestones) {
      let best = null;
      let bestErr = 18;
      for (const d of snap.lunarDays) {
        const diff = Math.abs((((d.elongationDeg - ms.target) + 540) % 360) - 180);
        if (diff < bestErr) {
          bestErr = diff;
          best = d;
        }
      }
      if (best) {
        const x = xOf(best.hours);
        ctx.save();
        ctx.strokeStyle = "rgba(100, 116, 139, 0.25)";
        ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.moveTo(x, pad.top);
        ctx.lineTo(x, h - pad.bottom);
        ctx.stroke();
        ctx.restore();

        ctx.fillStyle = ms.fill;
        ctx.beginPath();
        ctx.arc(x, 14, 4.5, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = "#334155";
        ctx.font = "600 10px system-ui, sans-serif";
        ctx.textAlign = "center";
        ctx.fillText(ms.label, Math.max(pad.left + 32, Math.min(w - 42, x)), 27);
      }
    }
  }

  // Filled sea-level curve
  ctx.beginPath();
  ctx.moveTo(xOf(snap.curve[0].hours), h - pad.bottom);
  for (const p of snap.curve) {
    ctx.lineTo(xOf(p.hours), yOf(p.heightM));
  }
  ctx.lineTo(xOf(snap.curve[snap.curve.length - 1].hours), h - pad.bottom);
  ctx.closePath();
  ctx.fillStyle = "rgba(29, 78, 216, 0.12)";
  ctx.fill();

  ctx.beginPath();
  for (let i = 0; i < snap.curve.length; i++) {
    const x = xOf(snap.curve[i].hours);
    const y = yOf(snap.curve[i].heightM);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.strokeStyle = "#1d4ed8";
  ctx.lineWidth = 1.8;
  ctx.stroke();

  // Active time cursor
  const cx = xOf(Math.max(0, Math.min(maxHour, cursorHours)));
  const cy = yOf(snap.currentHeightM);
  ctx.strokeStyle = "#dc2626";
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  ctx.moveTo(cx, pad.top);
  ctx.lineTo(cx, h - pad.bottom);
  ctx.stroke();

  ctx.fillStyle = "#dc2626";
  ctx.beginPath();
  ctx.arc(cx, cy, 4.5, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = "#ffffff";
  ctx.lineWidth = 1.4;
  ctx.stroke();
}

/**
 * Draws an equilibrium tide profile around 360° of longitude comparing
 * the equator (`0° N`) against the selected high latitude (`latDeg`).
 *
 * @param {HTMLCanvasElement} canvas
 * @param {object} ring decoded output of `sky.evalBulgeRing`
 * @param {number} latDeg
 */
export function drawLatitudeComparisonChart(canvas, ring, latDeg) {
  const { ctx, width: w, height: h } = prepareCanvas(canvas, 540, 290);
  if (!ctx || !ring || !ring.points || ring.points.length < 2) return;

  const pad = { left: 50, right: 16, top: 34, bottom: 28 };
  const plotW = w - pad.left - pad.right;
  const plotH = h - pad.top - pad.bottom;

  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  const minY = -0.35;
  const maxY = 0.65;
  const xOf = (lon) => pad.left + ((lon + 180) / 360) * plotW;
  const yOf = (m) => pad.top + ((maxY - m) / (maxY - minY)) * plotH;

  // Gridlines & zero line
  ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "right";
  for (const m of [-0.25, 0, 0.25, 0.5]) {
    const y = yOf(m);
    ctx.strokeStyle = m === 0 ? "#94a3b8" : "#e5e7eb";
    ctx.lineWidth = m === 0 ? 1.2 : 1;
    ctx.beginPath();
    ctx.moveTo(pad.left, y);
    ctx.lineTo(w - pad.right, y);
    ctx.stroke();
    ctx.fillStyle = "#64748b";
    ctx.fillText(`${m >= 0 ? "+" : ""}${m.toFixed(2)}m`, pad.left - 6, y + 3);
  }

  ctx.textAlign = "center";
  for (const lon of [-180, -90, 0, 90, 180]) {
    const x = xOf(lon);
    ctx.fillStyle = "#64748b";
    ctx.fillText(`${lon}°`, x, h - 8);
  }

  // Equator curve
  plotSeries(ctx, ring.points, (p) => xOf(p.lonDeg), (p) => yOf(p.equatorTotalM), "#0284c7", 2.2);
  // Selected latitude curve
  plotSeries(ctx, ring.points, (p) => xOf(p.lonDeg), (p) => yOf(p.totalM), "#ea580c", 2.2);

  // Legend
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillStyle = "#0284c7";
  ctx.fillText("━ Equator (0° N)", pad.left, 18);
  ctx.fillStyle = "#ea580c";
  ctx.fillText(`━ Selected (${Math.round(latDeg)}° N)`, pad.left + 125, 18);
}

/**
 * Draws overlaid 5-day harmonic tide curves for three coast types:
 * Boston (semidiurnal, M2), San Francisco (mixed), and Pensacola (diurnal, K1/O1).
 *
 * @param {HTMLCanvasElement} canvas
 * @param {{ boston: object, sanFrancisco: object, pensacola: object }} series
 */
export function drawCoastComparisonChart(canvas, series) {
  const { ctx, width: w, height: h } = prepareCanvas(canvas, 960, 280);
  if (!ctx || !series || !series.boston) return;

  const pad = { left: 50, right: 18, top: 34, bottom: 28 };
  const plotW = w - pad.left - pad.right;
  const plotH = h - pad.top - pad.bottom;

  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  const items = [
    { key: "boston", label: "Boston (Semidiurnal · M2)", color: "#1d4ed8", snap: series.boston },
    {
      key: "sanFrancisco",
      label: "San Francisco (Mixed · M2+K1)",
      color: "#0f766e",
      snap: series.sanFrancisco,
    },
    { key: "pensacola", label: "Pensacola (Diurnal · K1+O1)", color: "#c2410c", snap: series.pensacola },
  ];

  // Plot anomaly relative to each station's MSL so all three share a zero baseline
  let maxHour = 120;
  let maxAbs = 0.5;
  for (const item of items) {
    if (!item.snap || !item.snap.curve) continue;
    const last = item.snap.curve[item.snap.curve.length - 1];
    if (last) maxHour = Math.max(maxHour, last.hours);
    for (const p of item.snap.curve) {
      const a = Math.abs(p.heightM - item.snap.datumOffsetM);
      if (a > maxAbs) maxAbs = a;
    }
  }
  maxAbs *= 1.15;

  const xOf = (hr) => pad.left + (hr / maxHour) * plotW;
  const yOf = (m) => pad.top + ((maxAbs - m) / (2 * maxAbs)) * plotH;

  ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "right";
  for (const frac of [-1, -0.5, 0, 0.5, 1]) {
    const val = frac * maxAbs;
    const y = yOf(val);
    ctx.strokeStyle = frac === 0 ? "#94a3b8" : "#e5e7eb";
    ctx.lineWidth = frac === 0 ? 1.2 : 1;
    ctx.beginPath();
    ctx.moveTo(pad.left, y);
    ctx.lineTo(w - pad.right, y);
    ctx.stroke();
    ctx.fillStyle = "#64748b";
    ctx.fillText(`${val >= 0 ? "+" : ""}${val.toFixed(1)}m`, pad.left - 6, y + 3);
  }

  ctx.textAlign = "center";
  const totalDays = Math.round(maxHour / 24);
  for (let d = 0; d <= totalDays; d++) {
    const x = xOf(d * 24);
    ctx.fillStyle = "#64748b";
    ctx.fillText(`Day ${d}`, x, h - 8);
  }

  let lx = pad.left;
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "left";
  for (const item of items) {
    if (!item.snap || !item.snap.curve) continue;
    plotSeries(
      ctx,
      item.snap.curve,
      (p) => xOf(p.hours),
      (p) => yOf(p.heightM - item.snap.datumOffsetM),
      item.color,
      2.2,
    );
    ctx.fillStyle = item.color;
    ctx.fillText(`━ ${item.label}`, lx, 18);
    lx += 225;
  }
}

function plotSeries(ctx, pts, xFn, yFn, color, lineWidth) {
  ctx.beginPath();
  for (let i = 0; i < pts.length; i++) {
    const x = xFn(pts[i]);
    const y = yFn(pts[i]);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.strokeStyle = color;
  ctx.lineWidth = lineWidth;
  ctx.stroke();
}
