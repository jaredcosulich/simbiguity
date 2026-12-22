// demo.js — thin boot entry point for the interactive 3D Alpine Avalanche showcase.
// Delegates scene lifecycle, 3D ray-pick clicks, and UI controls to `./controller.js`.

import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { loadAvalanche } from "../../js/engines/avalanche.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createAvalancheController } from "./controller.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const canvas = document.getElementById("view");
  const chartCanvas = document.getElementById("profile-plot");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const avalanche = await loadAvalanche(
    new URL("../../pkg/simbiguity_avalanche_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  await new Promise((r) => setTimeout(r, 0));

  const controller = createAvalancheController({ canvas, chartCanvas, avalanche, exec });

  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) =>
        controller.getSim()?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => controller.getSim()?.zoom(factor),
    }),
    controller.draw,
  );

  // Distinguish short clicks (3D ray-pick trigger/berm) from orbit drags.
  let downPos = null;
  canvas.addEventListener("pointerdown", (e) => {
    downPos = { x: e.clientX, y: e.clientY };
  });
  canvas.addEventListener("pointerup", (e) => {
    if (!downPos) return;
    const dist = Math.hypot(e.clientX - downPos.x, e.clientY - downPos.y);
    downPos = null;
    if (dist < 6) {
      controller.handleCanvasClick(e.clientX, e.clientY);
    }
  });

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (controller.getSim() && (canvas.width !== w || canvas.height !== h)) controller.draw();
  }).observe(canvas);

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  controller.rebuild();
  markReadyAfterFirstFrame();
  void streamTerrainScannedAtlas(exec, {
    albedoId: 0,
    surfaceId: 1,
    detailId: 2,
    onUpgrade: () => controller.draw(),
  });
}

boot(main);
