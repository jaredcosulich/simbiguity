// demo.js — thin boot entry point for the interactive 3D Dunes & Snow Drifts
// showcase. Delegates scene lifecycle and UI controls to `./controller.js`.

import { boot } from "../../js/boot.js";
import { loadAeolian } from "../../js/engines/aeolian.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createDunesController } from "./controller.js";
import {
  createBootTimer,
  dunesExecutorOptions,
  scheduleDeferredPrewarm,
} from "./startup.js";
import { stateFromHash } from "./state.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const timer = createBootTimer();
  timer.mark("dunes:boot-start");

  const canvas = document.getElementById("view");
  const fluxCanvas = document.getElementById("flux-plot");
  const initialState = stateFromHash(location.hash);

  timer.mark("dunes:bridge-start");
  const aeolianPromise = loadAeolian(
    new URL("../../pkg/simbiguity_aeolian_wasm.wasm", import.meta.url),
  ).then((api) => {
    timer.mark("dunes:bridge-end");
    timer.measure("dunes:bridge", "dunes:bridge-start", "dunes:bridge-end");
    return api;
  });

  timer.mark("dunes:executor-start");
  const execPromise = pickExecutor(canvas, dunesExecutorOptions(initialState)).then((ex) => {
    timer.mark("dunes:executor-end");
    timer.measure("dunes:executor", "dunes:executor-start", "dunes:executor-end");
    return ex;
  });

  const [aeolian, exec] = await Promise.all([aeolianPromise, execPromise]);
  if (exec.backend === "webgl2" && isSoftwareExecutor(exec)) {
    await new Promise((r) => setTimeout(r, 0));
  }

  let atlasStarted = false;
  const controller = createDunesController({
    canvas,
    fluxCanvas,
    aeolian,
    exec,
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
    controller.draw,
  );

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (controller.getSim() && (canvas.width !== w || canvas.height !== h)) controller.draw();
  }).observe(canvas);

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  await controller.bootInitial(timer);
  timer.mark("dunes:ready");
  timer.measure("dunes:boot-total", "dunes:boot-start", "dunes:ready");
  if (typeof globalThis.window === "object" && globalThis.window) {
    globalThis.window.__dunesBootTimings = timer.timings;
  }
}

boot(main);
