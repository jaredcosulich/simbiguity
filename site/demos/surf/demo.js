// demo.js — thin boot entry point for the interactive 3D Coastal Surf showcase.
// Delegates simulation lifecycle and UI bindings to `./controller.js`.

import { boot } from "../../js/boot.js";
import { loadSurf } from "../../js/engines/surf.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createSurfController } from "./controller.js";
import {
  createBootTimer,
  scheduleDeferredPrewarm,
  surfExecutorOptions,
} from "./startup.js";
import { stateFromHash } from "./state.js";

const DEG_TO_RAD = Math.PI / 180;
const CLICK_DRAG_THRESHOLD_PX = 5;

async function main() {
  const timer = createBootTimer();
  timer.mark("surf:boot-start");

  const canvas = document.getElementById("view");
  const initialState = stateFromHash(location.hash);

  timer.mark("surf:bridge-start");
  const surfPromise = loadSurf(
    new URL("../../pkg/simbiguity_surf_wasm.wasm", import.meta.url),
  ).then((api) => {
    timer.mark("surf:bridge-end");
    timer.measure("surf:bridge", "surf:bridge-start", "surf:bridge-end");
    return api;
  });

  timer.mark("surf:executor-start");
  const execPromise = pickExecutor(canvas, surfExecutorOptions(initialState)).then((ex) => {
    timer.mark("surf:executor-end");
    timer.measure("surf:executor", "surf:executor-start", "surf:executor-end");
    return ex;
  });

  const [surf, exec] = await Promise.all([surfPromise, execPromise]);
  if (exec.backend === "webgl2" && isSoftwareExecutor(exec)) {
    await new Promise((r) => setTimeout(r, 0));
  }

  let deferredStarted = false;
  const controller = createSurfController({
    canvas,
    surf,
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

  await controller.bootInitial(timer);
  timer.mark("surf:ready");
  timer.measure("surf:boot-total", "surf:boot-start", "surf:ready");
  if (typeof globalThis.window === "object" && globalThis.window) {
    globalThis.window.__surfBootTimings = timer.timings;
  }
}

boot(main);
