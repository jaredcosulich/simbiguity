// demo.js — thin orchestration for the Botanical Garden demo.
// Loads simbiguity_plants_wasm.wasm, renders 3D space-colonisation trees and
// instanced translucent leaves via WebGL2Executor, plots live 380–780 nm leaf
// reflectance/transmittance via simbiguity-plot, and binds interactive controls.

import { boot } from "../../js/boot.js";
import { drawChart, makeChart } from "../../js/chart-canvas.js";
import { loadPlants } from "../../js/engines/plants.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls } from "./controls.js";
import { createGardenHandlers } from "./handlers.js";
import { writeReadouts } from "./readouts.js";
import { defaultSceneState, hashFromState, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const plants = await loadPlants(
    new URL("../../pkg/simbiguity_plants_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  await new Promise((r) => setTimeout(r, 0));
  const chart = await makeChart("spectrum-plot");
  await new Promise((r) => setTimeout(r, 0));

  let state = stateFromHash(location.hash);
  let sim = null;
  let uploadedVersion = -1;
  let lastSizeKey = "";

  const syncMeshes = () => {
    if (!sim) return;
    const v = sim.meshVersion();
    if (v !== uploadedVersion) {
      for (const m of sim.meshes()) {
        exec.uploadMesh(m.id, m.vertices, m.indices, null);
      }
      uploadedVersion = v;
    }
  };

  const draw = () => {
    if (!sim) return;
    syncMeshes();
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    drawChart(chart, (cw, ch) => sim.chart(cw, ch));
    writeReadouts(document, sim.readouts());
  };

  const updateHash = () => {
    history.replaceState(null, "", hashFromState(state));
  };

  const sync = (growing) => syncControls(document, state, growing);

  let stopGrow = () => {};

  const rebuild = async () => {
    stopGrow();
    sim?.free();
    uploadedVersion = -1;
    sim = plants.scene(state.scene, {
      species: state.species,
      age: state.age,
      seed: 42,
    });
    const def = defaultSceneState(state.scene);
    if (state.competition !== def.competition) sim.setCompetition(state.competition);
    if (Math.round(state.doy) !== def.doy || Math.abs(state.temp - def.temp) > 0.05) {
      sim.setSeason(state.doy, state.temp);
    }
    if (Math.abs(state.hour - def.hour) > 0.02) sim.setSunHour(state.hour);
    sync(false);
    // Yield once before uploading and executing the first WebGL2 frame so the
    // main thread stays responsive during scene startup.
    await new Promise((r) => setTimeout(r, 0));
    draw();
    lastSizeKey = `${canvas.clientWidth}x${canvas.clientHeight}`;
    document.body.dataset.ready = "true";
  };

  const controller = createGardenHandlers({
    getState: () => state,
    setState: (next) => { state = next; },
    getSim: () => sim,
    rebuild,
    draw,
    updateHash,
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
    draw,
  );

  new ResizeObserver(() => {
    const key = `${canvas.clientWidth}x${canvas.clientHeight}`;
    if (key !== lastSizeKey) {
      lastSizeKey = key;
      draw();
    }
  }).observe(canvas);

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    rebuild();
  });

  await rebuild();
}

boot(main);
