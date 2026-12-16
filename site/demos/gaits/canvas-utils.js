// canvas-utils.js — Shared colour palette, DPR canvas sizing, spring coil & stance bar primitives.

export const GAIT_COLOURS = Object.freeze({
  walk: "#0f766e",
  run: "#c2410c",
  trot: "#1d4ed8",
  pace: "#6d28d9",
  canter: "#b45309",
  gallop: "#be123c",
});

export const LEG_COLOURS_QUAD = Object.freeze(["#1d4ed8", "#60a5fa", "#0f766e", "#5eead4"]);
export const LEG_COLOURS_BIPED = Object.freeze(["#1d4ed8", "#c2410c"]);
export const LEG_LABELS_QUAD = Object.freeze(["FL", "FR", "HL", "HR"]);
export const LEG_LABELS_BIPED = Object.freeze(["Left", "Right"]);

/** Sizes `canvas` backing buffer to match CSS layout pixels × clamped DPR. */
export function resizeCanvas(canvas, cssHeight = 320) {
  const dpr = Math.min((typeof window !== "undefined" && window.devicePixelRatio) || 1, 2);
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(320, Math.round(rect.width || 560));
  const h = Math.max(180, Math.round(rect.height || cssHeight));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { ctx, w, h };
}

/** Draws a coiled SLIP leg spring overlay between `(x1, y1)` and `(x2, y2)`. */
export function drawSpringSegment(ctx, x1, y1, x2, y2, colour) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const len = Math.hypot(dx, dy);
  if (len < 10) return;
  const ux = dx / len;
  const uy = dy / len;
  const nx = -uy;
  const ny = ux;
  const coils = 5;
  const amp = 5;
  ctx.save();
  ctx.strokeStyle = colour;
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  ctx.moveTo(x1, y1);
  const start = 0.2;
  const end = 0.8;
  ctx.lineTo(x1 + dx * start, y1 + dy * start);
  for (let i = 0; i <= coils * 2; i++) {
    const t = start + ((end - start) * i) / (coils * 2);
    const side = i === 0 || i === coils * 2 ? 0 : i % 2 === 1 ? 1 : -1;
    ctx.lineTo(x1 + dx * t + nx * side * amp, y1 + dy * t + ny * side * amp);
  }
  ctx.lineTo(x2, y2);
  ctx.stroke();
  ctx.restore();
}

/**
 * Draws Hildebrand stance bars and aerial-flight shading for a sequence of
 * `{ t, contacts: boolean[] }` samples inside `[padL, padL + plotW] × [padT, padT + plotH]`.
 */
export function drawStanceBars(
  ctx,
  samples,
  {
    legCount,
    labels,
    colours,
    padL,
    padT,
    plotW,
    plotH,
    labelX = 8,
    maxBarH = 20,
    barRatio = 0.52,
    flightFill = "rgba(251, 191, 36, 0.22)",
    showLaneGuides = false,
  },
) {
  if (!samples || samples.length < 2) return;
  const tMin = samples[0].t;
  const tMax = Math.max(samples[samples.length - 1].t, tMin + 0.1);
  const toTX = (t) => padL + ((t - tMin) / (tMax - tMin)) * plotW;

  // Shade aerial flight intervals (0 feet touching)
  for (let i = 0; i < samples.length - 1; i++) {
    if (!samples[i].contacts.some(Boolean)) {
      const x1 = toTX(samples[i].t);
      const x2 = toTX(samples[i + 1].t);
      ctx.fillStyle = flightFill;
      ctx.fillRect(x1, padT, Math.max(1, x2 - x1), plotH);
    }
  }

  const rowH = plotH / legCount;
  for (let r = 0; r < legCount; r++) {
    const yMid = padT + r * rowH + rowH * 0.5;
    if (showLaneGuides) {
      ctx.strokeStyle = "#f1f5f9";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(padL, padT + r * rowH);
      ctx.lineTo(padL + plotW, padT + r * rowH);
      ctx.stroke();
    }

    ctx.font = "600 11px ui-monospace, SFMono-Regular, monospace";
    ctx.fillStyle = "#475569";
    ctx.fillText(labels[r], labelX, yMid + 4);

    const barH = Math.min(maxBarH, rowH * barRatio);
    ctx.fillStyle = colours[r];
    let runStart = null;
    for (let i = 0; i < samples.length; i++) {
      const down = Boolean(samples[i].contacts[r]);
      if (down && runStart === null) {
        runStart = samples[i].t;
      } else if (!down && runStart !== null) {
        const x1 = toTX(runStart);
        const x2 = toTX(samples[i].t);
        ctx.beginPath();
        ctx.roundRect(x1, yMid - barH / 2, Math.max(2, x2 - x1), barH, 3);
        ctx.fill();
        runStart = null;
      }
    }
    if (runStart !== null) {
      const x1 = toTX(runStart);
      const x2 = toTX(tMax);
      ctx.beginPath();
      ctx.roundRect(x1, yMid - barH / 2, Math.max(2, x2 - x1), barH, 3);
      ctx.fill();
    }
  }

  ctx.strokeStyle = "#e2e8f0";
  ctx.lineWidth = 1;
  ctx.strokeRect(padL, padT, plotW, plotH);
}
