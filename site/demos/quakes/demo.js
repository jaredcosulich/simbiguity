// Photorealistic 3D Earthquakes & Building Resonance demo:
// Thin composition shell wiring simbiguity-quakes-wasm + Viewport3d + 2D HUD.

import { boot } from "../../js/boot.js";
import { loadQuakes } from "../../js/engines/quakes.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";
import { Viewport3d } from "./components/viewport-3d.js";
import { readoutTextFor } from "./format.js";
import { renderQuakes } from "./render.js";
import {
  applyCameraPreset,
  createControlHandlers,
  handleTerrainPick,
  stepAnimationFrame,
  stepInitialScene,
} from "./scene-controller.js";
import { hashFromState, stateFromHash } from "./state.js";

const LIVE_INTERVAL_MS = 380;

async function main() {
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = "Loading…";

  const canvas = document.getElementById("quakes-canvas");
  const hudCanvas = document.getElementById("quakes-hud");
  const hudCtx = hudCanvas ? hudCanvas.getContext("2d") : null;
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });

  const engine = await loadQuakes(
    new URL("../../pkg/simbiguity_quakes_wasm.wasm", import.meta.url),
  );
  const exec = gl ? await WebGL2Executor.create(gl) : null;
  await new Promise((r) => setTimeout(r, 0));

  let state = stateFromHash(window.location.hash);
  let snap = null;
  let stepTimer = null;
  const stationState = { index: 0 };

  const syncUrl = () => history.replaceState(null, "", hashFromState(state));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();

  const clearStepTimer = () => {
    if (stepTimer !== null) {
      window.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  async function draw() {
    if (!snap) return;
    await viewport.renderFrame();
    if (hudCtx && hudCanvas) renderQuakes(hudCtx, hudCanvas.width, hudCanvas.height, snap);
    readouts.show(readoutTextFor(snap));
  }

  async function tick() {
    stepTimer = null;
    if (!state.play) return;
    snap = stepAnimationFrame(engine, state, snap);
    await draw();
    if (state.play) scheduleNext();
  }

  const scheduleNext = () => {
    clearStepTimer();
    if (state.play) stepTimer = window.setTimeout(tick, LIVE_INTERVAL_MS);
  };

  const viewport = new Viewport3d(canvas, exec, engine, {
    onPick: (hit) => {
      const next = handleTerrainPick(engine, state, snap, hit, stationState);
      if (next) {
        snap = next;
        draw();
      }
    },
    onOrbitRedraw: () => {
      if (snap) draw();
    },
  });

  const tabs = new Tabs((nextScene) => {
    if (nextScene === state.scene) return;
    state = { ...state, scene: nextScene, steps: 0 };
    syncUrl();
    build();
  });

  const controls = new Controls(
    createControlHandlers({
      engine,
      getState: () => state,
      setState: (next) => {
        state = next;
      },
      getSnap: () => snap,
      setSnap: (next) => {
        snap = next;
      },
      syncControls: () => controls.sync(state),
      syncUrl,
      scheduleNext,
      clearStepTimer,
      draw,
      build: () => build(),
    }),
  );

  async function build() {
    document.body.dataset.ready = "false";
    clearStepTimer();
    viewport.resetVersions();
    sceneCopy.show(state.scene);
    tabs.show(state.scene);
    controls.sync(state);
    snap = stepInitialScene(engine, state);
    applyCameraPreset(engine, state);
    await draw();
    document.body.dataset.ready = "true";
    scheduleNext();
  }

  window.addEventListener("hashchange", () => {
    state = stateFromHash(window.location.hash);
    build();
  });

  await build();
  if (statusEl) statusEl.textContent = "";
}

boot(main);
