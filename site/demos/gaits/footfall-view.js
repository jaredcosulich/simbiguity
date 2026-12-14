// footfall-view.js — Live Hildebrand footfall bar diagram and Froude regime gauge.

import {
  GAIT_COLOURS,
  LEG_COLOURS_BIPED,
  LEG_COLOURS_QUAD,
  LEG_LABELS_BIPED,
  LEG_LABELS_QUAD,
  drawStanceBars,
  resizeCanvas,
} from "./canvas-utils.js";

function drawFroudeGauge(ctx, snapshot, { padL, plotW, gaugeY, legCount }) {
  const gaugeH = 18;
  const maxFr = legCount === 2 ? 3.5 : 6.0;
  const frToX = (fr) => padL + (Math.min(Math.max(fr, 0), maxFr) / maxFr) * plotW;

  ctx.font = "600 11.5px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#1b1f27";
  ctx.fillText(`Froude number Fr = v²/(gL) = ${snapshot.froude.toFixed(2)}`, padL, gaugeY - 17);

  const bands =
    legCount === 2
      ? [
          { from: 0, to: 0.5, label: "Walk", color: "#ccfbf1" },
          { from: 0.5, to: maxFr, label: "Run", color: "#ffedd5" },
        ]
      : [
          { from: 0, to: 0.5, label: "Walk", color: "#ccfbf1" },
          { from: 0.5, to: 1.8, label: "Trot", color: "#dbeafe" },
          { from: 1.8, to: 2.8, label: "Canter", color: "#fef3c7" },
          { from: 2.8, to: maxFr, label: "Gallop", color: "#ffe4e6" },
        ];

  for (const b of bands) {
    const x1 = frToX(b.from);
    const x2 = frToX(b.to);
    ctx.fillStyle = b.color;
    ctx.fillRect(x1, gaugeY, x2 - x1, gaugeH);
    ctx.font = "600 10px system-ui, -apple-system, sans-serif";
    ctx.fillStyle = "#334155";
    if (x2 - x1 > 28) ctx.fillText(b.label, x1 + 4, gaugeY + 13);
  }
  ctx.strokeStyle = "#cbd5e1";
  ctx.strokeRect(padL, gaugeY, plotW, gaugeH);

  const ticks = [
    [0.5, "0.5"],
    [1.0, "1.0 (√gL)"],
    ...(legCount === 4
      ? [
          [1.8, "1.8"],
          [2.8, "2.8"],
        ]
      : []),
  ];
  for (const [val, lbl] of ticks) {
    const tx = frToX(val);
    ctx.strokeStyle = "#475569";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(tx, gaugeY);
    ctx.lineTo(tx, gaugeY + gaugeH + 5);
    ctx.stroke();
    ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
    ctx.fillStyle = "#64748b";
    ctx.fillText(lbl, tx - 8, gaugeY + gaugeH + 17);
  }

  const mx = frToX(snapshot.froude);
  ctx.fillStyle = GAIT_COLOURS[snapshot.gait] || "#1d4ed8";
  ctx.beginPath();
  ctx.moveTo(mx, gaugeY - 3);
  ctx.lineTo(mx - 6, gaugeY - 12);
  ctx.lineTo(mx + 6, gaugeY - 12);
  ctx.closePath();
  ctx.fill();
  ctx.fillRect(mx - 1.5, gaugeY, 3, gaugeH);
}

/** Draws a live Hildebrand footfall bar diagram + Froude gauge for the active animal. */
export function drawFootfallChart(canvas, snapshot) {
  const { ctx, w, h } = resizeCanvas(canvas, 330);
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  const legCount = snapshot.legCount || 4;
  const labels = legCount === 2 ? LEG_LABELS_BIPED : LEG_LABELS_QUAD;
  const colours = legCount === 2 ? LEG_COLOURS_BIPED : LEG_COLOURS_QUAD;
  const padL = 46;
  const padR = 16;
  const padT = 30;
  const plotW = w - padL - padR;
  const footfallH = h * 0.56;

  ctx.font = "600 12px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#1b1f27";
  ctx.fillText("Hildebrand Footfall Diagram (stance bars)", padL, 19);

  drawStanceBars(ctx, snapshot.history || [], {
    legCount,
    labels,
    colours,
    padL,
    padT,
    plotW,
    plotH: footfallH,
    labelX: 8,
    maxBarH: 20,
    barRatio: 0.52,
    flightFill: "rgba(251, 191, 36, 0.22)",
    showLaneGuides: true,
  });

  drawFroudeGauge(ctx, snapshot, {
    padL,
    plotW,
    gaugeY: padT + footfallH + 40,
    legCount,
  });
}
