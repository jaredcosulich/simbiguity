// demo.js — thin boot entry point for the interactive 3D Soap Films & Bubbles studio.

import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { loadFilms } from "../../js/engines/films.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createFilmsController } from "./controller.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const films = await loadFilms(
    new URL("../../pkg/simbiguity_films_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  await new Promise((r) => setTimeout(r, 0));

  const controller = createFilmsController({ canvas, films, exec });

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
    const [w, h] = canvasSize(
      canvas.clientWidth,
      canvas.clientHeight,
      Math.min(window.devicePixelRatio || 1, 1.5),
    );
    if (controller.getSim() && (canvas.width !== w || canvas.height !== h)) {
      controller.draw();
    }
  }).observe(canvas);

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  controller.rebuild();
  markReadyAfterFirstFrame();
}

boot(main);
