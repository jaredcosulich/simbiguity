// swim-view.js — Top-down undulating fish tank view.

import { resizeCanvas } from "./canvas-utils.js";

const SWIM_COLOURS = Object.freeze({
  trout: "#0369a1",
  eel: "#0f766e",
  tuna: "#1d4ed8",
  sprint: "#c2410c",
});

function bodyHalfWidth(mode, xi, lengthPx) {
  if (mode === "anguilliform") {
    // Slender ribbon-like eel profile tapering gently near the tail.
    const head = Math.sin(Math.min(1, xi * 5.0) * (Math.PI / 2));
    const taper = 1.0 - 0.65 * Math.pow(xi, 1.8);
    return Math.max(2.5, 0.042 * lengthPx * head * taper);
  }
  if (mode === "thunniform") {
    // Deep fusiform tuna body with narrow caudal peduncle.
    const nose = Math.sin(Math.min(1, xi * 3.2) * (Math.PI / 2));
    const tailTaper = Math.pow(Math.max(0.06, 1.0 - Math.max(0, xi - 0.25) / 0.78), 1.45);
    return Math.max(2.5, 0.135 * lengthPx * nose * tailTaper);
  }
  // Carangiform trout fusiform profile.
  const nose = Math.sin(Math.min(1, xi * 3.5) * (Math.PI / 2));
  const tailTaper = Math.pow(Math.max(0.08, 1.0 - Math.max(0, xi - 0.22) / 0.82), 1.25);
  return Math.max(2.5, 0.105 * lengthPx * nose * tailTaper);
}

function drawReverseKarmanWake(ctx, tail, cy, snap, ampPx, accent) {
  ctx.save();
  for (let i = 1; i <= 5; i++) {
    const shift = (snap.time * Math.max(0.4, snap.speed) * 65) % 26;
    const vx = tail.x - (i * 26 + shift);
    if (vx < 16) continue;
    const vy = cy + (i % 2 === 0 ? 1 : -1) * Math.min(22, Math.max(6, ampPx * 0.65));
    ctx.strokeStyle = accent;
    ctx.globalAlpha = Math.max(0.05, 0.26 - i * 0.042);
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.arc(vx, vy, 4.5 + i * 2.0, 0.15, Math.PI * 1.6);
    ctx.stroke();
  }
  ctx.restore();
}

