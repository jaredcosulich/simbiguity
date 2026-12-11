// Pure canvas sizing and colour-mapping utilities for the turbid media demo.

export function fitCanvas(canvas) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(260, Math.round(canvas.clientWidth || 520));
  const h = Math.max(150, Math.round(canvas.clientHeight || 240));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { ctx, w, h };
}

export function heatColor(t) {
  const c = Math.max(0, Math.min(1, t));
  const r = Math.round(255 * Math.min(1, c * 2.1));
  const g = Math.round(220 * Math.pow(c, 1.35));
  const b = Math.round(90 * Math.pow(c, 2.4));
  const a = 0.08 + 0.82 * Math.pow(c, 0.72);
  return `rgba(${r},${g},${b},${a.toFixed(3)})`;
}

export function toneMapChannel(value, peak, gamma = 0.34) {
  if (!Number.isFinite(value) || !Number.isFinite(peak) || peak <= 0) return 0;
  return Math.min(255, Math.round(255 * Math.pow(Math.max(0, value / peak), gamma)));
}

export function candleGlowBytes([gR, gG, gB]) {
  const norm = Math.max(gR, 1e-6);
  const dispR = Math.min(255, Math.round(255 * Math.pow(Math.min(1, Math.max(0, gR) * 12), 0.45)));
  const dispG = Math.min(255, Math.round(dispR * Math.pow(Math.max(0, gG) / norm, 0.65)));
  const dispB = Math.min(255, Math.round(dispR * Math.pow(Math.max(0, gB) / norm, 0.65)));
  return [dispR, dispG, dispB];
}
