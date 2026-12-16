// 2D HUD chart dispatcher for the 3D Earthquakes showcase:
// - Town / Waves: building height-resonance peak drift bar chart + S-wave period
// - OFC: cumulative Gutenberg–Richter log-linear plot (from render-ofc.js)
// - Triangulate: three live S−P seismograms (from render-triangulate.js)
// - Block: spring-force stick-slip sawtooth trace

import { drawGutenbergRichterPlot, ofcLayout } from "./render-ofc.js";
import { drawTriangulateSeismograms, kmToMapPx, mapPxToKm, triangulateLayout } from "./render-triangulate.js";

export { kmToMapPx, mapPxToKm, ofcLayout, triangulateLayout };

/** Draws the building height-resonance bar comparison onto the 2D HUD canvas. */
export function drawResonanceHud(ctx, w, h, snap) {
  const r = snap.readouts || {};
  const sPeriod = r.sFreqHz > 0 ? 1 / r.sFreqHz : 0.625;
  ctx.fillStyle = "#0f172a";
  ctx.fillRect(0, 0, w, h);

  ctx.fillStyle = "#e2e8f0";
  ctx.font = "600 12px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(`Peak Drift Ratio vs S-Wave T = ${sPeriod.toFixed(3)} s`, 10, 18);

  const bars = [
    { label: "2-st (0.20s)", val: r.peakDrift2 || 0, color: "#d97706" },
    { label: "6-st (0.60s)", val: r.peakDrift6 || 0, color: "#38bdf8" },
    { label: "20-st (2.0s)", val: r.peakDrift20 || 0, color: "#94a3b8" },
  ];
  const maxVal = Math.max(1e-4, ...bars.map((b) => b.val));
  const padX = 12;
  const chartTop = 32;
  const chartH = h - 56;
  const barW = Math.floor((w - padX * 2 - 16) / 3);

  for (let i = 0; i < bars.length; i++) {
    const b = bars[i];
    const bx = padX + i * (barW + 8);
    const bh = Math.max(3, (b.val / maxVal) * chartH);
    const by = chartTop + (chartH - bh);

    ctx.fillStyle = "#1e293b";
    ctx.fillRect(bx, chartTop, barW, chartH);
    ctx.fillStyle = b.color;
    ctx.fillRect(bx, by, barW, bh);

    ctx.fillStyle = "#f8fafc";
    ctx.font = "600 10px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(`${(b.val * 100).toFixed(2)}%`, bx + barW / 2, Math.max(chartTop + 12, by - 4));
    ctx.fillStyle = "#cbd5e1";
    ctx.fillText(b.label, bx + barW / 2, h - 8);
  }
}

/** Draws the stick-slip spring-force sawtooth trace onto the 2D HUD canvas. */
export function drawBlockHistoryHud(ctx, w, h, snap) {
  const r = snap.readouts || {};
  ctx.fillStyle = "#0f172a";
  ctx.fillRect(0, 0, w, h);

  ctx.fillStyle = "#e2e8f0";
  ctx.font = "600 12px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText("Spring-Force Stick-Slip Sawtooth", 10, 18);

  const histLen = snap.historyLen || 0;
  const hist = snap.history || [];
  if (histLen < 2) return;

  const fs = Math.max(1.0, r.staticFriction || 2.4);
  const padL = 12;
  const padR = 10;
  const top = 28;
  const plotW = w - padL - padR;
  const plotH = h - top - 14;

  // Static friction threshold line
  const yFs = top + plotH * 0.12;
  ctx.strokeStyle = "#ef4444";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(padL, yFs);
  ctx.lineTo(padL + plotW, yFs);
  ctx.stroke();

  ctx.strokeStyle = "#fbbf24";
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  for (let i = 0; i < histLen; i++) {
    const f = hist[i * 4 + 1] || 0;
    const x = padL + (i / (histLen - 1)) * plotW;
    const y = top + plotH * (1 - Math.min(1.15, Math.max(0, f / (fs * 1.15))));
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.stroke();
}

/** Draws the active scene's 2D scientific HUD chart onto `ctx`. */
export function renderQuakes(ctx, width, height, snap) {
  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = "#0b1220";
  ctx.fillRect(0, 0, width, height);

  if (!snap || !snap.readouts) return;
  const code = snap.readouts.sceneCode;
  if (code === 0) {
    drawBlockHistoryHud(ctx, width, height, snap);
  } else if (code === 1) {
    drawGutenbergRichterPlot(
      ctx,
      { plotX: 38, plotY: 22, plotW: width - 48, plotH: height - 58 },
      snap,
    );
  } else if (code === 2) {
    drawTriangulateSeismograms(
      ctx,
      { seismoX: 6, seismoY: 6, seismoW: width - 12, seismoH: height - 12 },
      snap,
    );
  } else {
    drawResonanceHud(ctx, width, height, snap);
  }
}
