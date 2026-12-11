// chart-primitives.js — reusable Canvas 2D axes, scaling, line, and color helpers.

export function scaleLinear(v, d0, d1, r0, r1) {
  if (d1 === d0) return (r0 + r1) * 0.5;
  return r0 + ((v - d0) / (d1 - d0)) * (r1 - r0);
}

export function divergingColor(v, maxAbs) {
  const t = Math.max(-1, Math.min(1, v / (maxAbs || 1)));
  if (t >= 0) {
    const r = Math.round(248 - t * 63);
    const g = Math.round(247 - t * 219);
    const b = Math.round(242 - t * 214);
    return `rgb(${r},${g},${b})`;
  }
  const s = -t;
  const r = Math.round(248 - s * 233);
  const g = Math.round(247 - s * 129);
  const b = Math.round(242 - s * 132);
  return `rgb(${r},${g},${b})`;
}

export function setupCanvas(canvas) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(320, Math.round(rect.width || canvas.clientWidth || 520));
  const h = Math.max(160, Math.round(rect.height || canvas.clientHeight || 220));
  if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
    canvas.width = w * dpr;
    canvas.height = h * dpr;
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);
  return { ctx, w, h };
}

export function drawAxes(ctx, pad, plotW, plotH, xTicks, yTicks, xLabel, yLabel) {
  ctx.save();
  ctx.strokeStyle = "#eceae3";
  ctx.lineWidth = 1;
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillStyle = "#5b6170";

  for (const t of yTicks) {
    const y = pad.t + plotH * (1 - t.frac);
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + plotW, y);
    ctx.stroke();
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    ctx.fillText(t.label, pad.l - 6, y);
  }
  for (const t of xTicks) {
    const x = pad.l + plotW * t.frac;
    ctx.beginPath();
    ctx.moveTo(x, pad.t);
    ctx.lineTo(x, pad.t + plotH);
    ctx.stroke();
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    ctx.fillText(t.label, x, pad.t + plotH + 5);
  }

  ctx.strokeStyle = "#9ca3af";
  ctx.beginPath();
  ctx.moveTo(pad.l, pad.t);
  ctx.lineTo(pad.l, pad.t + plotH);
  ctx.lineTo(pad.l + plotW, pad.t + plotH);
  ctx.stroke();

  ctx.fillStyle = "#374151";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "bottom";
  ctx.fillText(xLabel, pad.l + plotW * 0.5, pad.t + plotH + 30);

  ctx.save();
  ctx.translate(10, pad.t + plotH * 0.5);
  ctx.rotate(-Math.PI / 2);
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  ctx.fillText(yLabel, 0, 0);
  ctx.restore();
  ctx.restore();
}

export function strokeLine(ctx, xs, ys, x0, x1, y0, y1, pad, plotW, plotH, color, width = 2.2) {
  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = width;
  ctx.lineJoin = "round";
  ctx.beginPath();
  for (let i = 0; i < xs.length; i++) {
    const px = scaleLinear(xs[i], x0, x1, pad.l, pad.l + plotW);
    const py = scaleLinear(ys[i], y0, y1, pad.t + plotH, pad.t);
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.stroke();
  ctx.restore();
}
