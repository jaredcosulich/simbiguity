// demo.js — thin orchestration for Living Things: predators, prey, the Conservatory
// predator garden, Mendelian crosses, Daisyworld, and spatial landscapes.

import { boot } from "../../js/boot.js";
import { drawChart, makeChart } from "../../js/chart-canvas.js";
import { loadLife } from "../../js/engines/life.js";
import { bindControls, lvPresetValues, syncControls } from "./controls.js";
import { writeCrossArtifacts } from "./cross-panel.js";
import { drawDaisyworldGlobe } from "./daisyworld-globe.js";
import { writeReadouts } from "./readouts.js";
import { bindSpatialCanvasBrush, createSpatialController } from "./spatial-controller.js";
import { drawSpatialMap } from "./spatial-map.js";
import {
  DAISYWORLD_PRESETS,
  defaultSceneState,
  GARDEN_PRESETS,
  hashFromState,
  stateFromHash,
} from "./state.js";

function applySceneState(sim, state) {
  if (state.scene === "cycles") {
    sim.setCycles(state.prey, state.predators, 1.1, 0.4, 0.1, 0.4);
  } else if (state.scene === "garden") {
    sim.setGarden(state.aphids, state.ladybirds, state.birds);
  } else if (state.scene === "daisyworld") {
    sim.setDaisyworld(state.luminosity, state.lifeless);
  } else if (state.scene === "spatial") {
    sim.setSpatial(state.spatialPreset, state.diffusion, state.advection, state.stochastic);
  } else if (state.scene === "vines") {
    sim.setCross(0, state.parentA, state.parentB, state.count, state.seed);
  } else {
    sim.setCross(state.crossMode, state.parentA, state.parentB, state.count, state.seed);
  }
}

async function main() {
  const life = await loadLife(
    new URL("../../pkg/simbiguity_life_wasm.wasm", import.meta.url),
  );
  const primaryChart = await makeChart("primary-plot");
  const secondaryChart = await makeChart("secondary-plot");

  let state = stateFromHash(location.hash);
  let sim = null;

  const draw = () => {
    if (!sim) return;
    drawChart(primaryChart, (w, h) => sim.chart(0, w, h));
    drawChart(secondaryChart, (w, h) => sim.chart(1, w, h));
    const r = sim.readouts();
    writeReadouts(document, r, state.scene);
    writeCrossArtifacts(document, r, state.scene);
    if (state.scene === "daisyworld") {
      drawDaisyworldGlobe(document.getElementById("daisyworld-globe"), r);
    }
    if (state.scene === "spatial") {
      drawSpatialMap(document.getElementById("spatial-map"), sim.spatialRgba(), r);
    }
  };

  const applyStateToSim = () => {
    if (!sim) return;
    applySceneState(sim, state);
    syncControls(document, state);
    draw();
  };

  const spatialCtrl = createSpatialController(document, {
    getState: () => state,
    getSim: () => sim,
    applyStateToSim,
    syncOnly: () => syncControls(document, state),
    draw,
    replaceHash: (hash) => history.replaceState(null, "", hash),
  });

  const rebuild = () => {
    spatialCtrl.stopPlay();
    sim?.free();
    sim = life.scene(state.scene, { seed: state.seed });
    applyStateToSim();
    document.body.dataset.ready = "true";
  };

  bindControls(document, {
    onScene: (scene) => {
      state = defaultSceneState(scene);
      history.replaceState(null, "", hashFromState(state));
      rebuild();
    },
    onLvPreset: (key) => {
      const preset = lvPresetValues(key);
      state.prey = preset.prey;
      state.predators = preset.predators;
      applyStateToSim();
    },
    onPrey: (prey) => {
      state.prey = prey;
      applyStateToSim();
    },
    onPredators: (predators) => {
      state.predators = predators;
      applyStateToSim();
    },
    onGardenPreset: (key) => {
      const preset = GARDEN_PRESETS[key] || GARDEN_PRESETS.balanced;
      state.preset = key;
      state.aphids = preset.aphids;
      state.ladybirds = preset.ladybirds;
      state.birds = preset.birds;
      history.replaceState(null, "", hashFromState(state));
      applyStateToSim();
    },
    onGardenSlider: (key, value) => {
      state[key] = value;
      state.preset = "custom";
      applyStateToSim();
    },
    onMendelMode: (mode) => {
      state.crossMode = mode;
      if (state.crossMode === 1 && state.count > 1000) state.count = 1000;
      history.replaceState(null, "", hashFromState(state));
      applyStateToSim();
    },
    onParentA: (parentA) => {
      state.parentA = parentA;
      applyStateToSim();
    },
    onParentB: (parentB) => {
      state.parentB = parentB;
      applyStateToSim();
    },
    onBatchCount: (count) => {
      state.count = count;
      if (state.scene === "mendel" && state.crossMode === 3) state.crossMode = 1;
      history.replaceState(null, "", hashFromState(state));
      applyStateToSim();
    },
    onNewSeed: () => {
      state.seed = ((state.seed + 37) % 900000) + 1;
      if (state.scene === "mendel" && state.crossMode === 3) state.crossMode = 1;
      applyStateToSim();
    },
    onDaisyPreset: (key) => {
      const preset = DAISYWORLD_PRESETS[key] || DAISYWORLD_PRESETS.brightening;
      state.daisyPreset = key;
      state.luminosity = preset.luminosity;
      state.lifeless = preset.lifeless;
      history.replaceState(null, "", hashFromState(state));
      applyStateToSim();
    },
    onLuminosity: (lum) => {
      state.luminosity = lum;
      state.daisyPreset = "custom";
      applyStateToSim();
    },
    onDaisyLifeless: (lifeless) => {
      state.lifeless = Boolean(lifeless);
      state.daisyPreset = "custom";
      applyStateToSim();
    },
    ...spatialCtrl.handlers,
  });

  const spatialCanvas = document.getElementById("spatial-map");
  bindSpatialCanvasBrush(spatialCanvas, {
    getState: () => state,
    getSim: () => sim,
    draw,
  });

  const resize = new ResizeObserver(draw);
  resize.observe(primaryChart.plot);
  resize.observe(secondaryChart.plot);
  if (spatialCanvas) resize.observe(spatialCanvas);

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    rebuild();
  });

  rebuild();
}

boot(main);
