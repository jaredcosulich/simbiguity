// diagrams-view.js — Side-by-side Hildebrand footfall comparison card renderer.

import {
  GAIT_COLOURS,
  LEG_COLOURS_QUAD,
  LEG_LABELS_QUAD,
  drawStanceBars,
  resizeCanvas,
} from "./canvas-utils.js";
import { formatGaitLabel, gaitDiagramAnnotation } from "./readouts.js";

/** Draws one Hildebrand diagram card for the 4-gait side-by-side comparison panel. */
export function drawDiagramCard(canvas, item) {
  const { ctx, w, h } = resizeCanvas(canvas, 220);
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  const colour = GAIT_COLOURS[item.gait] || "#1d4ed8";
  const padL = 40;
  const padR = 14;
  const padT = 36;
  const padB = 34;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;

  ctx.font = "700 13px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = colour;
  ctx.fillText(formatGaitLabel(item.gait), 12, 20);

  ctx.font = "11px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#475569";
  const meta = `v=${item.speed.toFixed(1)} m/s · Fr=${item.froude.toFixed(2)} · β=${Math.round(item.dutyFactor * 100)}%`;
  const mw = ctx.measureText(meta).width;
  ctx.fillText(meta, w - mw - 12, 20);

  drawStanceBars(ctx, item.samples || [], {
    legCount: 4,
    labels: LEG_LABELS_QUAD,
    colours: LEG_COLOURS_QUAD,
    padL,
    padT,
    plotW,
    plotH,
    labelX: 10,
    maxBarH: 16,
    barRatio: 0.54,
    flightFill: "rgba(251, 191, 36, 0.25)",
    showLaneGuides: false,
  });

  ctx.font = "11px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#5b6170";
  ctx.fillText(gaitDiagramAnnotation(item.gait), 12, h - 12);
}
