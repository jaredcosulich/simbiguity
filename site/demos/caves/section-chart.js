// section-chart.js — 2D cross-section & speleothem telemetry chart for the Caves showcase.

/**
 * Draws the 2D cutaway chart onto `canvas`:
 * - `hillside`: limestone topography, water-table mound, and hill-foot spring zone
 * - `well`: radial hydraulic head profile dipping into the central Thiem cone
 * - `karst`: limestone profile + log-scaled conduit aperture bars along the hill
 * - `chamber`: soil vs. cave equilibrium calcite concentration and stalactite/stalagmite bars
 */
export function drawSectionChart(canvas, readouts) {
  if (!canvas || !readouts) return;
  const ctx = canvas.getContext?.("2d");
  if (!ctx) return;

  const w = canvas.width || 300;
  const h = canvas.height || 190;
  ctx.clearRect(0, 0, w, h);

  // Clean light backdrop.
  ctx.fillStyle = "#fbfdff";
  ctx.fillRect(0, 0, w, h);

  const padL = 34;
  const padR = 12;
  const padT = 16;
  const padB = 24;
  const plotW = Math.max(10, w - padL - padR);
  const plotH = Math.max(10, h - padT - padB);

  if (readouts.preset === "chamber") {
    drawChamberBars(ctx, readouts, padL, padT, plotW, plotH, w, h);
    return;
  }

  const surf = Array.isArray(readouts.surface) ? readouts.surface : [];
  const wt = Array.isArray(readouts.waterTable) ? readouts.waterTable : [];
  const ap = Array.isArray(readouts.apertureMm) ? readouts.apertureMm : [];
  const n = Math.min(surf.length, wt.length);
  if (n < 2) return;

  let yMin = 0;
  let yMax = 52;
  if (readouts.preset === "well") {
    yMin = Math.min(...wt, 18) - 1;
    yMax = Math.max(...wt, 29) + 1;
  }

  const xOf = (i) => padL + (i / (n - 1)) * plotW;
  const yOf = (val) => padT + (1 - (val - yMin) / Math.max(1e-6, yMax - yMin)) * plotH;

  // Horizontal grid lines.
  ctx.strokeStyle = "#e3ebf3";
  ctx.lineWidth = 1;
  for (let k = 0; k <= 4; k++) {
    const yy = padT + (k / 4) * plotH;
    ctx.beginPath();
    ctx.moveTo(padL, yy);
    ctx.lineTo(padL + plotW, yy);
    ctx.stroke();
  }

  if (readouts.preset === "hillside" || readouts.preset === "karst") {
    // Fill limestone body below ground surface.
    ctx.beginPath();
    ctx.moveTo(xOf(0), padT + plotH);
    for (let i = 0; i < n; i++) ctx.lineTo(xOf(i), yOf(surf[i]));
    ctx.lineTo(xOf(n - 1), padT + plotH);
    ctx.closePath();
    ctx.fillStyle = "#e8e1d1";
    ctx.fill();
  }

  // Fill saturated aquifer below water table.
  ctx.beginPath();
  ctx.moveTo(xOf(0), padT + plotH);
  for (let i = 0; i < n; i++) ctx.lineTo(xOf(i), yOf(wt[i]));
  ctx.lineTo(xOf(n - 1), padT + plotH);
  ctx.closePath();
  ctx.fillStyle = "rgba(32, 134, 204, 0.34)";
  ctx.fill();

  // Karst conduit aperture bars overlaid on the limestone section.
  if (readouts.preset === "karst" && ap.length === n) {
    const barW = Math.max(2, plotW / n - 1);
    for (let i = 0; i < n; i++) {
      const mm = Math.max(0, ap[i]);
      const logFrac = Math.min(1, Math.max(0, (Math.log10(mm + 0.1) + 1) / 3.7));
      const bh = logFrac * plotH * 0.52;
      ctx.fillStyle = mm > 15 ? "#0b4f8a" : "#2596be";
      ctx.fillRect(xOf(i) - barW * 0.5, padT + plotH - bh, barW, bh);
    }
  }

  // Ground surface stroke (hillside/karst).
  if (readouts.preset !== "well") {
    ctx.beginPath();
    for (let i = 0; i < n; i++) {
      const x = xOf(i);
      const y = yOf(surf[i]);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = "#4b6b3a";
    ctx.lineWidth = 2;
    ctx.stroke();
  }

  // Water table / hydraulic head stroke.
  ctx.beginPath();
  for (let i = 0; i < n; i++) {
    const x = xOf(i);
    const y = yOf(wt[i]);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.strokeStyle = "#0e67b4";
  ctx.lineWidth = 2.2;
  ctx.stroke();

  // Well center marker in Well preset.
  if (readouts.preset === "well") {
    const midX = xOf(Math.floor(n / 2));
    ctx.strokeStyle = "#c2410c";
    ctx.lineWidth = 1.6;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(midX, padT);
    ctx.lineTo(midX, padT + plotH);
    ctx.stroke();
    ctx.setLineDash([]);
  }

  // Axis labels.
  ctx.fillStyle = "#505d6e";
  ctx.font = "10px system-ui, sans-serif";
  ctx.fillText(`${Math.round(yMax)} m`, 4, padT + 8);
  ctx.fillText(`${Math.round(yMin)} m`, 4, padT + plotH);
  ctx.fillText(
    readouts.preset === "well" ? "West rim → Well → East spring" : "Ridge → Hill-foot spring",
    padL,
    h - 6,
  );
}

function drawChamberBars(ctx, r, padL, padT, plotW, plotH, _w, h) {
  const maxCa = Math.max(3.5, r.soilCaMmolL * 1.15, r.caveCaMmolL * 1.15);
  const items = [
    { label: "Soil Ca²⁺", val: r.soilCaMmolL, max: maxCa, unit: "mmol/L", color: "#2274a5" },
    { label: "Cave Ca²⁺", val: r.caveCaMmolL, max: maxCa, unit: "mmol/L", color: "#7aa6c2" },
    { label: "Stalactite", val: r.stalactiteCm, max: 220, unit: "cm", color: "#c28b42" },
    { label: "Stalagmite", val: r.stalagmiteCm, max: 220, unit: "cm", color: "#a1682c" },
  ];

  const rowH = plotH / items.length;
  ctx.font = "11px system-ui, sans-serif";
  items.forEach((it, idx) => {
    const y = padT + idx * rowH + 6;
    const barMaxW = plotW - 68;
    const frac = Math.min(1, Math.max(0, it.val / Math.max(1e-6, it.max)));
    ctx.fillStyle = "#334155";
    ctx.fillText(it.label, padL - 26, y + 12);

    ctx.fillStyle = "#e6eef6";
    ctx.fillRect(padL + 42, y + 2, barMaxW, 13);

    ctx.fillStyle = it.color;
    ctx.fillRect(padL + 42, y + 2, barMaxW * frac, 13);

    ctx.fillStyle = "#1e293b";
    ctx.fillText(`${it.val.toFixed(1)} ${it.unit}`, padL + 46, y + 26);
  });

  ctx.fillStyle = "#505d6e";
  ctx.font = "10px system-ui, sans-serif";
  const status =
    r.speleothemRateMmYr <= 1e-6
      ? "Equilibrium matched: calcite growth stopped (0.000 mm/yr)"
      : `Active degassing growth: ${r.speleothemRateMmYr.toFixed(3)} mm/yr`;
  ctx.fillText(status, padL - 24, h - 6);
}
