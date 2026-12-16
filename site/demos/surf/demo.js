// demo.js — thin boot entry point for the interactive 3D Coastal Surf showcase.
// Delegates simulation lifecycle and UI bindings to `./controller.js`.

import { boot } from "../../js/boot.js";
import { loadSurf } from "../../js/engines/surf.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createSurfController } from "./controller.js";

const DEG_TO_RAD = Math.PI / 180;
const CLICK_DRAG_THRESHOLD_PX = 5;

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const surf = await loadSurf(
    new URL("../../pkg/simbiguity_surf_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  await new Promise((r) => setTimeout(r, 0));

  const controller = createSurfController({ canvas, surf, exec });

  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) =>
        controller.getSim()?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => controller.getSim()?.zoom(factor),
    }),
    controller.draw,
  );

  // Distinguish a crisp click (drop fluorescent dye via 3D ray-pick) from a drag-orbit.
  let downPos = null;
  canvas.addEventListener("pointerdown", (e) => {
    downPos = { x: e.clientX, y: e.clientY };
  });
  canvas.addEventListener("pointerup", (e) => {
    if (!downPos) return;
    const dist = Math.hypot(e.clientX - downPos.x, e.clientY - downPos.y);
    downPos = null;
    if (dist <= CLICK_DRAG_THRESHOLD_PX) {
      controller.dropDyeAtClientPoint(e.clientX, e.clientY);
    }
  });

  new ResizeObserver(() => {
    const [w, h] = canvasSize(
      canvas.clientWidth,
      canvas.clientHeight,
      Math.min(window.devicePixelRatio || 1, 1.5),
    );
    if (controller.getSim() && (canvas.width !== w || canvas.height !== h)) controller.draw();
  }).observe(canvas);

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  controller.rebuild();
}

boot(main);
