// sync-view.js — View 4 renderer: Paired oscillations & Hilbert phase-difference circle.

import {
  computeSymmetricRange,
  drawAxes,
  drawPolyline,
  linearTicks,
  prepCanvas,
} from "./charts.js";
import { formatSyncStats, syncInsightText } from "./readouts.js";

const byId = (id) => document.getElementById(id);

function drawSyncTraces(canvas, traceA, traceB) {
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 52, right: 24, top: 16, bottom: 38 };
  const maxAbs = computeSymmetricRange([traceA, traceB], 1.4, 1.15);
  const xTicks = linearTicks(0, 1.0, 5, (v) => `${v.toFixed(2)} s`);
  const yTicks = linearTicks(-maxAbs, maxAbs, 5, (v) => v.toFixed(1));
  drawAxes(ctx, pad, w, h, "Time (s)", "Amplitude", xTicks, yTicks);
  drawPolyline(ctx, pad, w, h, traceA, -maxAbs, maxAbs, "#1971c2", 2.1);
  drawPolyline(ctx, pad, w, h, traceB, -maxAbs, maxAbs, "#c92a2a", 1.9);
}

function drawPolarPhaseCircle(canvas, summary, dphis) {
  const { ctx, w, h } = prepCanvas(canvas);
  const cx = w / 2;
  const cy = h / 2;
  const radius = Math.min(w, h) * 0.37;

  ctx.strokeStyle = "#e9ecef";
  ctx.lineWidth = 1;
  for (const rFrac of [0.25, 0.5, 0.75, 1.0]) {
    ctx.beginPath();
    ctx.arc(cx, cy, radius * rFrac, 0, Math.PI * 2);
    ctx.stroke();
  }
  ctx.beginPath();
  ctx.moveTo(cx - radius - 10, cy);
  ctx.lineTo(cx + radius + 10, cy);
  ctx.moveTo(cx, cy - radius - 10);
  ctx.lineTo(cx, cy + radius + 10);
  ctx.stroke();

  ctx.strokeStyle = "#868e96";
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.arc(cx, cy, radius, 0, Math.PI * 2);
  ctx.stroke();

  ctx.fillStyle = "#5c636a";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText("0°", cx + radius + 18, cy);
  ctx.fillText("90°", cx, cy - radius - 14);
  ctx.fillText("180°", cx - radius - 22, cy);
  ctx.fillText("-90°", cx, cy + radius + 14);

  let sumC = 0;
  let sumS = 0;
  for (let i = 0; i < dphis.length; i++) {
    const a = dphis[i];
    const c = Math.cos(a);
    const s = Math.sin(a);
    sumC += c;
    sumS += s;
    const px = cx + radius * c;
    const py = cy - radius * s;
    ctx.strokeStyle = "rgba(25, 113, 194, 0.16)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    ctx.lineTo(px, py);
    ctx.stroke();

    ctx.fillStyle = "rgba(25, 113, 194, 0.72)";
    ctx.beginPath();
    ctx.arc(px, py, 3.2, 0, Math.PI * 2);
    ctx.fill();
  }

  const meanC = dphis.length ? sumC / dphis.length : 0;
  const meanS = dphis.length ? sumS / dphis.length : 0;
  const rx = cx + radius * meanC;
  const ry = cy - radius * meanS;
  ctx.strokeStyle = "#c92a2a";
  ctx.lineWidth = 3.2;
  ctx.beginPath();
  ctx.moveTo(cx, cy);
  ctx.lineTo(rx, ry);
  ctx.stroke();

  ctx.fillStyle = "#c92a2a";
  ctx.beginPath();
  ctx.arc(rx, ry, 5.5, 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = "#1a1d21";
  ctx.font = "700 13px monospace";
  ctx.textAlign = "left";
  ctx.fillText(`PLV = ${summary.plv.toFixed(3)}`, 18, 26);
}

export function renderSyncView(res) {
  const { summary, traceA, traceB, dphis } = res;
  const stats = formatSyncStats(summary);
  byId("stat-s-plv").textContent = stats.plv;
  byId("stat-s-coh").textContent = stats.coherence;
  byId("stat-s-xcorr").textContent = stats.xcorr;
  byId("stat-s-dphi").textContent = stats.meanDphi;

  drawSyncTraces(byId("sync-trace-canvas"), traceA, traceB);
  drawPolarPhaseCircle(byId("sync-polar-canvas"), summary, dphis);
  byId("sync-insight").textContent = syncInsightText(summary);
}
