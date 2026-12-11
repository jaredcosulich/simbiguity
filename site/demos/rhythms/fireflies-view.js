// Fireflies (Kuramoto) canvas renderers: phase ring + r(t) order chart.

import { setupCanvas } from "./canvas-utils.js";
import { fireflyGlow } from "./state.js";

/** Draws the twilight firefly phase ring and the Kuramoto order-parameter arrow. */
export function drawFireflyRing(canvas, snap) {
  const { ctx, w, h } = setupCanvas(canvas);
  ctx.fillStyle = "#0e1526";
  ctx.fillRect(0, 0, w, h);

  const cx = w * 0.5;
  const cy = h * 0.5;
  const radius = Math.min(w, h) * 0.37;

  // Soft twilight vignette
  const bgGrad = ctx.createRadialGradient(cx, cy, radius * 0.1, cx, cy, radius * 1.45);
  bgGrad.addColorStop(0, "rgba(30, 58, 138, 0.25)");
  bgGrad.addColorStop(1, "rgba(8, 12, 24, 0.0)");
  ctx.fillStyle = bgGrad;
  ctx.fillRect(0, 0, w, h);

  // Unit phase circle and subtle crosshair
  ctx.strokeStyle = "rgba(148, 163, 184, 0.22)";
  ctx.lineWidth = 1.25;
  ctx.beginPath();
  ctx.arc(cx, cy, radius, 0, Math.PI * 2);
  ctx.stroke();

  ctx.strokeStyle = "rgba(148, 163, 184, 0.12)";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(cx - radius - 14, cy);
  ctx.lineTo(cx + radius + 14, cy);
  ctx.moveTo(cx, cy - radius - 14);
  ctx.lineTo(cx, cy + radius + 14);
  ctx.stroke();
  ctx.setLineDash([]);

  // Flash marker at θ = 0 (3 o'clock)
  ctx.fillStyle = "rgba(254, 240, 138, 0.65)";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText("flash (θ = 0)", cx + radius + 10, cy + 4);

  // Fireflies placed at their phase θ_i around the ring
  const phases = snap.phases || [];
  for (let i = 0; i < phases.length; i++) {
    const theta = phases[i];
    const radialJitter = ((i % 5) - 2) * 3.5;
    const rr = radius + radialJitter;
    const x = cx + Math.cos(theta) * rr;
    const y = cy - Math.sin(theta) * rr;
    const glow = fireflyGlow(theta);

    if (glow > 0.08) {
      const haloR = 8 + glow * 16;
      const g = ctx.createRadialGradient(x, y, 0.5, x, y, haloR);
      g.addColorStop(0, `rgba(254, 249, 195, ${0.35 + 0.6 * glow})`);
      g.addColorStop(0.45, `rgba(250, 204, 21, ${0.22 + 0.45 * glow})`);
      g.addColorStop(1, "rgba(250, 204, 21, 0)");
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(x, y, haloR, 0, Math.PI * 2);
      ctx.fill();
    }

    ctx.fillStyle = glow > 0.35 ? "#fef08a" : `rgba(251, 191, 36, ${0.35 + 0.55 * glow})`;
    ctx.beginPath();
    ctx.arc(x, y, 2.8 + glow * 2.4, 0, Math.PI * 2);
    ctx.fill();
  }

  // Order parameter arrow Z = r e^{iψ}
  const arrowLen = snap.r * radius;
  const ax = cx + Math.cos(snap.psi) * arrowLen;
  const ay = cy - Math.sin(snap.psi) * arrowLen;

  ctx.strokeStyle = "#38bdf8";
  ctx.lineWidth = 3;
  ctx.beginPath();
  ctx.moveTo(cx, cy);
  ctx.lineTo(ax, ay);
  ctx.stroke();

  if (arrowLen > 8) {
    const angle = Math.atan2(ay - cy, ax - cx);
    const head = 10;
    ctx.fillStyle = "#38bdf8";
    ctx.beginPath();
    ctx.moveTo(ax, ay);
    ctx.lineTo(ax - head * Math.cos(angle - 0.42), ay - head * Math.sin(angle - 0.42));
    ctx.lineTo(ax - head * Math.cos(angle + 0.42), ay - head * Math.sin(angle + 0.42));
    ctx.closePath();
    ctx.fill();
  }

  ctx.fillStyle = "#e2e8f0";
  ctx.beginPath();
  ctx.arc(cx, cy, 3.5, 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = "#bae6fd";
  ctx.font = "600 12px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "left";
  ctx.fillText(`r = ${snap.r.toFixed(3)}`, 12, 22);
  ctx.fillStyle = "#94a3b8";
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillText(`N = ${phases.length} fireflies`, 12, h - 12);
}

/** Draws the order-parameter r(t) time series with theoretical asymptote. */
export function drawOrderChart(canvas, snap, coupling) {
  const { ctx, w, h } = setupCanvas(canvas);
  ctx.fillStyle = "#fbfaf7";
  ctx.fillRect(0, 0, w, h);

  const pad = { l: 44, r: 16, t: 18, b: 30 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;

  // Grid lines
  ctx.strokeStyle = "#e7e5dd";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "right";
  for (const yv of [0, 0.25, 0.5, 0.75, 1.0]) {
    const y = pad.t + ph * (1 - yv);
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + pw, y);
    ctx.stroke();
    ctx.fillText(yv.toFixed(2), pad.l - 6, y + 3.5);
  }

  // Theoretical r∞ dashed line
  if (snap.theoreticalOrder !== null) {
    const yTh = pad.t + ph * (1 - snap.theoreticalOrder);
    ctx.strokeStyle = "#0f766e";
    ctx.lineWidth = 1.5;
    ctx.setLineDash([6, 4]);
    ctx.beginPath();
    ctx.moveTo(pad.l, yTh);
    ctx.lineTo(pad.l + pw, yTh);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = "#0f766e";
    ctx.textAlign = "right";
    const labelY = snap.theoreticalOrder < 0.15 ? pad.t + 14 : Math.max(pad.t + 14, yTh - 8);
    ctx.fillText(`theory r∞ = ${snap.theoreticalOrder.toFixed(2)}`, pad.l + pw - 6, labelY);
  }

  // r(t) trace
  const hist = snap.history || [];
  if (hist.length > 1) {
    const t0 = hist[0].t;
    const t1 = Math.max(t0 + 1e-6, hist[hist.length - 1].t);
    ctx.strokeStyle = "#1d4ed8";
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    for (let i = 0; i < hist.length; i++) {
      const x = pad.l + ((hist[i].t - t0) / (t1 - t0)) * pw;
      const y = pad.t + (1 - Math.max(0, Math.min(1, hist[i].r))) * ph;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    ctx.fillStyle = "#5b6170";
    ctx.textAlign = "left";
    ctx.fillText(`${t0.toFixed(1)} s`, pad.l, h - 10);
    ctx.textAlign = "right";
    ctx.fillText(`${t1.toFixed(1)} s`, pad.l + pw, h - 10);
  }

  ctx.fillStyle = "#1b1f27";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(
    `Order parameter r(t)  ·  K = ${coupling.toFixed(2)}, K_c = ${snap.criticalCoupling.toFixed(2)}`,
    pad.l + pw * 0.5,
    h - 10,
  );
}
