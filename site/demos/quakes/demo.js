// Photorealistic 3D Earthquakes & Building Resonance demo:
// Thin composition shell wiring simbiguity-quakes-wasm + Viewport3d + 2D HUD.

import { boot } from "../../js/boot.js";
import { preferWorker } from "../../js/engines/bridge.js";
import { loadQuakes } from "../../js/engines/quakes.js";
import { FramePacer, publishPacerProbe } from "../../js/frame-pacer.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";
import { Viewport3d } from "./components/viewport-3d.js";
import { readoutTextFor } from "./format.js";
import { createQuakesLiveLoop } from "./live-loop.js";
import { renderQuakes } from "./render.js";
import {
  applyCameraPreset,
  createControlHandlers,
  handleTerrainPick,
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
    { worker: preferWorker() },
  );
  if (document.body?.dataset) {
    document.body.dataset.simThread = engine.isWorker ? "worker" : "main";
  }
  const exec = gl ? await WebGL2Executor.create(gl) : null;
  await new Promise((r) => setTimeout(r, 0));

  const pacer = new FramePacer();
  publishPacerProbe(pacer);

  let state = stateFromHash(window.location.hash);
  let snap = null;
  const stationState = { index: 0 };

  const syncUrl = () => history.replaceState(null, "", hashFromState(state));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();

  function drawHud(currentSnap) {
    if (!currentSnap) return;
    if (hudCtx && hudCanvas) renderQuakes(hudCtx, hudCanvas.width, hudCanvas.height, currentSnap);
    readouts.show(readoutTextFor(currentSnap));
  }

  async function draw(overrideCmds = null) {
    if (!snap) return;
    await viewport.renderFrame(overrideCmds);
    drawHud(snap);
  }

  const viewport = new Viewport3d(canvas, exec, engine, {
    onPick: async (hit) => {
      const next = await handleTerrainPick(engine, state, snap, hit, stationState);
      if (next) {
        snap = next;
        await draw();
      }
    },
    onOrbitRedraw: () => {
      if (snap) void draw();
    },
  });

  const liveLoop = createQuakesLiveLoop({
    engine,
    viewport,
    pacer,
    getState: () => state,
    getSnap: () => snap,
    setSnap: (next) => { snap = next; },
    draw,
    drawHud,
    intervalMs: LIVE_INTERVAL_MS,
  });
  const clearStepTimer = () => liveLoop.stop();
  const scheduleNext = () => liveLoop.scheduleNext();

  if (engine.isWorker) {
    engine.onState((nextSnap, entry) => {
      if (nextSnap) snap = nextSnap;
      if (!state.play && entry?.commands?.length) {
        void draw(entry.commands);
      }
    });
  }

  const tabs = new Tabs((nextScene) => {
    if (nextScene === state.scene) return;
    state = { ...state, scene: nextScene, steps: 0 };
    syncUrl();
    void build();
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
    viewport.measureViewport();
    sceneCopy.show(state.scene);
    tabs.show(state.scene);
    controls.sync(state);
    snap = await stepInitialScene(engine, state);
    await applyCameraPreset(engine, state);
    await draw();
    document.body.dataset.ready = "true";
    scheduleNext();
  }

  window.addEventListener("hashchange", () => {
    state = stateFromHash(window.location.hash);
    void build();
  });

  await build();
  if (statusEl) statusEl.textContent = "";
}

boot(main);
