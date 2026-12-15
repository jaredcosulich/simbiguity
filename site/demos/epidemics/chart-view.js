// chart-view.js — renders epidemic curves, ODE overlays, Gillespie ensembles, and thresholds.

function plotSeries(ctx, points, xScale, yScale, color, width, dash = []) {
  if (points.length < 2) return;
  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = width;
  ctx.setLineDash(dash);
  ctx.beginPath();
  for (let i = 0; i < points.length; i++) {
    const px = xScale(points[i][0]);
    const py = yScale(points[i][1]);
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.stroke();
  ctx.restore();
}

function drawLegend(ctx, startX, y, items) {
  ctx.save();
  ctx.font = "11px system-ui, -apple-system, sans-serif";
  ctx.textAlign = "left";
  let x = startX;
  for (const item of items) {
    ctx.strokeStyle = item.color;
    ctx.lineWidth = 2.2;
    ctx.setLineDash(item.dash ? [4, 3] : []);
    ctx.beginPath();
    ctx.moveTo(x, y - 3);
    ctx.lineTo(x + 14, y - 3);
    ctx.stroke();
    ctx.fillStyle = "#334155";
    ctx.fillText(item.label, x + 18, y);
    x += 24 + ctx.measureText(item.label).width + 8;
  }
  ctx.restore();
}

function drawGridAndAxes(ctx, layout, maxT, scene, xScale, yScale) {
  const { padL, padT, plotW, plotH } = layout;
  ctx.strokeStyle = "#ece9e1";
  ctx.lineWidth = 1;
  const yTicks =
    scene === "well-mixed"
      ? [0, 0.25, 0.5, 0.75, 1.0]
      : scene === "fizzle"
        ? [0, 0.05, 0.1, 0.15, 0.2, 0.25]
        : [0, 0.1, 0.2, 0.3, 0.4];
  ctx.font = "11px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#58606f";
  ctx.textAlign = "right";
  for (const yt of yTicks) {
    const py = yScale(yt);
    ctx.beginPath();
    ctx.moveTo(padL, py);
    ctx.lineTo(padL + plotW, py);
    ctx.stroke();
    ctx.fillText(`${Math.round(yt * 100)}%`, padL - 6, py + 3.5);
  }

  ctx.textAlign = "center";
  const xStep = maxT <= 45 ? 10 : 20;
  for (let xt = 0; xt <= maxT + 0.01; xt += xStep) {
    const px = xScale(xt);
    ctx.beginPath();
    ctx.moveTo(px, padT);
    ctx.lineTo(px, padT + plotH);
    ctx.stroke();
    ctx.fillText(`${Math.round(xt)}d`, px, padT + plotH + 16);
  }

  ctx.strokeStyle = "#cbd5e1";
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, padT + plotH);
  ctx.lineTo(padL + plotW, padT + plotH);
  ctx.stroke();
}

/** Extracts `[t, value]` series arrays from a packed WASM snapshot history buffer. */
export function extractHistorySeries(snap) {
  const { historyLen, historyStride, history } = snap;
  const netS = [];
  const netI = [];
  const netR = [];
  const odeS = [];
  const odeI = [];
  const odeR = [];
  const cmpI = [];
  for (let i = 0; i < historyLen; i++) {
    const off = i * historyStride;
    const t = history[off];
    netS.push([t, history[off + 1]]);
    netI.push([t, history[off + 2]]);
    netR.push([t, history[off + 3]]);
    odeS.push([t, history[off + 4]]);
    odeI.push([t, history[off + 5]]);
    odeR.push([t, history[off + 6]]);
    cmpI.push([t, history[off + 7]]);
  }
  return { netS, netI, netR, odeS, odeI, odeR, cmpI };
}

function drawWellMixedCurves(ctx, layout, series, readouts, xScale, yScale) {
  const { padL, plotW } = layout;
  if (readouts.r0 > 1.0) {
    const sThresh = 1.0 / readouts.r0;
    const py = yScale(sThresh);
    ctx.save();
    ctx.strokeStyle = "rgba(100, 116, 139, 0.5)";
    ctx.setLineDash([4, 4]);
    ctx.beginPath();
    ctx.moveTo(padL, py);
    ctx.lineTo(padL + plotW, py);
    ctx.stroke();
    ctx.fillStyle = "#475569";
    ctx.textAlign = "right";
    ctx.font = "10.5px system-ui, -apple-system, sans-serif";
    ctx.fillText(`S = N/R₀ (${Math.round(sThresh * 100)}%)`, padL + plotW - 4, py - 4);
    ctx.restore();
  }
  plotSeries(ctx, series.odeS, xScale, yScale, "rgba(100, 116, 139, 0.55)", 1.6, [5, 4]);
  plotSeries(ctx, series.odeR, xScale, yScale, "rgba(13, 148, 136, 0.55)", 1.6, [5, 4]);
  plotSeries(ctx, series.odeI, xScale, yScale, "rgba(185, 28, 28, 0.65)", 1.9, [5, 4]);
  plotSeries(ctx, series.netS, xScale, yScale, "#64748b", 1.8);
  plotSeries(ctx, series.netR, xScale, yScale, "#0d9488", 1.8);
  plotSeries(ctx, series.netI, xScale, yScale, "#dc2626", 2.5);
  drawLegend(ctx, padL + 6, 14, [
    { label: "Village I(t)", color: "#dc2626", dash: false },
    { label: "SIR ODE I(t)", color: "#b91c1c", dash: true },
    { label: "S(t)", color: "#64748b", dash: false },
    { label: "R(t)", color: "#0d9488", dash: false },
  ]);
}

