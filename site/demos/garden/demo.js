// demo.js — thin orchestration for the Botanical Garden demo.
// Loads simbiguity_plants_wasm.wasm, wires WebGL2Executor, cut-away soil panel,
// simbiguity-plot leaf spectrum chart, orbit camera, and interactive controls.

import { boot } from "../../js/boot.js";
import { makeChart } from "../../js/chart-canvas.js";
import { loadPlants } from "../../js/engines/plants.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { pickExecutor, prewarmProgram } from "../../js/renderer-select.js";
import { bindControls, syncControls } from "./controls.js";
import { createGardenHandlers } from "./handlers.js";
import { createGardenRenderer } from "./renderer.js";
import { bindSoilWatering } from "./soil-panel.js";
import { hashFromState, isFallScene, stateFromHash } from "./state.js";
import { createWindLoop } from "./wind-loop.js";

async function main() {
  const canvas = document.getElementById("view");
  const soilCanvas = document.getElementById("soil-view");
  const plants = await loadPlants(
    new URL("../../pkg/simbiguity_plants_wasm.wasm", import.meta.url),
  );
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });
  await new Promise((r) => setTimeout(r, 0));
  prewarmProgram(exec, 22);
  await new Promise((r) => setTimeout(r, 0));
  prewarmProgram(exec, 24);
  await new Promise((r) => setTimeout(r, 0));
  const chart = await makeChart("spectrum-plot", null, { usePickExecutor: true });
  await new Promise((r) => setTimeout(r, 0));

  let state = stateFromHash(location.hash);
  let sim = null;
  let stopGrow = () => {};
  let renderer = null;

  const windLoop = createWindLoop({
    isActive: () => Boolean(
      sim && state.scene !== "cut-trunk" && !state.still && (state.wind > 0.05 || isFallScene(state.scene)),
    ),
    onTick: (dt) => {
      if (isFallScene(state.scene)) sim.stepFall(dt);
      else sim.stepWind(dt);
      renderer.drawFrameOnly();
    },
  });

  const sync = (growing) => syncControls(document, state, growing);
  renderer = createGardenRenderer({
    doc: document,
    canvas,
    soilCanvas,
    exec,
    chart,
    plants,
    windLoop,
    getState: () => state,
    getSim: () => sim,
    setSim: (next) => { sim = next; },
    sync,
    stopGrow: () => stopGrow(),
  });

  const controller = createGardenHandlers({
    getState: () => state,
    setState: (next) => { state = next; },
    getSim: () => sim,
    rebuild: () => renderer.rebuild(),
    draw: () => renderer.draw(),
    drawProbe: () => renderer.drawProbe(),
    updateHash: () => history.replaceState(null, "", hashFromState(state)),
    sync,
  });
  stopGrow = controller.stopGrow;
  bindControls(document, controller.handlers);
  bindSoilWatering(soilCanvas, (x, d, amt) => controller.handlers.onWaterSoil(x, d, amt));

  const RAD = Math.PI / 180;
  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) => sim?.orbit(dYawDeg * RAD, dPitchDeg * RAD),
      zoom: (factor) => sim?.zoom(factor),
    }),
    () => renderer.draw(),
  );

  new ResizeObserver(() => renderer.onResize()).observe(canvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    renderer.rebuild();
  });

  await renderer.rebuild();
}

boot(main);
