// demo.js — thin boot entry point for the interactive 3D Evolution & Peppered
// Moth woodland showcase. Delegates scene lifecycle and controls to `./controller.js`.

import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { loadEvolution } from "../../js/engines/evolution.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createEvolutionController } from "./controller.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const canvas = document.getElementById("view");
  const chartCanvas = document.getElementById("allele-plot");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const evolution = await loadEvolution(
    new URL("../../pkg/simbiguity_evolution_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  await new Promise((r) => setTimeout(r, 0));

  const controller = createEvolutionController({ canvas, chartCanvas, evolution, exec });

  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) =>
        controller.getSim()?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => controller.getSim()?.zoom(factor),
    }),
    controller.draw,
  );

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (controller.getSim() && (canvas.width !== w || canvas.height !== h)) controller.draw();
  }).observe(canvas);

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  controller.rebuild();
  markReadyAfterFirstFrame();
}

boot(main);
