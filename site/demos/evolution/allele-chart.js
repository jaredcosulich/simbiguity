// allele-chart.js — 2D canvas charts for the Evolution & Peppered Moth showcase:
//   • Peppered moth modes: allele & melanic history vs cited Manchester markers
//   • Drift lab: 24 replicate Wright-Fisher trajectories + 4N fixation histogram
//   • Cline mode: S-shaped allele frequency across 24 city-to-countryside demes

import { formatClineWidthLabel } from "./readouts.js";

function drawAxes(ctx, pad, w, h, yLabel) {
  ctx.strokeStyle = "#cbd8e6";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(pad.l, pad.t);
  ctx.lineTo(pad.l, h - pad.b);
  ctx.lineTo(w - pad.r, h - pad.b);
  ctx.stroke();

  ctx.fillStyle = "#505d6e";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "right";
  for (const v of [0, 0.5, 1]) {
    const y = h - pad.b - v * (h - pad.t - pad.b);
    ctx.fillText(`${Math.round(v * 100)}%`, pad.l - 4, y + 3);
    if (v > 0) {
      ctx.strokeStyle = "#e8eff6";
      ctx.beginPath();
      ctx.moveTo(pad.l, y);
      ctx.lineTo(w - pad.r, y);
      ctx.stroke();
    }
  }
  if (yLabel) {
    ctx.textAlign = "left";
    ctx.fillText(yLabel, pad.l + 4, pad.t + 9);
  }
}

