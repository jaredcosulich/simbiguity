// demo.js — thin boot entry for the interactive 3D moisture showcase.
// Loads simbiguity_moisture_wasm.wasm and the GPU executor in parallel, then
// delegates scene lifecycle, uploads, controls, and frame stepping to controller.js.

import { boot } from "../../js/boot.js";
import { loadMoisture } from "../../js/engines/moisture.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { createMoistureController } from "./controller.js";
import {
  createBootTimer,
  moistureExecutorOptions,
  scheduleDeferredPrewarm,
} from "./startup.js";

async function main() {
  const timer = createBootTimer();
  timer.mark("moisture:boot-start");
  const canvas = document.getElementById("view");

  timer.mark("moisture:wasm-start");
  const moisturePromise = loadMoisture(
    new URL("../../pkg/simbiguity_moisture_wasm.wasm", import.meta.url),
  ).then((api) => {
    timer.mark("moisture:wasm-end");
    timer.measure("moisture:wasm", "moisture:wasm-start", "moisture:wasm-end");
    return api;
  });

  timer.mark("moisture:executor-start");
  const execPromise = pickExecutor(canvas, moistureExecutorOptions()).then((ex) => {
    timer.mark("moisture:executor-end");
    timer.measure("moisture:executor", "moisture:executor-start", "moisture:executor-end");
    return ex;
  });

  const [moisture, exec] = await Promise.all([moisturePromise, execPromise]);
  const pacer = new FramePacer();
  const controller = createMoistureController({ moisture, exec, canvas, pacer });

  new ResizeObserver(() => controller.markDirty()).observe(canvas);
  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  await controller.bootInitial(timer);
  void scheduleDeferredPrewarm(exec);

  startFrameLoop((dt, scale, timing) => controller.stepFrame(dt, scale, timing), pacer);
}

boot(main);
