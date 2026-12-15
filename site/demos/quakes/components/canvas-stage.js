// Canvas 2D stage and pointer interaction router for the Earthquakes demo.

import { kmToMapPx, mapPxToKm, ofcLayout, renderQuakes, triangulateLayout } from "../render.js";

export class CanvasStage {
  /**
   * @param {HTMLCanvasElement} canvas
   * @param {{
   *   getScene: () => string,
   *   getSnapshot: () => any,
   *   onDragDriver: (dxPx: number) => void,
   *   onInjectOfc: (gx: number, gy: number) => void,
   *   onTriggerEpicentre: (xKm: number, yKm: number) => void,
   *   onMoveStation: (index: number, xKm: number, yKm: number) => void,
   * }} handlers
   */
  constructor(canvas, handlers) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.dragState = null;

    const coords = (evt) => {
      const rect = this.canvas.getBoundingClientRect();
      return {
        x: ((evt.clientX - rect.left) / rect.width) * this.canvas.width,
        y: ((evt.clientY - rect.top) / rect.height) * this.canvas.height,
      };
    };

    this.canvas.addEventListener("pointerdown", (evt) => {
      const snap = handlers.getSnapshot();
      const scene = handlers.getScene();
      if (!snap) return;
      const pt = coords(evt);

      if (scene === "block") {
        this.canvas.setPointerCapture?.(evt.pointerId);
        this.dragState = { kind: "driver", lastX: pt.x };
      } else if (scene === "ofc") {
        const layout = ofcLayout(this.canvas.width, this.canvas.height);
        if (
          pt.x >= layout.gridX &&
          pt.x <= layout.gridX + layout.gridSize &&
          pt.y >= layout.gridY &&
          pt.y <= layout.gridY + layout.gridSize
        ) {
          const gx = Math.floor(((pt.x - layout.gridX) / layout.gridSize) * snap.gridWidth);
          const gy = Math.floor(((pt.y - layout.gridY) / layout.gridSize) * snap.gridHeight);
          handlers.onInjectOfc(gx, gy);
        }
      } else if (scene === "triangulate") {
        const layout = triangulateLayout(this.canvas.width, this.canvas.height);
        for (let i = 0; i < snap.stationsCount; i++) {
          const sp = kmToMapPx(snap.stations[i * 10], snap.stations[i * 10 + 1], layout);
          if (Math.hypot(pt.x - sp.px, pt.y - sp.py) < 18) {
            this.canvas.setPointerCapture?.(evt.pointerId);
            this.dragState = { kind: "station", index: i };
            return;
          }
        }
        const km = mapPxToKm(pt.x, pt.y, layout);
        if (km) handlers.onTriggerEpicentre(km.xKm, km.yKm);
      }
    });

    this.canvas.addEventListener("pointermove", (evt) => {
      if (!this.dragState) return;
      const pt = coords(evt);
      if (this.dragState.kind === "driver") {
        const dx = pt.x - this.dragState.lastX;
        this.dragState.lastX = pt.x;
        handlers.onDragDriver(dx);
      } else if (this.dragState.kind === "station") {
        const layout = triangulateLayout(this.canvas.width, this.canvas.height);
        const km = mapPxToKm(pt.x, pt.y, layout);
        if (km) handlers.onMoveStation(this.dragState.index, km.xKm, km.yKm);
      }
    });

    this.canvas.addEventListener("pointerup", () => {
      this.dragState = null;
    });
  }

  /** Renders the latest simulation snapshot onto the stage canvas. */
  render(snap) {
    renderQuakes(this.ctx, this.canvas.width, this.canvas.height, snap);
  }
}
