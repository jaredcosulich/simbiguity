// Keeps the canvas's backing store matched to its on-screen size.

import { canvasSize } from "../circuit-3d/pointer.js";

/**
 * Resizes `canvas`'s backing store to its CSS size times the device pixel
 * ratio, only when that changed (resizing clears the canvas), and returns
 * the size to draw at.
 * @param {{ clientWidth: number, clientHeight: number, width: number, height: number }} canvas
 * @param {number} dpr the device pixel ratio
 * @returns {[number, number]}
 */
export function fitCanvas(canvas, dpr) {
  const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}
