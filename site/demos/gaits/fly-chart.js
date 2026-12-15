// fly-chart.js — Airspeed vs V_min stall threshold & Pennycuick wingbeat frequency chart.

import { resizeCanvas } from "./canvas-utils.js";

const REGIME_COLOURS = Object.freeze({
  takeoff: "#d97706",
  cruise: "#1d4ed8",
  hover: "#0f766e",
  stall: "#be123c",
});

/** Draws Airspeed vs V_min & Altitude (top) + Pennycuick wingbeat frequency scaling (bottom). */
export function drawFlyChart(canvas, snapshot, { species = "pigeon", freqTable = null } = {}) {
  const { ctx, w, h } = resizeCanvas(canvas, 330);
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  const padL = 44;
  const padR = 16;
  const plotW = w - padL - padR;

  // --- Top chart: Airspeed V(t) vs V_min stall threshold ---
  const topY = 30;
  const topH = 128;
  const hist = snapshot.history || [];

  ctx.font = "600 12px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#0f172a";
  ctx.fillText(
    species === "hummingbird"
      ? "Hover Altitude & Airspeed (Symmetrical Figure-8 Stroke)"
      : `Airspeed V(t) vs Minimum Speed V_min = ${snapshot.minSpeed.toFixed(2)} m/s`,
    12,
    19,
  );

  ctx.strokeStyle = "#e2e8f0";
  ctx.lineWidth = 1;
  ctx.strokeRect(padL, topY, plotW, topH);

  const vMax =
    species === "hummingbird" ? 4.0 : Math.max(16, snapshot.minSpeed * 1.9, snapshot.airspeed + 2);
  const toVY = (v) => topY + (1 - Math.max(0, Math.min(vMax, v)) / vMax) * topH;

  if (species !== "hummingbird") {
    const vminY = toVY(snapshot.minSpeed);
    ctx.fillStyle = "rgba(190, 18, 60, 0.09)";
    ctx.fillRect(padL, vminY, plotW, topY + topH - vminY);
    ctx.strokeStyle = "#be123c";
    ctx.setLineDash([5, 4]);
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(padL, vminY);
    ctx.lineTo(padL + plotW, vminY);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.font = "600 10.5px ui-monospace, SFMono-Regular, monospace";
    ctx.fillStyle = "#be123c";
    ctx.fillText(`V_min ${snapshot.minSpeed.toFixed(2)} m/s (stall below)`, padL + 6, vminY + 13);
  }

  ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#64748b";
  for (const frac of [0, 0.5, 1]) {
    const val = vMax * frac;
    ctx.fillText(val.toFixed(0), 12, topY + (1 - frac) * topH + 4);
  }

  if (hist.length > 1) {
    const t0 = hist[0].t;
    const tSpan = Math.max(0.2, hist[hist.length - 1].t - t0);
    const toTX = (t) => padL + ((t - t0) / tSpan) * plotW;

    ctx.save();
    ctx.lineWidth = 2.3;
    for (let i = 1; i < hist.length; i++) {
      ctx.strokeStyle = REGIME_COLOURS[hist[i].regime] ?? "#1d4ed8";
      ctx.beginPath();
      ctx.moveTo(toTX(hist[i - 1].t), toVY(hist[i - 1].airspeed));
      ctx.lineTo(toTX(hist[i].t), toVY(hist[i].airspeed));
      ctx.stroke();
    }
    ctx.restore();

    let yMax = 3.0;
    for (const pt of hist) if (pt.y > yMax) yMax = pt.y;
    ctx.save();
    ctx.strokeStyle = "#64748b";
    ctx.setLineDash([3, 3]);
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    for (let i = 0; i < hist.length; i++) {
      const px = toTX(hist[i].t);
      const py = topY + (1 - Math.max(0, hist[i].y) / (yMax * 1.15)) * topH;
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();
    ctx.restore();
  }

  ctx.font = "10.5px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#475569";
  ctx.fillText("Solid: airspeed V (m/s) · Dashed: altitude y (m)", padL, topY + topH + 14);

  // --- Bottom chart: Pennycuick wingbeat frequency scaling across species ---
  const botTop = 198;
  ctx.font = "600 12px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#0f172a";
  ctx.fillText("Pennycuick Wingbeat Frequency Scaling  (bigger bird flaps slower)", 12, botTop - 6);

  const rows = freqTable || [
    { id: "gull", label: "Gull (1.0 kg)", hz: 3.59, colour: "#64748b" },
    { id: "pigeon", label: "Pigeon (0.4 kg)", hz: 7.72, colour: "#1d4ed8" },
    { id: "hummingbird", label: "Hummingbird (3.2 g)", hz: 34.6, colour: "#0f766e" },
  ];
  const maxHz = Math.max(40, ...rows.map((r) => r.hz));
  const rowH = 34;
  rows.forEach((r, idx) => {
    const ry = botTop + 8 + idx * rowH;
    const isActive = r.id === species;
    ctx.font = `${isActive ? "700" : "500"} 11px system-ui, -apple-system, sans-serif`;
    ctx.fillStyle = isActive ? "#0f172a" : "#475569";
    ctx.fillText(r.label, 12, ry + 14);

    const barX = 138;
    const barMaxW = w - barX - 66;
    const barW = Math.max(8, (r.hz / maxHz) * barMaxW);
    ctx.fillStyle = "#f1f5f9";
    ctx.beginPath();
    ctx.roundRect(barX, ry + 2, barMaxW, 17, 4);
    ctx.fill();

    ctx.fillStyle = r.colour;
    ctx.globalAlpha = isActive ? 1.0 : 0.45;
    ctx.beginPath();
    ctx.roundRect(barX, ry + 2, barW, 17, 4);
    ctx.fill();
    ctx.globalAlpha = 1.0;

    ctx.font = "600 11px ui-monospace, SFMono-Regular, monospace";
    ctx.fillStyle = "#0f172a";
    ctx.fillText(`${r.hz.toFixed(2)} Hz`, barX + barMaxW + 8, ry + 14);
  });
}
