// demo.js — thin boot entry for the interactive 3D Wind Field showcase.

import { boot } from "../../js/boot.js";
import { loadWind } from "../../js/engines/wind.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createWindController } from "./controller.js";
import {
  createBootTimer,
  scheduleDeferredPrewarm,
  windExecutorOptions,
} from "./startup.js";
import { stateFromHash } from "./state.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const timer = createBootTimer();
  timer.mark("wind:boot-start");

  const canvas = document.getElementById("view");
  const profileCanvas = document.getElementById("profile-plot");
  const initialState = stateFromHash(location.hash);

  timer.mark("wind:bridge-start");
  const windPromise = loadWind(
    new URL("../../pkg/simbiguity_wind_wasm.wasm", import.meta.url),
  ).then((api) => {
    timer.mark("wind:bridge-end");
    timer.measure("wind:bridge", "wind:bridge-start", "wind:bridge-end");
    return api;
  });

  timer.mark("wind:executor-start");
  const execPromise = pickExecutor(canvas, windExecutorOptions(initialState)).then((ex) => {
    timer.mark("wind:executor-end");
    timer.measure("wind:executor", "wind:executor-start", "wind:executor-end");
    return ex;
  });

  const [wind, exec] = await Promise.all([windPromise, execPromise]);
  // Yield once only on software WebGL2 renderers so shader linking and initial
  // draw do not stack into one long main-thread task.
  if (exec.backend === "webgl2" && isSoftwareExecutor(exec)) {
    await new Promise((r) => setTimeout(r, 0));
  }

  let atlasStarted = false;
  const controller = createWindController({
    wind,
    exec,
    canvas,
    profileCanvas,
    onSceneReady: () => {
      if (atlasStarted) return;
      atlasStarted = true;
      void scheduleDeferredPrewarm(exec, initialState);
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

  await controller.bootInitial(timer);
  timer.mark("wind:ready");
  timer.measure("wind:boot-total", "wind:boot-start", "wind:ready");
  if (typeof globalThis.window === "object" && globalThis.window) {
    globalThis.window.__windBootTimings = timer.timings;
  }
}

boot(main);
