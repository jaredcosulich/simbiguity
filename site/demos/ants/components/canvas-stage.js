// Canvas DPR sizing, 2D rendering wrapper, and pointer-to-world interaction stage.

import { renderStigmergyCanvas } from "../render.js";

function resizeCanvas(canvas) {
  const dpr = Math.min(globalThis.window?.devicePixelRatio || 1, 2);
  const w = Math.max(480, Math.round((canvas.clientWidth || 720) * dpr));
  const h = Math.max(320, Math.round((canvas.clientHeight || 480) * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
}

export class CanvasStage {
  /**
   * @param {HTMLCanvasElement} canvas
   * @param {(coords: { x: number, z: number, isDrag: boolean }) => void} onAction
   */
  constructor(canvas, onAction) {
    this.canvas = canvas;
    this.width = 96;
    this.height = 64;
    this.pointerDown = false;

    const dispatch = (ev, isDrag) => {
      const rect = this.canvas.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      const x = ((ev.clientX - rect.left) / rect.width) * this.width;
      const z = ((ev.clientY - rect.top) / rect.height) * this.height;
      onAction({ x, z, isDrag });
    };

    this.canvas.addEventListener("pointerdown", (ev) => {
      this.pointerDown = true;
      this.canvas.setPointerCapture?.(ev.pointerId);
      dispatch(ev, false);
    });
    this.canvas.addEventListener("pointermove", (ev) => {
      if (this.pointerDown) dispatch(ev, true);
    });
    this.canvas.addEventListener("pointerup", () => {
      this.pointerDown = false;
    });
  }

  /** Resizes the backing canvas for DPR and draws the current snapshot. */
  render(snapshot, scene) {
    if (!snapshot) return;
    this.width = snapshot.width || 96;
    this.height = snapshot.height || 64;
    resizeCanvas(this.canvas);
    renderStigmergyCanvas(this.canvas, snapshot, scene);
  }
}
