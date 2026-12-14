// Ant Foraging & Slime-Mould Networks demo: thin composition shell wiring WASM to UI components.

import { boot } from "../../js/boot.js";
import { loadStigmergy } from "../../js/engines/stigmergy.js";
import { copyForScene } from "./copy.js";
import { readoutTextFor } from "./format.js";
import { hashFromState, stateFromHash } from "./state.js";
import { CanvasStage } from "./components/canvas-stage.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";

function stepInitialScene(api, state) {
  const paramRatio = state.scene === "maze" ? state.mu : state.ratio;
  let snap = api.createScene({
    scene: state.scene,
    ratio: paramRatio,
    evap: state.evap,
    seed: state.seed,
  });
  if (state.scene === "slime-mould") {
    snap = api.setParams(state.evap, state.sensor);
  }
  if (state.steps > 0) {
    if (state.scene === "foraging" && state.moveFood && state.steps > 120) {
      const firstPhase = Math.min(200, Math.floor(state.steps * 0.55));
      api.step(firstPhase);
      api.moveFood(76.0, 50.0);
      snap = api.step(state.steps - firstPhase);
    } else {
      snap = api.step(state.steps);
    }
  } else if (state.scene === "foraging" && state.moveFood) {
    api.step(180);
    snap = api.moveFood(76.0, 50.0);
  }
  return snap;
}

async function main() {
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = "Loading simbiguity-stigmergy WebAssembly module…";
  const api = await loadStigmergy(
    new URL("../../pkg/simbiguity_stigmergy_wasm.wasm", import.meta.url),
  );
  if (statusEl) statusEl.textContent = "";

  let state = stateFromHash(location.hash);
  let snapshot = null;
  let tool = "wall";
  let rafId = null;

  const syncUrl = () => history.replaceState(null, "", hashFromState(state));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();

  function draw() {
    if (!snapshot) return;
    stage.render(snapshot, state.scene);
    readouts.show(readoutTextFor(state.scene, snapshot.readouts));
  }

  const stage = new CanvasStage(document.getElementById("stigmergy-canvas"), ({ x, z, isDrag }) => {
    if (!snapshot) return;
    if (state.scene === "foraging") {
      if (tool === "food") {
        if (!isDrag) snapshot = api.moveFood(x, z);
      } else {
        snapshot = api.paintObstacle(x, z, 2.8, tool === "wall");
      }
      draw();
    } else if ((state.scene === "slime-mould" || state.scene === "maze") && !isDrag) {
      snapshot = api.moveFood(x, z);
      draw();
    }
  });

  const tabs = new Tabs((nextScene) => {
    const d = copyForScene(nextScene).defaults;
    state = {
      ...state,
      scene: nextScene,
      ratio: d.ratio ?? state.ratio,
      evap: d.evap ?? state.evap,
      sensor: d.sensor ?? state.sensor,
      mu: d.mu ?? state.mu,
      seed: d.seed ?? 42,
      steps: 0,
      moveFood: false,
      play: true,
    };
    syncUrl();
    build();
  });

  const controls = new Controls({
    onTogglePlay: () => {
      state.play = !state.play;
      controls.sync(state, tool);
      syncUrl();
    },
    onStep: (n) => {
      snapshot = api.step(n);
      draw();
    },
    onReset: () => {
      state.steps = 0;
      state.moveFood = false;
      build();
      syncUrl();
    },
    onSelectTool: (nextTool) => {
      tool = nextTool;
      controls.sync(state, tool);
    },
    onMoveFood: () => {
      if (!snapshot) return;
      const nextZ = (snapshot.readouts.foodZ ?? 24) < 32 ? 50.0 : 14.0;
      snapshot = api.moveFood(76.0, nextZ);
      draw();
    },
    onClearWalls: () => {
      snapshot = api.clearObstacles();
      draw();
    },
    onRatio: (ratio) => {
      state.ratio = ratio;
      controls.sync(state, tool);
      syncUrl();
      build();
    },
    onEvap: (evap) => {
      state.evap = evap;
      controls.sync(state, tool);
      snapshot = api.setParams(state.evap, state.scene === "slime-mould" ? state.sensor : Number.NaN);
      syncUrl();
      draw();
    },
    onSensor: (sensor) => {
      state.sensor = sensor;
      controls.sync(state, tool);
      snapshot = api.setParams(state.evap, state.sensor);
      syncUrl();
      draw();
    },
    onMu: (mu) => {
      state.mu = mu;
      controls.sync(state, tool);
      snapshot = api.setParams(state.mu, Number.NaN);
      syncUrl();
      draw();
    },
  });

  function build() {
    document.body.dataset.ready = "false";
    snapshot = stepInitialScene(api, state);
    tabs.show(state.scene);
    sceneCopy.show(state.scene);
    controls.sync(state, tool);
    draw();
    document.body.dataset.ready = "true";
  }

  function tick() {
    if (state.play && snapshot) {
      snapshot = api.step(state.scene === "maze" ? 1 : 2);
      draw();
    }
    rafId = requestAnimationFrame(tick);
  }

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    build();
  });

  build();
  if (rafId === null) rafId = requestAnimationFrame(tick);
}

boot(main);