function drawFishBody(ctx, screenPts, snap, bodyLenPx, accent) {
  const n = screenPts.length;
  const tail = screenPts[n - 1];
  const upper = [];
  const lower = [];
  for (let i = 0; i < n; i++) {
    const prev = screenPts[Math.max(0, i - 1)];
    const next = screenPts[Math.min(n - 1, i + 1)];
    const tx = next.x - prev.x;
    const ty = next.y - prev.y;
    const tlen = Math.hypot(tx, ty) || 1;
    const nx = -ty / tlen;
    const ny = tx / tlen;
    const xi = i / (n - 1);
    const hw = bodyHalfWidth(snap.mode, xi, bodyLenPx);
    upper.push({ x: screenPts[i].x + nx * hw, y: screenPts[i].y + ny * hw });
    lower.push({ x: screenPts[i].x - nx * hw, y: screenPts[i].y - ny * hw });
  }

  const tailPrev = screenPts[n - 2];
  const finDx = tail.x - tailPrev.x;
  const finDy = tail.y - tailPrev.y;
  const finLen = Math.hypot(finDx, finDy) || 1;
  const fux = finDx / finLen;
  const fuy = finDy / finLen;
  const fnx = -fuy;
  const fny = fux;
  const finSpan = snap.mode === "anguilliform" ? 8 : snap.mode === "thunniform" ? 26 : 19;
  const finBack = snap.mode === "anguilliform" ? 12 : snap.mode === "thunniform" ? 20 : 18;

  ctx.save();
  ctx.fillStyle = accent;
  ctx.globalAlpha = 0.78;
  ctx.beginPath();
  ctx.moveTo(tail.x, tail.y);
  ctx.lineTo(tail.x + fux * finBack + fnx * finSpan, tail.y + fuy * finBack + fny * finSpan);
  ctx.lineTo(tail.x + fux * (finBack * 0.45), tail.y + fuy * (finBack * 0.45));
  ctx.lineTo(tail.x + fux * finBack - fnx * finSpan, tail.y + fuy * finBack - fny * finSpan);
  ctx.closePath();
  ctx.fill();
  ctx.restore();

  ctx.save();
  ctx.fillStyle = accent;
  ctx.globalAlpha = 0.24;
  ctx.strokeStyle = accent;
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(upper[0].x, upper[0].y);
  for (let i = 1; i < n; i++) ctx.lineTo(upper[i].x, upper[i].y);
  for (let i = n - 1; i >= 0; i--) ctx.lineTo(lower[i].x, lower[i].y);
  ctx.closePath();
  ctx.fill();
  ctx.globalAlpha = 0.9;
  ctx.stroke();
  ctx.restore();

  ctx.save();
  ctx.strokeStyle = "#0f172a";
  ctx.lineWidth = 2.1;
  ctx.beginPath();
  for (let i = 0; i < n; i++) {
    if (i === 0) ctx.moveTo(screenPts[i].x, screenPts[i].y);
    else ctx.lineTo(screenPts[i].x, screenPts[i].y);
  }
  ctx.stroke();

  const eyePt = screenPts[1];
  ctx.fillStyle = "#0f172a";
  ctx.beginPath();
  ctx.arc(eyePt.x, eyePt.y - 3, 2.3, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
}

function drawLaneHeader(ctx, snap, { laneTop, w, label, snoutX, cy }) {
  const inBand = snap.strouhal >= 0.2 && snap.strouhal <= 0.4;
  const stColour = snap.strouhal <= 0.01 ? "#64748b" : inBand ? "#15803d" : "#b45309";
  const badge = `${label} · ${snap.mode.toUpperCase()} · U = ${snap.speed.toFixed(2)} m/s`;
  ctx.font = "600 11.5px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#0f172a";
  ctx.fillText(badge, 14, laneTop + 19);

  const stText = `St = ${snap.strouhal.toFixed(3)} ${inBand ? "✓ [0.2–0.4]" : ""}`;
  ctx.font = "700 11.5px ui-monospace, SFMono-Regular, monospace";
  const stW = ctx.measureText(stText).width + 14;
  ctx.fillStyle = stColour;
  ctx.beginPath();
  ctx.roundRect(w - stW - 12, laneTop + 7, stW, 20, 999);
  ctx.fill();
  ctx.fillStyle = "#ffffff";
  ctx.fillText(stText, w - stW - 5, laneTop + 21);

  ctx.font = "11px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#475569";
  ctx.fillText(`f=${snap.tailFreqHz.toFixed(1)} Hz`, snoutX + 14, cy - 4);
  ctx.fillText(`A=${(snap.tailAmpM * 100).toFixed(1)} cm`, snoutX + 14, cy + 12);
}

function drawFishInLane(ctx, snap, { laneTop, laneH, w, label, accent }) {
  const cy = laneTop + laneH * 0.56;
  const pts = snap.midline || [];
  if (pts.length < 2) return;

  const bodyLenPx = Math.min(w * 0.44, 240);
  const scale = bodyLenPx / Math.max(snap.lengthM || 0.3, 0.05);
  const snoutX = w * 0.68;
  const ampPx = 0.5 * snap.tailAmpM * scale;

  const screenPts = pts.map((p) => ({
    x: snoutX - p.x * scale,
    y: cy + p.y * scale,
  }));

  drawReverseKarmanWake(ctx, screenPts[screenPts.length - 1], cy, snap, ampPx, accent);
  drawFishBody(ctx, screenPts, snap, bodyLenPx, accent);

  const tailBaseX = snoutX - bodyLenPx;
  ctx.save();
  ctx.strokeStyle = "rgba(15, 23, 42, 0.32)";
  ctx.setLineDash([3, 3]);
  ctx.beginPath();
  ctx.moveTo(tailBaseX - 32, cy - ampPx);
  ctx.lineTo(tailBaseX + 10, cy - ampPx);
  ctx.moveTo(tailBaseX - 32, cy + ampPx);
  ctx.lineTo(tailBaseX + 10, cy + ampPx);
  ctx.stroke();
  ctx.setLineDash([]);
  ctx.restore();

  drawLaneHeader(ctx, snap, { laneTop, w, label, snoutX, cy });
}

/** Draws the side-by-side undulating swimming tank for primary and secondary fish. */
export function drawSwimTank(
  canvas,
  primary,
  secondary,
  { primaryLabel = "Trout", secondaryLabel = "Eel", primaryKey = "trout", secondaryKey = "eel" } = {},
) {
  const { ctx, w, h } = resizeCanvas(canvas, 330);
  ctx.clearRect(0, 0, w, h);

  const bg = ctx.createLinearGradient(0, 0, 0, h);
  bg.addColorStop(0, "#eff8ff");
  bg.addColorStop(1, "#e0f2fe");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  // Subtle horizontal flow lines.
  ctx.strokeStyle = "rgba(14, 116, 144, 0.11)";
  ctx.lineWidth = 1;
  for (let y = 24; y < h; y += 28) {
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
    ctx.stroke();
  }

  // Lane divider.
  const midY = Math.round(h / 2);
  ctx.strokeStyle = "rgba(15, 23, 42, 0.16)";
  ctx.setLineDash([6, 4]);
  ctx.beginPath();
  ctx.moveTo(10, midY);
  ctx.lineTo(w - 10, midY);
  ctx.stroke();
  ctx.setLineDash([]);

  drawFishInLane(ctx, primary, {
    laneTop: 2,
    laneH: midY - 4,
    w,
    label: primaryLabel,
    accent: SWIM_COLOURS[primaryKey] ?? SWIM_COLOURS.trout,
  });

  if (secondary) {
    drawFishInLane(ctx, secondary, {
      laneTop: midY + 2,
      laneH: h - midY - 4,
      w,
      label: secondaryLabel,
      accent: SWIM_COLOURS[secondaryKey] ?? SWIM_COLOURS.eel,
    });
  }
}
