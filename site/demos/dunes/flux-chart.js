// flux-chart.js — 2D canvas Bagnold flux-vs-wind plot showing the threshold u*t
// and the cube-law transport curve q(u*) = C·√(d/D)·(ρ/g)·u*³.

/** Computes axes, scales, threshold marker, and polyline coordinates. */
export function computeFluxChartLayout(readouts, width, height) {
  const pad = { left: 46, right: 14, top: 24, bottom: 30 };
  const plotW = Math.max(40, width - pad.left - pad.right);
  const plotH = Math.max(40, height - pad.top - pad.bottom);

  const us = Array.isArray(readouts?.curve_u) ? readouts.curve_u : [];
  const qActive = Array.isArray(readouts?.curve_q_active) ? readouts.curve_q_active : [];
  const qSand = Array.isArray(readouts?.curve_q_sand) ? readouts.curve_q_sand : [];
  const qSnow = Array.isArray(readouts?.curve_q_snow) ? readouts.curve_q_snow : [];

  const maxU = us.length > 0 ? Math.max(...us, 0.8) : 0.8;
  const maxQ = Math.max(0.05, ...qActive, ...qSand, ...qSnow) * 1.1;

  const xOf = (u) => pad.left + (Math.max(0, Math.min(maxU, u)) / maxU) * plotW;
  const yOf = (q) => pad.top + plotH - (Math.max(0, Math.min(maxQ, q)) / maxQ) * plotH;

  const toPoints = (qs) =>
    us.slice(0, qs.length).map((u, i) => ({ x: xOf(u), y: yOf(qs[i]) }));

  return {
    pad,
    plotW,
    plotH,
    maxU,
    maxQ,
    xOf,
    yOf,
    thresholdX: xOf(Number(readouts?.u_star_t) || 0.23),
    operatingPoint: {
      x: xOf(Number(readouts?.u_star) || 0),
      y: yOf(Number(readouts?.flux_kg_m_s) || 0),
    },
    series: {
      active: toPoints(qActive),
      sand: toPoints(qSand),
      snow: toPoints(qSnow),
    },
  };
}

/** Renders the Bagnold flux-vs-wind chart onto a 2D canvas element. */
export function drawFluxChart(canvas, readouts) {
  if (!canvas || !readouts) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const width = canvas.width || 300;
  const height = canvas.height || 185;
  const layout = computeFluxChartLayout(readouts, width, height);
  const { pad, plotW, plotH, maxU, maxQ, xOf, yOf, thresholdX, operatingPoint, series } = layout;

  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, width, height);

  // Shaded sub-threshold no-transport region (u* < u*t).
  ctx.fillStyle = "rgba(220, 38, 38, 0.06)";
  ctx.fillRect(pad.left, pad.top, Math.max(0, thresholdX - pad.left), plotH);

  // Subtle gridlines & axis tick labels.
  ctx.strokeStyle = "#e6ecf3";
  ctx.lineWidth = 1;
  ctx.font = "11px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#5a6475";

  for (let i = 0; i <= 4; i++) {
    const q = (maxQ * i) / 4;
    const y = yOf(q);
    ctx.beginPath();
    ctx.moveTo(pad.left, y);
    ctx.lineTo(pad.left + plotW, y);
    ctx.stroke();
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    ctx.fillText(q.toFixed(2), pad.left - 5, y);
  }

  for (const uTick of [0.0, 0.2, 0.4, 0.6, 0.8]) {
    if (uTick > maxU + 0.001) continue;
    const x = xOf(uTick);
    ctx.beginPath();
    ctx.moveTo(x, pad.top);
    ctx.lineTo(x, pad.top + plotH);
    ctx.stroke();
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    ctx.fillText(uTick.toFixed(1), x, pad.top + plotH + 5);
  }

  // Axis frame & bottom label.
  ctx.strokeStyle = "#bcc7d6";
  ctx.strokeRect(pad.left, pad.top, plotW, plotH);
  ctx.textAlign = "center";
  ctx.textBaseline = "bottom";
  ctx.fillStyle = "#3c4657";
  ctx.fillText("Friction velocity u* (m/s)  ·  q ∝ u*³", pad.left + plotW / 2, height - 2);

  // Threshold vertical dashed line at u*t.
  ctx.save();
  ctx.strokeStyle = "#dc2626";
  ctx.lineWidth = 1.5;
  ctx.setLineDash([4, 3]);
  ctx.beginPath();
  ctx.moveTo(thresholdX, pad.top);
  ctx.lineTo(thresholdX, pad.top + plotH);
  ctx.stroke();
  ctx.restore();

  ctx.fillStyle = "#b91c1c";
  ctx.textAlign = "left";
  ctx.textBaseline = "top";
  ctx.fillText(`u*t=${readouts.u_star_t.toFixed(2)}`, Math.min(thresholdX + 3, pad.left + plotW - 48), pad.top + 3);

  const strokeSeries = (pts, color, widthPx, dash) => {
    if (pts.length < 2) return;
    ctx.save();
    ctx.strokeStyle = color;
    ctx.lineWidth = widthPx;
    ctx.setLineDash(dash);
    ctx.beginPath();
    ctx.moveTo(pts[0].x, pts[0].y);
    for (let i = 1; i < pts.length; i++) {
      ctx.lineTo(pts[i].x, pts[i].y);
    }
    ctx.stroke();
    ctx.restore();
  };

  // Reference comparison curves (dashed) + active material curve (bold solid).
  const activeColor = readouts.is_snow ? "#2563eb" : "#d97706";
  const refSeries = readouts.is_snow ? series.sand : series.snow;
  const refColor = readouts.is_snow ? "#b45309" : "#3b82f6";
  const refLabel = readouts.is_snow ? "Sand" : "Snow";

  strokeSeries(refSeries, refColor, 1.4, [4, 4]);
  strokeSeries(series.active, activeColor, 2.4, []);

  // Current operating point (u*, q).
  ctx.beginPath();
  ctx.arc(operatingPoint.x, operatingPoint.y, 4.5, 0, Math.PI * 2);
  ctx.fillStyle = readouts.saltating ? activeColor : "#dc2626";
  ctx.fill();
  ctx.lineWidth = 1.5;
  ctx.strokeStyle = "#ffffff";
  ctx.stroke();

  // Compact top legend.
  const legend = [
    { label: "Active", color: activeColor },
    { label: refLabel, color: refColor },
    { label: "u*t", color: "#dc2626" },
  ];
  let lx = pad.left;
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  for (const item of legend) {
    ctx.fillStyle = item.color;
    ctx.fillRect(lx, 7, 10, 4);
    ctx.fillStyle = "#2b3545";
    ctx.fillText(item.label, lx + 14, 10);
    lx += 70;
  }
}
