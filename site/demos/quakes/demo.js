// Earthquakes from Sticking Faults demo: thin composition shell wiring WASM to UI components.

import { boot } from "../../js/boot.js";
import { loadQuakes } from "../../js/engines/quakes.js";
import { readoutTextFor } from "./format.js";
import { hashFromState, stateFromHash } from "./state.js";
import { CanvasStage } from "./components/canvas-stage.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";

// Creates and pre-steps the requested quakes scene deterministically from `state`.
function stepInitialScene(engine, state) {
  if (state.scene === "block") {
    engine.createScene({
      scene: "block",
      paramA: state.blocks,
      paramB: state.speed,
      seed: state.seed,
    });
    return engine.step(state.steps > 0 ? state.steps : 160, 0.05);
  }
  if (state.scene === "ofc") {
    engine.createScene({
      scene: "ofc",
      paramA: state.alpha,
      paramB: 16000,
      seed: state.seed,
    });
    return engine.step(state.steps > 0 ? state.steps : 100, 0.05);
  }
  if (state.scene === "triangulate") {
    engine.createScene({
      scene: "triangulate",
      paramA: state.magnitude,
      paramB: 0,
      seed: state.seed,
    });
    engine.triggerQuake(state.epiX, state.epiY, state.magnitude);
    return engine.step(state.steps > 0 ? state.steps : 120, 0.25);
  }
  engine.createScene({
    scene: "waves",
    paramA: state.magnitude,
    paramB: 0,
    seed: state.seed,
  });
  return engine.step(state.steps > 0 ? state.steps : 110, 0.25);
}

// Advances one live animation frame for the active quakes scene.
function stepAnimationFrame(engine, state, snap) {
  if (state.scene === "block" || state.scene === "ofc") {
    return engine.step(1, 1 / 30);
  }
  if (state.scene === "triangulate") {
    if (snap && snap.readouts.timeS >= snap.readouts.windowS) {
      engine.triggerQuake(snap.readouts.trueX, snap.readouts.trueY, state.magnitude);
    }
    return engine.step(1, 0.22);
  }
  if (snap && snap.readouts.timeS >= snap.readouts.windowS) {
    engine.triggerQuake(0, 0, state.magnitude);
  }
  return engine.step(1, 0.28);
}

async function main() {
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = "Loading simbiguity-quakes WebAssembly…";
  const engine = await loadQuakes(
    new URL("../../pkg/simbiguity_quakes_wasm.wasm", import.meta.url),
  );
  if (statusEl) statusEl.textContent = "";

  let state = stateFromHash(window.location.hash);
  let snap = null;
  let rafId = null;

  const syncUrl = () => history.replaceState(null, "", hashFromState(state));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();

  function draw() {
    if (!snap) return;
    stage.render(snap);
    readouts.show(readoutTextFor(snap));
  }

  function ensureLoop() {
    if (state.play && rafId === null) {
      rafId = requestAnimationFrame(tick);
    }
  }

  const stage = new CanvasStage(document.getElementById("quakes-canvas"), {
    getScene: () => state.scene,
    getSnapshot: () => snap,
    onDragDriver: (dx) => {
      const scale = state.blocks === 1 ? 1 / 140 : 1 / 55;
      engine.dragDriver(dx * scale, false);
      snap = engine.step(2, 1 / 60);
      draw();
    },
    onInjectOfc: (gx, gy) => {
      snap = engine.triggerQuake(gx, gy, 0);
      draw();
    },
    onTriggerEpicentre: (xKm, yKm) => {
      state.epiX = xKm;
      state.epiY = yKm;
      engine.triggerQuake(xKm, yKm, state.magnitude);
      snap = engine.step(80, 0.25);
      draw();
    },
    onMoveStation: (index, xKm, yKm) => {
      snap = engine.setStation(index, xKm, yKm);
      draw();
    },
  });

  const tabs = new Tabs((nextScene) => {
    if (nextScene === state.scene) return;
    state = { ...state, scene: nextScene, steps: 0 };
    syncUrl();
    build();
  });

  const controls = new Controls({
    onTogglePlay: () => {
      state.play = !state.play;
      controls.sync(state);
      ensureLoop();
    },
    onStep: () => {
      if (state.scene === "ofc") snap = engine.step(50, 1 / 30);
      else if (state.scene === "block") snap = engine.step(60, 1 / 30);
      else snap = engine.step(20, 0.25);
      draw();
    },
    onReset: () => {
      state.steps = 0;
      build();
    },
    onSelectBlocks: (blocks, speed) => {
      if (state.blocks === blocks) return;
      state = { ...state, blocks, speed };
      build();
    },
    onSpeed: (speed) => {
      state.speed = speed;
      controls.sync(state);
      if (state.scene === "block") {
        snap = engine.setParams(state.speed, -1, -1);
        draw();
      }
    },
    onAlpha: (alpha) => {
      state.alpha = alpha;
      controls.sync(state);
      if (state.scene === "ofc") build();
    },
    onMagnitude: (magnitude) => {
      state.magnitude = magnitude;
      controls.sync(state);
      if (state.scene === "triangulate" || state.scene === "waves") {
        snap = engine.setParams(state.magnitude, -1, -1);
        draw();
      }
    },
    onReplay: () => {
      if (!snap) return;
      if (state.scene === "triangulate") {
        snap = engine.triggerQuake(snap.readouts.trueX, snap.readouts.trueY, state.magnitude);
      } else if (state.scene === "waves") {
        snap = engine.triggerQuake(0, 0, state.magnitude);
      }
      draw();
      ensureLoop();
    },
  });

  function build() {
    document.body.dataset.ready = "false";
    sceneCopy.show(state.scene);
    tabs.show(state.scene);
    controls.sync(state);
    snap = stepInitialScene(engine, state);
    draw();
    document.body.dataset.ready = "true";
    ensureLoop();
  }

  function tick() {
    rafId = null;
    if (!state.play) return;
    snap = stepAnimationFrame(engine, state, snap);
    draw();
    rafId = requestAnimationFrame(tick);
  }

  window.addEventListener("hashchange", () => {
    state = stateFromHash(window.location.hash);
    build();
  });

  build();
}

boot(main);
