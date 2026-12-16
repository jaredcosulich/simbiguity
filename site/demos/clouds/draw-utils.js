export function setupCanvas(canvas) {
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(300, Math.round(rect.width || 500));
  const h = Math.max(240, Math.round(rect.height || 310));
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
    canvas.width = w * dpr;
    canvas.height = h * dpr;
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { ctx, w, h };
}

export function drawGridBox(ctx, pad, w, h, bg = "#fafaf8") {
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;
  ctx.fillStyle = bg;
  ctx.fillRect(pad.l, pad.t, pw, ph);
  ctx.strokeStyle = "#d4d1c7";
  ctx.lineWidth = 1;
  ctx.strokeRect(pad.l, pad.t, pw, ph);
  return { pw, ph };
}
