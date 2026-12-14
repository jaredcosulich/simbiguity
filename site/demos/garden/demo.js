// demo.js — thin orchestration for the Botanical Garden demo.
// Loads simbiguity_plants_wasm.wasm, renders 3D space-colonisation trees and
// instanced translucent leaves via WebGL2Executor, plots live 380–780 nm leaf
// reflectance/transmittance via simbiguity-plot, and binds interactive controls.

import { boot } from "../../js/boot.js";
import { makeChart } from "../../js/chart-canvas.js";
import { loadPlants } from "../../js/engines/plants.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { bindControls, syncControls } from "./controls.js";
import { createGardenHandlers } from "./handlers.js";
import { createGardenRenderer } from "./render.js";
import { hashFromState, isFallScene, stateFromHash } from "./state.js";
import { createWindLoop } from "./wind-loop.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const plants = await loadPlants(
    new URL("../../pkg/simbiguity_plants_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  await new Promise((r) => setTimeout(r, 0));
  exec.getProgram(22);
  await new Promise((r) => setTimeout(r, 0));
  exec.getProgram(24);
  await new Promise((r) => setTimeout(r, 0));
  const chart = await makeChart("spectrum-plot");
  await new Promise((r) => setTimeout(r, 0));

  let state = stateFromHash(location.hash);
  let sim = null;
  let stopGrow = () => {};
  let renderer = null;

  const windLoop = createWindLoop({
    isActive: () => Boolean(sim && !state.still && (state.wind > 0.05 || isFallScene(state.scene))),
    onTick: (dt) => {
      if (isFallScene(state.scene)) sim.stepFall(dt);
      else sim.stepWind(dt);
      renderer?.drawFrameOnly();
    },
  });

  const sync = (growing) => syncControls(document, state, growing);
  renderer = createGardenRenderer({
    canvas,
    exec,
    chart,
    doc: document,
    plants,
    getState: () => state,
    getSim: () => sim,
    setSim: (next) => { sim = next; },
    windLoop,
    sync,
    getStopGrow: () => stopGrow,
  });

  const controller = createGardenHandlers({
    getState: () => state,
    setState: (next) => { state = next; },
    getSim: () => sim,
    rebuild: renderer.rebuild,
    draw: renderer.draw,
    drawProbe: renderer.drawProbe,
    updateHash: () => history.replaceState(null, "", hashFromState(state)),
    sync,
  });
  stopGrow = controller.stopGrow;
  bindControls(document, controller.handlers);

  const RAD = Math.PI / 180;
  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) => sim?.orbit(dYawDeg * RAD, dPitchDeg * RAD),
      zoom: (factor) => sim?.zoom(factor),
    }),
    renderer.draw,
  );

  await renderer.rebuild();

  new ResizeObserver(() => renderer.onResize()).observe(canvas);

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    renderer.rebuild();
  });
}

boot(main);
