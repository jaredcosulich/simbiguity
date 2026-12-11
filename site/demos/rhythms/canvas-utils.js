// Shared HiDPI 2D canvas setup helper for the Rhythms demo.

/**
 * Resizes a 2D canvas for device pixel ratio (capped at 2×) and returns its
 * scaled drawing context alongside logical CSS pixel dimensions.
 */
export function setupCanvas(canvas) {
  const dpr = Math.min((typeof window !== "undefined" && window.devicePixelRatio) || 1, 2);
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(240, Math.round(rect.width || canvas.clientWidth || 520));
  const h = Math.max(180, Math.round(rect.height || canvas.clientHeight || 280));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { ctx, w, h };
}
