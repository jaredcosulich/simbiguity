// 3D WebGL2 viewport component for the Earthquakes showcase:
// owns GPU mesh/texture upload, DPR sizing, paced command execution, orbit/zoom,
// and short-click terrain picking routed back to the active scene.

import { bindOrbitZoom } from "../../../js/orbit-input.js";
import { canvasSize } from "../../circuit-3d/pointer.js";

const DEG_TO_RAD = Math.PI / 180;

export class Viewport3d {
  constructor(canvas, exec, engine, { onPick, onOrbitRedraw }) {
    this.canvas = canvas;
    this.exec = exec;
    this.engine = engine;
    this.onPick = onPick;
    this.onOrbitRedraw = onOrbitRedraw;
    this.uploadedMeshVer = -1;
    this.uploadedTexVer = -1;
    this.drawInFlight = false;

    this._bindInteractions();
  }

  resetVersions() {
    this.uploadedMeshVer = -1;
    this.uploadedTexVer = -1;
  }

  syncGpuResources() {
    if (!this.exec) return;
    const mv = this.engine.meshVersion();
    if (mv !== this.uploadedMeshVer) {
      for (const m of this.engine.meshes()) {
        if (m.vertices.length > 0 && m.indices.length > 0) {
          this.exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
        }
      }
      this.uploadedMeshVer = mv;
    }
    const tv = this.engine.textureVersion();
    if (tv !== this.uploadedTexVer) {
      for (const t of this.engine.textures()) {
        this.exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      }
      this.uploadedTexVer = tv;
    }
  }

  async renderFrame() {
    if (!this.exec || this.drawInFlight) return;
    this.drawInFlight = true;
    try {
      const dpr = Math.min(globalThis.window?.devicePixelRatio || 1, 1.5);
      const [w, h] = canvasSize(this.canvas.clientWidth, this.canvas.clientHeight, dpr);
      if (this.canvas.width !== w || this.canvas.height !== h) {
        this.canvas.width = w;
        this.canvas.height = h;
      }
      const cmds = this.engine.frame(w, h);
      this.syncGpuResources();
      await new Promise((r) => setTimeout(r, 0));
      await this.exec.executePaced(cmds);
    } finally {
      this.drawInFlight = false;
    }
  }

  _bindInteractions() {
    let downPos = null;
    this.canvas.addEventListener("pointerdown", (e) => {
      downPos = { x: e.clientX, y: e.clientY };
    });
    this.canvas.addEventListener("pointerup", (e) => {
      if (!downPos) return;
      const dist = Math.hypot(e.clientX - downPos.x, e.clientY - downPos.y);
      downPos = null;
      if (dist > 6) return;
      const rect = this.canvas.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      const ndcX = ((e.clientX - rect.left) / rect.width) * 2 - 1;
      const ndcY = 1 - ((e.clientY - rect.top) / rect.height) * 2;
      const hit = this.engine.pick(ndcX, ndcY);
      if (hit) this.onPick?.(hit);
    });

    bindOrbitZoom(
      this.canvas,
      () => ({
        orbit: (dYawDeg, dPitchDeg) =>
          this.engine.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
        zoom: (factor) => this.engine.zoom(factor),
      }),
      () => this.onOrbitRedraw?.(),
    );

    if (typeof globalThis.ResizeObserver === "function") {
      new globalThis.ResizeObserver(() => {
        const dpr = Math.min(globalThis.window?.devicePixelRatio || 1, 1.5);
        const [w, h] = canvasSize(this.canvas.clientWidth, this.canvas.clientHeight, dpr);
        if (this.canvas.width !== w || this.canvas.height !== h) {
          this.onOrbitRedraw?.();
        }
      }).observe(this.canvas);
    }
  }
}
