// Pointer interaction controller mapping canvas clicks/drags to wildfire tools.

/** Converts a pointer event on `canvas` into world-space metres `(xM, zM)`. */
export function canvasEventToWorld(canvas, snapshot, ev) {
  if (!canvas || !snapshot) return null;
  const rect = canvas.getBoundingClientRect();
  const u = (ev.clientX - rect.left) / Math.max(1, rect.width);
  const v = (ev.clientY - rect.top) / Math.max(1, rect.height);
  if (u < 0 || u > 1 || v < 0 || v > 1) return null;
  return {
    xM: u * snapshot.width * snapshot.cellSize,
    zM: v * snapshot.height * snapshot.cellSize,
  };
}

export class CanvasTools {
  /**
   * @param {HTMLCanvasElement} canvas
   * @param {{
   *   getSnapshot: () => object | null,
   *   getTool: () => string,
   *   onApply: (tool: string, world: { xM: number, zM: number }, prevWorld: { xM: number, zM: number }) => void,
   * }} options
   */
  constructor(canvas, { getSnapshot, getTool, onApply }) {
    this.canvas = canvas;
    this.dragPrevWorld = null;
    if (!canvas) return;

    canvas.addEventListener("pointerdown", (ev) => {
      canvas.setPointerCapture?.(ev.pointerId);
      const w = canvasEventToWorld(canvas, getSnapshot(), ev);
      this.dragPrevWorld = w;
      if (w) onApply(getTool(), w, w);
    });

    canvas.addEventListener("pointermove", (ev) => {
      if (!this.dragPrevWorld) return;
      const w = canvasEventToWorld(canvas, getSnapshot(), ev);
      if (!w) return;
      const tool = getTool();
      if (tool === "firebreak" || tool === "water") {
        onApply(tool, w, this.dragPrevWorld);
      }
      this.dragPrevWorld = w;
    });

    const clearDrag = () => {
      this.dragPrevWorld = null;
    };
    canvas.addEventListener("pointerup", clearDrag);
    canvas.addEventListener("pointercancel", clearDrag);
  }
}
