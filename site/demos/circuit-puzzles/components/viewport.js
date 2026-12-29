/**
 * Syncs `canvas` backing-store dimensions to its CSS size scaled by `dpr`,
 * returning `[width, height]`.
 */
export function syncCanvasSize(canvas, dpr = window.devicePixelRatio || 1) {
  const w = Math.floor(canvas.clientWidth * dpr);
  const h = Math.floor(canvas.clientHeight * dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}

/**
 * Renders one frame of `view` onto `canvas` through `exec`.
 */
export function drawView(view, canvas, exec) {
  if (!view) return;
  const [wid, hgt] = syncCanvasSize(canvas);
  exec.execute(view.frame(wid, hgt));
}
