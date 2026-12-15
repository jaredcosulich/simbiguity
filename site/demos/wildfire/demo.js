// Wildfire Rothermel spread demo: loads simbiguity-wildfire WASM and wires components together.

import { boot } from "../../js/boot.js";
import { loadWildfire } from "../../js/engines/wildfire.js";
import { copyForPreset } from "./copy.js";
import { readoutTextFor } from "./format.js";
import { renderWildfireCanvas } from "./render.js";
import { hashFromState, stateFromHash } from "./state.js";
import { CanvasTools } from "./components/canvas-tools.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";

const SIM_DT_S = 1.0;
const SIM_SECONDS_PER_REAL_SECOND = 18.0;

function resizeCanvas(canvas) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(320, Math.round((canvas.clientWidth || 640) * dpr));
  const h = Math.max(240, Math.round((canvas.clientHeight || 480) * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
}

async function main() {
  const canvas = document.getElementById("wildfire-canvas");
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = "Loading simbiguity-wildfire WebAssembly module…";

  const api = await loadWildfire(
    new URL("../../pkg/simbiguity_wildfire_wasm.wasm", import.meta.url),
  );
  if (statusEl) statusEl.textContent = "";

  let state = stateFromHash(location.hash);
  let activeTool = "ignite";
  let snapshot = null;
  let lastStepMs = null;
  let lastFrameTs = null;
  let simAccum = 0;

  const syncUrl = () => history.replaceState(null, "", hashFromState(state));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();

  const draw = () => {
    if (!snapshot) return;
    resizeCanvas(canvas);
    renderWildfireCanvas(canvas, snapshot, { showWind: state.showWind });
    readouts.show(readoutTextFor(snapshot.readouts, lastStepMs));
  };

  const tabs = new Tabs((preset) => {
    const defaults = copyForPreset(preset).defaults;
    state = { ...state, preset, ...defaults, t: 0, play: true };
    syncUrl();
    build();
  });

  const controls = new Controls({
    onTool: (tool) => {
      activeTool = tool;
      controls.sync(state, activeTool);
    },
    onTogglePlay: () => {
      state = { ...state, play: !state.play };
      controls.sync(state, activeTool);
      syncUrl();
    },
    onRestart: () => {
      state = { ...state, t: 0 };
      syncUrl();
      build();
    },
    onToggleWind: () => {
      state = { ...state, showWind: !state.showWind };
      controls.sync(state, activeTool);
      syncUrl();
      draw();
    },
    onWindSpeed: (windSpeed) => {
      state = { ...state, windSpeed };
      controls.sync(state, activeTool);
      snapshot = api.setWind(state.windSpeed, state.windDir);
      syncUrl();
      draw();
    },
    onWindDir: (windDir) => {
      state = { ...state, windDir };
      controls.sync(state, activeTool);
      snapshot = api.setWind(state.windSpeed, state.windDir);
      syncUrl();
      draw();
    },
    onMoisture: (moisture) => {
      state = { ...state, moisture };
      controls.sync(state, activeTool);
      snapshot = api.setMoisture(state.moisture);
      syncUrl();
      draw();
    },
    onFuel: (fuel) => {
      state = { ...state, fuel, t: 0 };
      syncUrl();
      build();
    },
  });

  new CanvasTools(canvas, {
    getSnapshot: () => snapshot,
    getTool: () => activeTool,
    onApply: (tool, world, prevWorld) => {
      if (tool === "ignite") snapshot = api.ignite(world.xM, world.zM);
      else if (tool === "firebreak") {
        snapshot = api.cutFirebreak(prevWorld.xM, prevWorld.zM, world.xM, world.zM, 6.0);
      } else if (tool === "water") {
        snapshot = api.dropWater(world.xM, world.zM, 16.0, 0.35);
      }
      draw();
    },
  });

  function build() {
    document.body.dataset.ready = "false";
    tabs.show(state.preset);
    sceneCopy.show(state.preset);
    controls.sync(state, activeTool);
    const t0 = performance.now();
    snapshot = api.createScene(state);
    const copy = copyForPreset(state.preset);
    const warmS = state.t > 0 ? state.t : copy.warmDefaultS || 120;
    const stepDt = warmS > 600 ? 4.0 : SIM_DT_S;
    const warmSteps = Math.max(1, Math.round(warmS / stepDt));
    snapshot = api.step(warmSteps, stepDt);
    lastStepMs = (performance.now() - t0) / warmSteps;
    simAccum = 0;
    draw();
    document.body.dataset.ready = "true";
  }

  function frame(ts) {
    if (lastFrameTs !== null && state.play && snapshot) {
      const dtReal = Math.min(0.1, (ts - lastFrameTs) / 1000);
      const rate = copyForPreset(state.preset).simSpeed || SIM_SECONDS_PER_REAL_SECOND;
      simAccum += dtReal * rate;
      const steps = Math.floor(simAccum / SIM_DT_S);
      if (steps > 0) {
        simAccum -= steps * SIM_DT_S;
        const t0 = performance.now();
        snapshot = api.step(steps, SIM_DT_S);
        lastStepMs = (performance.now() - t0) / steps;
        draw();
      }
    }
    lastFrameTs = ts;
    requestAnimationFrame(frame);
  }

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    build();
  });

  build();
  requestAnimationFrame(frame);
}

boot(main);