function drawFizzleCurves(ctx, layout, series, snap, xScale, yScale) {
  const { ensembleRuns, ensembleStride, ensemble } = snap;
  const ensDt = 0.75;
  for (let run = 0; run < ensembleRuns; run++) {
    const pts = [];
    let peak = 0;
    for (let k = 0; k < ensembleStride; k++) {
      const val = ensemble[run * ensembleStride + k];
      if (val > peak) peak = val;
      pts.push([k * ensDt, val]);
    }
    const color = peak < 0.04 ? "rgba(217, 119, 6, 0.45)" : "rgba(220, 38, 38, 0.32)";
    plotSeries(ctx, pts, xScale, yScale, color, 1.3);
  }
  plotSeries(ctx, series.odeI, xScale, yScale, "#1f2937", 2.0, [5, 4]);
  plotSeries(ctx, series.netI, xScale, yScale, "#dc2626", 2.5);
  drawLegend(ctx, layout.padL + 6, 14, [
    { label: "Active town", color: "#dc2626", dash: false },
    { label: "ODE mean", color: "#1f2937", dash: true },
    { label: "12 Gillespie runs", color: "#d97706", dash: false },
  ]);
}

function drawVaccinationCurves(ctx, layout, series, state, xScale, yScale) {
  plotSeries(ctx, series.netI, xScale, yScale, "#dc2626", 2.4);
  plotSeries(ctx, series.cmpI, xScale, yScale, "#2563eb", 2.4);
  plotSeries(ctx, series.odeI, xScale, yScale, "rgba(100, 116, 139, 0.55)", 1.5, [5, 4]);
  const rightLabel = state.strategy === "ring" ? "Ring vax I(t)" : "Hub-targeted I(t)";
  drawLegend(ctx, layout.padL + 6, 14, [
    { label: "Random vax I(t)", color: "#dc2626", dash: false },
    { label: rightLabel, color: "#2563eb", dash: false },
    { label: "ODE", color: "#64748b", dash: true },
  ]);
}

function drawDistancingCurves(ctx, layout, series, xScale, yScale) {
  const { padL, plotW } = layout;
  const capY = yScale(0.15);
  ctx.save();
  ctx.strokeStyle = "rgba(180, 83, 9, 0.7)";
  ctx.lineWidth = 1.4;
  ctx.setLineDash([6, 4]);
  ctx.beginPath();
  ctx.moveTo(padL, capY);
  ctx.lineTo(padL + plotW, capY);
  ctx.stroke();
  ctx.fillStyle = "#92400e";
  ctx.textAlign = "right";
  ctx.font = "10.5px system-ui, -apple-system, sans-serif";
  ctx.fillText("Hospital capacity (15%)", padL + plotW - 4, capY - 4);
  ctx.restore();

  plotSeries(ctx, series.cmpI, xScale, yScale, "#dc2626", 2.3);
  plotSeries(ctx, series.netI, xScale, yScale, "#2563eb", 2.5);
  plotSeries(ctx, series.odeI, xScale, yScale, "rgba(37, 99, 235, 0.5)", 1.5, [5, 4]);
  drawLegend(ctx, padL + 6, 14, [
    { label: "Unmitigated I(t)", color: "#dc2626", dash: false },
    { label: "Distancing I(t)", color: "#2563eb", dash: false },
    { label: "Distanced ODE", color: "#3b82f6", dash: true },
  ]);
}

/**
 * Draws the right-hand epidemic time-series chart tailored to the active scene.
 */
export function drawCurveChart(canvas, snap, state) {
  if (!canvas || !snap) return;
  const dpr = Math.min((typeof window !== "undefined" && window.devicePixelRatio) || 1, 2);
  const cssW = canvas.clientWidth || 460;
  const cssH = canvas.clientHeight || 288;
  if (canvas.width !== Math.round(cssW * dpr) || canvas.height !== Math.round(cssH * dpr)) {
    canvas.width = Math.round(cssW * dpr);
    canvas.height = Math.round(cssH * dpr);
  }
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  ctx.save();
  ctx.scale(dpr, dpr);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, cssW, cssH);

  const layout = {
    padL: 42,
    padT: 24,
    plotW: Math.max(40, cssW - 56),
    plotH: Math.max(40, cssH - 54),
  };
  const { historyLen, historyStride, history, readouts } = snap;
  const lastT = historyLen > 0 ? history[(historyLen - 1) * historyStride] : 30;
  const maxT = Math.max(state.scene === "fizzle" ? 60 : 40, lastT);
  const yMax = state.scene === "well-mixed" ? 1.0 : state.scene === "fizzle" ? 0.25 : 0.45;
  const xScale = (t) => layout.padL + (Math.min(t, maxT) / maxT) * layout.plotW;
  const yScale = (v) => layout.padT + (1.0 - Math.min(Math.max(v, 0), yMax) / yMax) * layout.plotH;

  drawGridAndAxes(ctx, layout, maxT, state.scene, xScale, yScale);
  const series = extractHistorySeries(snap);

  if (state.scene === "well-mixed") {
    drawWellMixedCurves(ctx, layout, series, readouts, xScale, yScale);
  } else if (state.scene === "fizzle") {
    drawFizzleCurves(ctx, layout, series, snap, xScale, yScale);
  } else if (state.scene === "vaccination") {
    drawVaccinationCurves(ctx, layout, series, state, xScale, yScale);
  } else {
    drawDistancingCurves(ctx, layout, series, xScale, yScale);
  }
  ctx.restore();
}
