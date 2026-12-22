// demo.js — thin boot entry for the interactive 3D Wind Field showcase.

import { boot } from "../../js/boot.js";
import { loadWind } from "../../js/engines/wind.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createWindController } from "./controller.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const canvas = document.getElementById("view");
  const profileCanvas = document.getElementById("profile-plot");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const wind = await loadWind(
    new URL("../../pkg/simbiguity_wind_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  // Yield once after WebGL2 shader compilation so software renderers never
  // stack linking and initial draw into one long main-thread task.
  await new Promise((r) => setTimeout(r, 0));

  let atlasStarted = false;
  const controller = createWindController({
    wind,
    exec,
    canvas,
    profileCanvas,
    onSceneReady: () => {
      if (atlasStarted) return;
      atlasStarted = true;
      void streamTerrainScannedAtlas(exec, {
        albedoId: 0,
        surfaceId: 1,
        detailId: 2,
        onUpgrade: () => controller.draw(),
      });
    },
  });

  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) =>
        controller.getSim()?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => controller.getSim()?.zoom(factor),
    }),
    () => controller.draw(),
  );

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (controller.getSim() && (canvas.width !== w || canvas.height !== h)) controller.draw();
  }).observe(canvas);

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  controller.rebuild();
}

boot(main);