function drawMothHistory(ctx, w, h, r) {
  const pad = { l: 34, r: 10, t: 12, b: 22 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  const xMin = 1840;
  const xMax = 2010;
  const toX = (yr) => pad.l + ((Math.max(xMin, Math.min(xMax, yr)) - xMin) / (xMax - xMin)) * plotW;
  const toY = (f) => h - pad.b - Math.max(0, Math.min(1, f)) * plotH;

  // Shaded soot intensity backdrop.
  if (Array.isArray(r.history) && r.history.length > 1) {
    ctx.fillStyle = "rgba(35, 40, 48, 0.11)";
    ctx.beginPath();
    ctx.moveTo(toX(r.history[0][0]), h - pad.b);
    for (const pt of r.history) {
      ctx.lineTo(toX(pt[0]), toY(pt[4] * 0.92));
    }
    ctx.lineTo(toX(r.history[r.history.length - 1][0]), h - pad.b);
    ctx.closePath();
    ctx.fill();
  }

  drawAxes(ctx, pad, w, h, "");

  // X-axis year ticks.
  ctx.fillStyle = "#505d6e";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "center";
  for (const yr of [1848, 1895, 1956, 2003]) {
    const x = toX(yr);
    ctx.fillText(String(yr), x, h - 6);
  }

  // Allele p(C) dashed curve.
  if (Array.isArray(r.history) && r.history.length > 1) {
    ctx.strokeStyle = "#3b82f6";
    ctx.lineWidth = 1.4;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    r.history.forEach((pt, idx) => {
      const x = toX(pt[0]);
      const y = toY(pt[2]);
      if (idx === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
    ctx.setLineDash([]);

    // Melanic phenotype solid curve.
    ctx.strokeStyle = "#17212c";
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    r.history.forEach((pt, idx) => {
      const x = toX(pt[0]);
      const y = toY(pt[3]);
      if (idx === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  }

  // Cited historical Manchester reference markers (amber diamonds).
  if (Array.isArray(r.markers)) {
    for (const m of r.markers) {
      const x = toX(m.year);
      const y = toY(m.melanic);
      ctx.fillStyle = "#d97706";
      ctx.strokeStyle = "#fff";
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(x, y - 4.5);
      ctx.lineTo(x + 4.5, y);
      ctx.lineTo(x, y + 4.5);
      ctx.lineTo(x - 4.5, y);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
    }
  }
}

function drawDriftLab(ctx, w, h, r) {
  const splitY = Math.round(h * 0.56);
  const topPad = { l: 34, r: 10, t: 10, b: 14 };
  const plotW = w - topPad.l - topPad.r;
  const topH = splitY - topPad.t - topPad.b;

  // Top panel: 24 neutral replicate trajectories.
  ctx.strokeStyle = "#cbd8e6";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(topPad.l, topPad.t);
  ctx.lineTo(topPad.l, splitY - topPad.b);
  ctx.lineTo(w - topPad.r, splitY - topPad.b);
  ctx.stroke();

  ctx.fillStyle = "#505d6e";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillText("1.0", topPad.l - 4, topPad.t + 6);
  ctx.fillText("0.0", topPad.l - 4, splitY - topPad.b + 3);
  ctx.textAlign = "left";
  ctx.fillText(`Replicate lines (N = ${r.n})`, topPad.l + 4, topPad.t + 8);

  const traces = Array.isArray(r.driftTraces) ? r.driftTraces : [];
  const colors = ["#18649b", "#0f766e", "#b45309", "#6d28d9", "#be123c", "#334155"];
  traces.forEach((tr, ti) => {
    if (!tr || tr.length < 2) return;
    ctx.strokeStyle = colors[ti % colors.length];
    ctx.globalAlpha = 0.52;
    ctx.lineWidth = 1.1;
    ctx.beginPath();
    tr.forEach((p, i) => {
      const x = topPad.l + (i / (tr.length - 1)) * plotW;
      const y = splitY - topPad.b - Math.max(0, Math.min(1, p)) * topH;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  });
  ctx.globalAlpha = 1.0;

  // Bottom panel: empirical conditional fixation-time histogram with 4N marker.
  const botTop = splitY + 8;
  const botBot = h - 18;
  const botH = botBot - botTop;
  ctx.strokeStyle = "#cbd8e6";
  ctx.beginPath();
  ctx.moveTo(topPad.l, botTop);
  ctx.lineTo(topPad.l, botBot);
  ctx.lineTo(w - topPad.r, botBot);
  ctx.stroke();

  const bins = Array.isArray(r.driftHist) ? r.driftHist : [];
  const maxBin = Math.max(1, ...bins);
  const bw = plotW / Math.max(1, bins.length);
  ctx.fillStyle = "#2563eb";
  bins.forEach((count, i) => {
    const bh = (count / maxBin) * (botH - 6);
    ctx.fillRect(topPad.l + i * bw + 1, botBot - bh, Math.max(2, bw - 2), bh);
  });

  // 4N theoretical fixation-time marker (Kimura & Ohta 1969).
  const maxGen = Math.max(1, r.driftHistMaxGen || r.n * 8);
  const x4n = topPad.l + Math.min(1, (r.neutralFixTime || r.n * 4) / maxGen) * plotW;
  ctx.strokeStyle = "#d97706";
  ctx.lineWidth = 1.5;
  ctx.setLineDash([3, 2]);
  ctx.beginPath();
  ctx.moveTo(x4n, botTop);
  ctx.lineTo(x4n, botBot);
  ctx.stroke();
  ctx.setLineDash([]);

  ctx.fillStyle = "#b45309";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(`4N = ${Math.round(r.neutralFixTime || r.n * 4)}`, Math.min(w - 58, x4n + 3), botTop + 10);
  ctx.fillStyle = "#505d6e";
  ctx.fillText("Fixation time (gen)", topPad.l + 2, h - 4);
}

function drawClineTheoryCurve(ctx, pad, plotW, plotH, h, theory) {
  if (!Array.isArray(theory) || theory.length <= 1) return;
  ctx.strokeStyle = "#d97706";
  ctx.lineWidth = 1.6;
  ctx.setLineDash([4, 3]);
  ctx.beginPath();
  theory.forEach((p, i) => {
    const x = pad.l + (i / (theory.length - 1)) * plotW;
    const y = h - pad.b - Math.max(0, Math.min(1, p)) * plotH;
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.stroke();
  ctx.setLineDash([]);
}

function drawCline(ctx, w, h, r) {
  const pad = { l: 34, r: 10, t: 12, b: 22 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  // Shaded sooty city (left half) vs clean countryside (right half).
  ctx.fillStyle = "rgba(28, 32, 38, 0.14)";
  ctx.fillRect(pad.l, pad.t, plotW * 0.5, plotH);
  ctx.fillStyle = "rgba(132, 184, 128, 0.12)";
  ctx.fillRect(pad.l + plotW * 0.5, pad.t, plotW * 0.5, plotH);

  drawAxes(ctx, pad, w, h, "");
  ctx.fillStyle = "#505d6e";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "right";
  const widthText = formatClineWidthLabel(r.clineWidth, r.clineTheoryWidth, "Width w = ");
  ctx.fillText(widthText, w - pad.r - 4, pad.t + 10);

  const freqs = Array.isArray(r.cline) ? r.cline : [];
  if (freqs.length > 1) {
    ctx.strokeStyle = "#17212c";
    ctx.lineWidth = 2.4;
    ctx.beginPath();
    freqs.forEach((p, i) => {
      const x = pad.l + (i / (freqs.length - 1)) * plotW;
      const y = h - pad.b - Math.max(0, Math.min(1, p)) * plotH;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();

    // Deme dots.
    ctx.fillStyle = "#18649b";
    freqs.forEach((p, i) => {
      const x = pad.l + (i / (freqs.length - 1)) * plotW;
      const y = h - pad.b - Math.max(0, Math.min(1, p)) * plotH;
      ctx.beginPath();
      ctx.arc(x, y, 2.3, 0, Math.PI * 2);
      ctx.fill();
    });

    // Closed-form Nagylaki continuum profile (dashed amber curve).
    drawClineTheoryCurve(ctx, pad, plotW, plotH, h, r.clineTheory);
  }

  ctx.fillStyle = "#505d6e";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText("Sooty city", pad.l + 4, h - 6);
  ctx.textAlign = "right";
  ctx.fillText("Clean lichen woods", w - pad.r - 4, h - 6);
}

/** Renders the active preset's population-genetics chart onto `canvas`. */
export function drawAlleleChart(canvas, r) {
  if (!canvas || !r) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#fbfdff";
  ctx.fillRect(0, 0, w, h);

  if (r.preset === "drift-lab") {
    drawDriftLab(ctx, w, h, r);
  } else if (r.preset === "cline") {
    drawCline(ctx, w, h, r);
  } else {
    drawMothHistory(ctx, w, h, r);
  }
}
