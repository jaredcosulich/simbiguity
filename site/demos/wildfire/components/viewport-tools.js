// 3D viewport pointer interaction component: coordinates orbit/zoom camera
// gestures with terrain ray-pick painting tools (ignite, firebreak, water).

import { orbitDelta, zoomFactor } from "../../../js/orbit-input.js";

const DEG_TO_RAD = Math.PI / 180;

export class ViewportTools {
  /**
   * @param {HTMLCanvasElement} canvas
   * @param {{
   *   getTool: () => string,
   *   pick: (sx: number, sy: number, w: number, h: number) => { xM: number, zM: number } | null,
   *   onOrbit: (dYawRad: number, dPitchRad: number) => void,
   *   onZoom: (factor: number) => void,
   *   onApply: (tool: string, world: { xM: number, zM: number }, prev: { xM: number, zM: number }) => void,
   * }} handlers
   */
  constructor(canvas, { getTool, pick, onOrbit, onZoom, onApply }) {
    this.canvas = canvas;
    this.orbitDrag = null;
    this.toolDrag = null;
    if (!canvas) return;

    const pickEvent = (ev) =>
      pick(ev.offsetX, ev.offsetY, canvas.clientWidth || canvas.width || 640, canvas.clientHeight || canvas.height || 480);

    canvas.addEventListener("pointerdown", (ev) => {
      canvas.setPointerCapture?.(ev.pointerId);
      const tool = getTool();
      const isOrbitGesture = tool === "orbit" || ev.button !== 0;
      if (isOrbitGesture) {
        this.orbitDrag = { x: ev.clientX, y: ev.clientY };
        return;
      }
      const hit = pickEvent(ev);
      if (!hit) return;
      this.toolDrag = hit;
      onApply(tool, hit, hit);
    });

    canvas.addEventListener("pointermove", (ev) => {
      if (this.orbitDrag) {
        const [dYawDeg, dPitchDeg] = orbitDelta(
          ev.clientX - this.orbitDrag.x,
          ev.clientY - this.orbitDrag.y,
        );
        this.orbitDrag = { x: ev.clientX, y: ev.clientY };
        onOrbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD);
        return;
      }
      if (!this.toolDrag) return;
      const tool = getTool();
      if (tool !== "firebreak" && tool !== "water") return;
      const hit = pickEvent(ev);
      if (!hit) return;
      onApply(tool, hit, this.toolDrag);
      this.toolDrag = hit;
    });

    const clearDrag = () => {
      this.orbitDrag = null;
      this.toolDrag = null;
    };
    canvas.addEventListener("pointerup", clearDrag);
    canvas.addEventListener("pointercancel", clearDrag);

    canvas.addEventListener(
      "wheel",
      (ev) => {
        ev.preventDefault?.();
        onZoom(zoomFactor(ev.deltaY));
      },
      { passive: false },
    );
  }
}
