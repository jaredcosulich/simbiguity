// DPR-aware canvas setup and V1 cortical-sheet coordinate transforms.

export const CORTEX_BOUNDS = Object.freeze({ uMin: -4, uMax: 64, vMin: -39, vMax: 34 });

/** Configures canvas backing resolution for devicePixelRatio and clears it. */
export function setupCanvas(canvas) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(100, Math.round(rect.width));
  const h = Math.max(100, Math.round(rect.height));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { ctx, w, h };
}

/** Computes isotropic scale and plot-box offsets for the flattened V1 cortical sheet. */
export function cortexMetrics(w, h) {
  const pad = { l: 38, r: 16, t: 14, b: 28 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;
  const spanU = CORTEX_BOUNDS.uMax - CORTEX_BOUNDS.uMin;
  const spanV = CORTEX_BOUNDS.vMax - CORTEX_BOUNDS.vMin;
  const scale = Math.min(pw / spanU, ph / spanV);
  const ox = pad.l + 0.5 * (pw - spanU * scale);
  const oy = pad.t + 0.5 * (ph - spanV * scale);
  return { scale, ox, oy, pad, pw, ph };
}

/** Maps flattened V1 coordinates (u, v) in mm to canvas pixel coordinates (x, y). */
export function cortexToCanvas(u, v, w, h) {
  const m = cortexMetrics(w, h);
  const x = m.ox + (u - CORTEX_BOUNDS.uMin) * m.scale;
  const y = m.oy + (CORTEX_BOUNDS.vMax - v) * m.scale;
  return { x, y, scale: m.scale, pad: m.pad, pw: m.pw, ph: m.ph };
}

/** Inverts canvas pixel coordinates (px, py) back to V1 coordinates (u, v) in mm. */
export function canvasToCortex(px, py, w, h) {
  const m = cortexMetrics(w, h);
  const u = CORTEX_BOUNDS.uMin + (px - m.ox) / m.scale;
  const v = CORTEX_BOUNDS.vMax - (py - m.oy) / m.scale;
  return { u, v };
}
