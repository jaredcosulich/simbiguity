// charts.js — Canvas plotting primitives and pure axis-range helpers for the Signals demo.

export function computeSymmetricRange(arrays, minAbs = 1.4, margin = 1.15) {
  let maxAbs = minAbs;
  for (const arr of arrays) {
    for (let i = 0; i < arr.length; i++) {
      const v = Math.abs(arr[i]);
      if (Number.isFinite(v) && v > maxAbs) maxAbs = v;
    }
  }
  return Math.ceil(maxAbs * margin * 2) / 2;
}

export function linearTicks(min, max, count = 5, format = (v) => v.toFixed(1)) {
  const n = Math.max(2, count);
  const ticks = [];
  for (let i = 0; i < n; i++) {
    const frac = i / (n - 1);
    const val = min + (max - min) * frac;
    ticks.push({ frac, label: format(val) });
  }
  return ticks;
}

export function prepCanvas(canvas) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);
  return { ctx, w, h };
}

export function drawAxes(ctx, pad, w, h, xLabel, yLabel, xTicks, yTicks) {
  const pw = w - pad.left - pad.right;
  const ph = h - pad.top - pad.bottom;

  ctx.strokeStyle = "#e9ecef";
  ctx.lineWidth = 1;
  for (const yt of yTicks) {
    const py = pad.top + ph * (1 - yt.frac);
    ctx.beginPath();
    ctx.moveTo(pad.left, py);
    ctx.lineTo(pad.left + pw, py);
    ctx.stroke();
  }
  for (const xt of xTicks) {
    const px = pad.left + pw * xt.frac;
    ctx.beginPath();
    ctx.moveTo(px, pad.top);
    ctx.lineTo(px, pad.top + ph);
    ctx.stroke();
  }

  ctx.strokeStyle = "#868e96";
  ctx.lineWidth = 1.2;
  ctx.beginPath();
  ctx.moveTo(pad.left, pad.top);
  ctx.lineTo(pad.left, pad.top + ph);
  ctx.lineTo(pad.left + pw, pad.top + ph);
  ctx.stroke();

  ctx.fillStyle = "#495057";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  for (const yt of yTicks) {
    const py = pad.top + ph * (1 - yt.frac);
    ctx.fillText(yt.label, pad.left - 6, py);
  }
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  for (const xt of xTicks) {
    const px = pad.left + pw * xt.frac;
    ctx.fillText(xt.label, px, pad.top + ph + 6);
  }

  ctx.fillStyle = "#5c636a";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.fillText(xLabel, pad.left + pw / 2, h - 14);
  ctx.save();
  ctx.translate(13, pad.top + ph / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.fillText(yLabel, 0, 0);
  ctx.restore();
}

export function drawPolyline(ctx, pad, w, h, ys, yMin, yMax, stroke, lineWidth, dash = []) {
  const pw = w - pad.left - pad.right;
  const ph = h - pad.top - pad.bottom;
  const n = ys.length;
  if (n < 2) return;
  const span = Math.max(1e-9, yMax - yMin);
  ctx.save();
  ctx.strokeStyle = stroke;
  ctx.lineWidth = lineWidth;
  ctx.setLineDash(dash);
  ctx.beginPath();
  for (let i = 0; i < n; i++) {
    const x = pad.left + (pw * i) / (n - 1);
    const frac = (ys[i] - yMin) / span;
    const y = pad.top + ph * (1 - Math.max(0, Math.min(1, frac)));
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.stroke();
  ctx.restore();
}

export function drawSpectrum(canvas, freqs, seriesList, maxFreq, extraVertical = null) {
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 60, right: 24, top: 16, bottom: 38 };
  const pw = w - pad.left - pad.right;
  const ph = h - pad.top - pad.bottom;

  let yMax = 0.05;
  for (const s of seriesList) {
    for (let i = 0; i < freqs.length; i++) {
      if (freqs[i] <= maxFreq && s.values[i] > yMax) yMax = s.values[i];
    }
  }
  yMax *= 1.12;

  const xTicks = [];
  const step = maxFreq <= 100 ? 20 : 50;
  for (let f = 0; f <= maxFreq; f += step) {
    xTicks.push({ frac: f / maxFreq, label: `${f}` });
  }
  const yTicks = linearTicks(0, yMax, 5, (v) => v.toFixed(yMax >= 1 ? 2 : 3));

  drawAxes(ctx, pad, w, h, "Frequency (Hz)", "PSD (units² / Hz)", xTicks, yTicks);

  if (extraVertical && extraVertical.freq <= maxFreq) {
    const px = pad.left + pw * (extraVertical.freq / maxFreq);
    ctx.save();
    ctx.strokeStyle = extraVertical.color || "#868e96";
    ctx.setLineDash([4, 4]);
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(px, pad.top);
    ctx.lineTo(px, pad.top + ph);
    ctx.stroke();
    ctx.fillStyle = extraVertical.color || "#495057";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = px > pad.left + pw * 0.75 ? "right" : "left";
    ctx.fillText(extraVertical.label, px + (px > pad.left + pw * 0.75 ? -5 : 5), pad.top + 12);
    ctx.restore();
  }

  for (const s of seriesList) {
    ctx.save();
    ctx.strokeStyle = s.color;
    ctx.lineWidth = s.width || 2;
    ctx.setLineDash(s.dash || []);
    ctx.beginPath();
    let started = false;
    for (let i = 0; i < freqs.length; i++) {
      if (freqs[i] > maxFreq) break;
      const px = pad.left + pw * (freqs[i] / maxFreq);
      const py = pad.top + ph * (1 - Math.min(1, s.values[i] / yMax));
      if (!started) {
        ctx.moveTo(px, py);
        started = true;
      } else {
        ctx.lineTo(px, py);
      }
    }
    ctx.stroke();
    ctx.restore();
  }
}
