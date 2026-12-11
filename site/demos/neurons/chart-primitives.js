// chart-primitives.js — shared Canvas 2D axes, colour mapping, and series helpers.

/** Maps membrane voltage (-80..+45 mV) to a high-contrast scientific RGB triple. */
export function voltageToRgb(vMv) {
  const t = Math.max(0, Math.min(1, (vMv + 80) / 125));
  // Deep slate-blue (-80 mV) -> cool teal (-50 mV) -> warm amber (-10 mV) -> bright crimson-gold (+45 mV)
  if (t < 0.25) {
    const u = t / 0.25;
    return [
      Math.round(24 + u * 16),
      Math.round(42 + u * 60),
      Math.round(78 + u * 54),
    ];
  }
  if (t < 0.55) {
    const u = (t - 0.25) / 0.3;
    return [
      Math.round(40 + u * 185),
      Math.round(102 + u * 68),
      Math.round(132 - u * 72),
    ];
  }
  const u = (t - 0.55) / 0.45;
  return [
    Math.round(225 + u * 28),
    Math.round(170 - u * 120 + u * u * 140),
    Math.round(60 - u * 25 + u * u * 110),
  ];
}

/** Linear mapping helper from data coordinate to pixel coordinate. */
export function scaleLinear(val, dMin, dMax, pMin, pMax) {
  if (dMax === dMin) return pMin;
  return pMin + ((val - dMin) / (dMax - dMin)) * (pMax - pMin);
}

/** Configures a high-DPI 2D canvas backing store and clears the frame. */
export function setupCanvas(canvas) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(300, Math.round(rect.width || 600));
  const h = Math.max(140, Math.round(rect.height || 220));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { ctx, w, h };
}

/** Draws Cartesian grid lines, tick labels, axes, and axis titles. */
export function drawGridAndAxes(ctx, pad, plotW, plotH, xTicks, yTicks, xLabel, yLabel) {
  ctx.save();
  ctx.strokeStyle = "#e8e5dc";
  ctx.lineWidth = 1;
  ctx.font = "11px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#5b6170";

  for (const { frac, label } of yTicks) {
    const y = pad.t + plotH * (1 - frac);
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + plotW, y);
    ctx.stroke();
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    ctx.fillText(label, pad.l - 6, y);
  }

  for (const { frac, label } of xTicks) {
    const x = pad.l + plotW * frac;
    ctx.beginPath();
    ctx.moveTo(x, pad.t);
    ctx.lineTo(x, pad.t + plotH);
    ctx.stroke();
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    ctx.fillText(label, x, pad.t + plotH + 5);
  }

  ctx.strokeStyle = "#bdb9ae";
  ctx.beginPath();
  ctx.moveTo(pad.l, pad.t);
  ctx.lineTo(pad.l, pad.t + plotH);
  ctx.lineTo(pad.l + plotW, pad.t + plotH);
  ctx.stroke();

  if (xLabel) {
    ctx.textAlign = "center";
    ctx.textBaseline = "bottom";
    ctx.fillText(xLabel, pad.l + plotW / 2, pad.t + plotH + 28);
  }
  if (yLabel) {
    ctx.save();
    ctx.translate(13, pad.t + plotH / 2);
    ctx.rotate(-Math.PI / 2);
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    ctx.fillText(yLabel, 0, 0);
    ctx.restore();
  }
  ctx.restore();
}

/** Strokes an `(xs, ys)` polyline into the given plot box. */
export function strokeSeries(
  ctx,
  xs,
  ys,
  xMin,
  xMax,
  yMin,
  yMax,
  pad,
  plotW,
  plotH,
  color,
  width = 2,
  dash = [],
) {
  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = width;
  ctx.setLineDash(dash);
  ctx.beginPath();
  for (let i = 0; i < xs.length; i++) {
    const px = scaleLinear(xs[i], xMin, xMax, pad.l, pad.l + plotW);
    const py = scaleLinear(ys[i], yMin, yMax, pad.t + plotH, pad.t);
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.stroke();
  ctx.restore();
}
