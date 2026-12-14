// harbour-wall-view.js — Harbour wall & tide staff visual component.

import { prepareCanvas } from "./canvas-utils.js";

/**
 * Draws a cross-section harbour wall and tide-staff gauge showing the current
 * sea level, mean sea level (MSL), MLLW datum, and spring/neap tidal envelope.
 *
 * @param {HTMLCanvasElement} canvas
 * @param {object} snap decoded output of `sky.evalStation`
 * @param {{ stationLabel?: string }} [opts]
 */
export function drawHarbourWallView(canvas, snap, opts = {}) {
  const { ctx, width: w, height: h } = prepareCanvas(canvas, 540, 290);
  if (!ctx || !snap) return;

  // Determine vertical scale from station curve min/max with clean padding
  let minH = -0.4;
  let maxH = 3.8;
  if (snap.curve && snap.curve.length > 0) {
    let lo = Infinity;
    let hi = -Infinity;
    for (const pt of snap.curve) {
      if (pt.heightM < lo) lo = pt.heightM;
      if (pt.heightM > hi) hi = pt.heightM;
    }
    const pad = Math.max(0.3, (hi - lo) * 0.22);
    minH = Math.min(-0.2, lo - pad);
    maxH = hi + pad;
  }

  const topY = 34;
  const botY = h - 24;
  const yOf = (m) => botY - ((m - minH) / Math.max(0.5, maxH - minH)) * (botY - topY);

  // Sky gradient
  const sky = ctx.createLinearGradient(0, 0, 0, h);
  sky.addColorStop(0, "#dbeafe");
  sky.addColorStop(1, "#f0f9ff");
  ctx.fillStyle = sky;
  ctx.fillRect(0, 0, w, h);

  const wallX = 28;
  const wallW = Math.min(130, w * 0.26);
  const waterLeft = wallX + wallW;
  const waterY = yOf(snap.currentHeightM);

  // Monthly range shaded band (lowest low to highest high)
  if (snap.extrema && snap.extrema.length > 1) {
    let hi = -Infinity;
    let lo = Infinity;
    for (const e of snap.extrema) {
      if (e.heightM > hi) hi = e.heightM;
      if (e.heightM < lo) lo = e.heightM;
    }
    const bandTop = yOf(hi);
    const bandBot = yOf(lo);
    ctx.fillStyle = "rgba(14, 116, 144, 0.10)";
    ctx.fillRect(waterLeft, bandTop, w - waterLeft - 14, bandBot - bandTop);
    ctx.strokeStyle = "rgba(14, 116, 144, 0.35)";
    ctx.setLineDash([4, 4]);
    ctx.beginPath();
    ctx.moveTo(waterLeft, bandTop);
    ctx.lineTo(w - 14, bandTop);
    ctx.moveTo(waterLeft, bandBot);
    ctx.lineTo(w - 14, bandBot);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = "#0e7490";
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "right";
    ctx.fillText(`Month spring max ${hi.toFixed(2)} m`, w - 18, bandTop - 4);
    ctx.fillText(`Month spring min ${lo.toFixed(2)} m`, w - 18, bandBot + 12);
  }

  // Water body
  const waterGrad = ctx.createLinearGradient(0, waterY, 0, h);
  waterGrad.addColorStop(0, "rgba(2, 132, 199, 0.78)");
  waterGrad.addColorStop(1, "rgba(12, 74, 110, 0.94)");
  ctx.fillStyle = waterGrad;
  ctx.fillRect(waterLeft, waterY, w - waterLeft, h - waterY);

  // Gentle surface wave crest line
  ctx.strokeStyle = "#e0f2fe";
  ctx.lineWidth = 2.2;
  ctx.beginPath();
  for (let x = waterLeft; x <= w; x += 12) {
    const wy = waterY + Math.sin((x - waterLeft) * 0.08 + snap.currentHeightM * 4) * 2.2;
    if (x === waterLeft) ctx.moveTo(x, wy);
    else ctx.lineTo(x, wy);
  }
  ctx.stroke();

  // Masonry harbour wall with coping stone & mooring bollard
  ctx.fillStyle = "#64748b";
  ctx.fillRect(0, topY - 4, wallX + wallW, h - topY + 4);
  ctx.fillStyle = "#475569";
  ctx.fillRect(0, topY - 12, wallX + wallW + 6, 10);
  // Subtle stone courses
  ctx.strokeStyle = "rgba(15, 23, 42, 0.25)";
  ctx.lineWidth = 1;
  for (let y = topY + 18; y < h; y += 24) {
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(wallX + wallW, y);
    ctx.stroke();
  }
  // Mooring bollard
  ctx.fillStyle = "#1e293b";
  ctx.fillRect(wallX + wallW - 36, topY - 24, 14, 12);
  ctx.fillRect(wallX + wallW - 39, topY - 26, 20, 4);

  // Tide staff gauge mounted on the harbour wall face
  const staffX = wallX + wallW - 18;
  ctx.fillStyle = "#f8fafc";
  ctx.fillRect(staffX, topY, 16, botY - topY);
  ctx.strokeStyle = "#334155";
  ctx.lineWidth = 1;
  ctx.strokeRect(staffX, topY, 16, botY - topY);

  const stepM = maxH - minH > 2.5 ? 0.5 : 0.2;
  const firstTick = Math.ceil(minH / stepM) * stepM;
  ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "right";
  for (let m = firstTick; m <= maxH + 1e-6; m += stepM) {
    const ty = yOf(m);
    ctx.strokeStyle = "#0f172a";
    ctx.beginPath();
    ctx.moveTo(staffX, ty);
    ctx.lineTo(staffX + 16, ty);
    ctx.stroke();
    ctx.fillStyle = "#f1f5f9";
    ctx.fillText(`${m.toFixed(1)}m`, staffX - 4, ty + 3);
  }

  // Datum lines: MSL and MLLW (0.0 m)
  const mslY = yOf(snap.datumOffsetM);
  ctx.strokeStyle = "#0f766e";
  ctx.setLineDash([3, 3]);
  ctx.beginPath();
  ctx.moveTo(waterLeft, mslY);
  ctx.lineTo(w - 14, mslY);
  ctx.stroke();
  ctx.setLineDash([]);
  ctx.fillStyle = "#0f766e";
  ctx.font = "600 10px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillText(`MSL (${snap.datumOffsetM.toFixed(2)} m)`, w - 18, mslY - 4);

  // Current water-level badge
  const badgeY = Math.max(topY + 14, Math.min(botY - 12, waterY - 8));
  ctx.fillStyle = "#0f172a";
  ctx.font = "700 13px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "left";
  ctx.fillText(`Now: ${snap.currentHeightM.toFixed(2)} m MLLW`, waterLeft + 10, badgeY);

  // Header label positioned cleanly clear of the bollard
  ctx.fillStyle = "#1e293b";
  ctx.font = "600 12px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(opts.stationLabel || "Harbour Wall · Tide Staff (MLLW)", waterLeft + 8, 18);
}
