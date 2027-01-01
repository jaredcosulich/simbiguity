// demo.js — thin boot entry point for the interactive 3D Polar Aurora showcase.
// Delegates scene lifecycle and UI controls to `./controller.js`.

import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { loadAurora } from "../../js/engines/aurora.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createAuroraController } from "./controller.js";
import { auroraExecutorOptions, scheduleDeferredPrewarm } from "./startup.js";
import { stateFromHash } from "./state.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const canvas = document.getElementById("view");
  const chartCanvas = document.getElementById("profile-plot");
  const initialState = stateFromHash(location.hash);

  const [aurora, exec] = await Promise.all([
    loadAurora(new URL("../../pkg/simbiguity_aurora_wasm.wasm", import.meta.url)),
    pickExecutor(canvas, auroraExecutorOptions(initialState)),
  ]);
  if (exec.backend === "webgl2" && isSoftwareExecutor(exec)) {
    await new Promise((r) => setTimeout(r, 0));
  }

  let deferredStarted = false;
  const controller = createAuroraController({
    canvas,
    chartCanvas,
    aurora,
    exec,
    onSceneReady: () => {
      if (deferredStarted) return;
      deferredStarted = true;
      void scheduleDeferredPrewarm(exec, initialState);
    },
  });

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

  await controller.bootInitial();
  markReadyAfterFirstFrame();
}

boot(main);
