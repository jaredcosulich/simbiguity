// canvas-utils.js — HiDPI canvas sizing helper for the Tides demo views.

/**
 * Resizes a canvas backing buffer to match CSS layout pixels times DPR and
 * configures a CSS-pixel 2D drawing context.
 *
 * @param {HTMLCanvasElement} canvas
 * @param {number} fallbackWidth
 * @param {number} fallbackHeight
 */
export function prepareCanvas(canvas, fallbackWidth = 540, fallbackHeight = 290) {
  const rect = typeof canvas.getBoundingClientRect === "function"
    ? canvas.getBoundingClientRect()
    : { width: fallbackWidth, height: fallbackHeight };
  const w = Math.max(180, Math.round(rect.width || fallbackWidth));
  const h = Math.max(140, Math.round(rect.height || fallbackHeight));
  const dpr = Math.min(2, (typeof window !== "undefined" && window.devicePixelRatio) || 1);
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  if (ctx && typeof ctx.setTransform === "function") {
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }
  return { ctx, width: w, height: h };
}
