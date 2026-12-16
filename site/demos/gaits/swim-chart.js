// swim-chart.js — Strouhal number cruising-band gauge & spine amplitude envelope chart.

import { resizeCanvas } from "./canvas-utils.js";

const SWIM_COLOURS = Object.freeze({
  trout: "#0369a1",
  eel: "#0f766e",
  tuna: "#1d4ed8",
  sprint: "#c2410c",
});

/** Draws Strouhal number band comparison (top) and body amplitude envelope A(x) (bottom). */
export function drawSwimChart(
  canvas,
  primary,
  secondary,
  { primaryLabel = "Trout", secondaryLabel = "Eel", primaryKey = "trout", secondaryKey = "eel" } = {},
) {
  const { ctx, w, h } = resizeCanvas(canvas, 330);
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  const padL = 44;
  const padR = 16;
  const plotW = w - padL - padR;

  // --- Top half: Strouhal number gauge (0.0 to 0.6) ---
  const gaugeY = 48;
  const gaugeH = 26;
  const stMax = 0.6;
  const toStX = (st) => padL + (Math.max(0, Math.min(stMax, st)) / stMax) * plotW;

  ctx.font = "600 12px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#0f172a";
  ctx.fillText("Strouhal Number  St = f · A / U", 12, 22);
  ctx.font = "11px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#15803d";
  ctx.fillText("Optimal cruise band: 0.20 – 0.40 (Taylor et al. 2003)", 12, 38);

  ctx.fillStyle = "#f1f5f9";
  ctx.beginPath();
  ctx.roundRect(padL, gaugeY, plotW, gaugeH, 6);
  ctx.fill();

  const bx1 = toStX(0.2);
  const bx2 = toStX(0.4);
  ctx.fillStyle = "rgba(34, 197, 94, 0.24)";
  ctx.fillRect(bx1, gaugeY, bx2 - bx1, gaugeH);
  ctx.strokeStyle = "#16a34a";
  ctx.lineWidth = 1.5;
  ctx.strokeRect(bx1, gaugeY, bx2 - bx1, gaugeH);

  ctx.font = "10.5px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#64748b";
  for (const tick of [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6]) {
    const tx = toStX(tick);
    ctx.fillText(tick.toFixed(1), tx - 9, gaugeY + gaugeH + 14);
  }

  const markers = [
    {
      snap: primary,
      label: primaryLabel,
      colour: SWIM_COLOURS[primaryKey] ?? SWIM_COLOURS.trout,
      dy: -6,
    },
  ];
  if (secondary) {
    markers.push({
      snap: secondary,
      label: secondaryLabel,
      colour: SWIM_COLOURS[secondaryKey] ?? SWIM_COLOURS.eel,
      dy: 6,
    });
  }
  for (const m of markers) {
    if (!m.snap || m.snap.strouhal <= 0) continue;
    const mx = toStX(m.snap.strouhal);
    const my = gaugeY + gaugeH / 2 + m.dy;
    ctx.fillStyle = m.colour;
    ctx.beginPath();
    ctx.arc(mx, my, 5.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.5;
    ctx.stroke();
  }

  let legX = padL;
  const legY = gaugeY + gaugeH + 30;
  ctx.font = "600 11px system-ui, -apple-system, sans-serif";
  for (const m of markers) {
    ctx.fillStyle = m.colour;
    ctx.fillRect(legX, legY - 8, 10, 10);
    ctx.fillStyle = "#334155";
    const txt = `${m.label}: St=${m.snap.strouhal.toFixed(3)} (${m.snap.speed.toFixed(2)} m/s)`;
    ctx.fillText(txt, legX + 14, legY + 1);
    legX += ctx.measureText(txt).width + 26;
  }

  // --- Bottom half: Body amplitude envelope e(x/L) ---
  const envTop = 148;
  const envH = h - envTop - 32;
  ctx.font = "600 12px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#0f172a";
  ctx.fillText("Spine Amplitude Envelope  A(x) / A_tail  (Snout → Tail)", 12, envTop - 10);

  ctx.strokeStyle = "#e2e8f0";
  ctx.lineWidth = 1;
  ctx.strokeRect(padL, envTop, plotW, envH);

  ctx.font = "10.5px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#64748b";
  for (const v of [0, 0.5, 1.0]) {
    const gy = envTop + (1 - v) * envH;
    ctx.beginPath();
    ctx.moveTo(padL, gy);
    ctx.lineTo(padL + plotW, gy);
    ctx.stroke();
    ctx.fillText(v.toFixed(1), 10, gy + 4);
  }
  ctx.fillText("Snout (0)", padL, envTop + envH + 16);
  ctx.fillText("Midbody (0.5)", padL + plotW * 0.42, envTop + envH + 16);
  ctx.fillText("Tail (L)", padL + plotW - 44, envTop + envH + 16);

  for (const m of markers) {
    const env = m.snap?.envelope || [];
    if (env.length < 2) continue;
    ctx.save();
    ctx.strokeStyle = m.colour;
    ctx.lineWidth = 2.4;
    ctx.beginPath();
    for (let i = 0; i < env.length; i++) {
      const x = padL + (i / (env.length - 1)) * plotW;
      const y = envTop + (1 - Math.max(0, Math.min(1, env[i]))) * envH;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
    ctx.restore();
  }
}
