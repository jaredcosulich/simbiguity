// Stateful controller for the 3D Wildfire showcase: manages preset state,
// URL hash sync, simulation warm-up & stepping, and tool actions.

import { copyForPreset } from "./copy.js";
import { readoutTextFor } from "./format.js";
import { createWildfireGpuBridge } from "./gpu-compute.js";
import { hashFromState, stateFromHash } from "./state.js";

export const SIM_DT_S = 1.0;
export const SIM_SECONDS_PER_REAL_SECOND = 18.0;

/** Computes warm-up duration, step dt, and step count for a preset state. */
export function warmupParamsFor(state, copy) {
  const warmS = state.t > 0 ? state.t : copy.warmDefaultS || 120;
  const stepDt = warmS > 600 ? 4.0 : SIM_DT_S;
  const warmSteps = Math.max(1, Math.round(warmS / stepDt));
  return { warmS, stepDt, warmSteps };
}

/** Applies a terrain ray-pick tool action (`ignite`, `firebreak`, `water`) via `api`. */
export function applyWildfireTool(api, tool, world, prev) {
  if (tool === "ignite") {
    return api.ignite(world.xM, world.zM);
  }
  if (tool === "firebreak") {
    return api.cutFirebreak(prev.xM, prev.zM, world.xM, world.zM, 6.0);
  }
  if (tool === "water") {
    return api.dropWater(world.xM, world.zM, 16.0, 0.35);
  }
  return null;
}

/**
 * Creates the wildfire demo controller coordinating WASM physics stepping,
 * WebGL2/WebGPU rendering, URL hash synchronization, and UI controls.
 */
export function createWildfireController({
  api,
  viewport,
  tabs,
  sceneCopy,
  readouts,
  exec = null,
  gpuCtx = null,
  doc = document,
  win = window,
  perf = performance,
}) {
  let state = stateFromHash(win.location.hash);
  let activeTool = "orbit";
  let snapshot = null;
  let lastStepMs = null;
  let lastFrameTs = null;
  let simAccum = 0;
  let controls = null;
  const gpuBridge = createWildfireGpuBridge({ doc, exec, gpuCtx, onAfterSync: () => draw() });

  const syncUrl = () => win.history.replaceState(null, "", hashFromState(state));

  const draw = () => {
    if (!snapshot) return;
    viewport.render(win.devicePixelRatio || 1);
    readouts.show(readoutTextFor(snapshot.readouts, lastStepMs));
    gpuBridge.updateBadge(snapshot, lastStepMs);
  };

  const build = () => {
    if (doc.body?.dataset) doc.body.dataset.ready = "false";
    tabs.show(state.preset);
    sceneCopy.show(state.preset);
    controls?.sync(state, activeTool);
    viewport.reset();
    const t0 = perf.now();
    snapshot = api.createScene(state);
    const { stepDt, warmSteps } = warmupParamsFor(state, copyForPreset(state.preset));
    snapshot = api.step(warmSteps, stepDt);
    lastStepMs = (perf.now() - t0) / warmSteps;
    simAccum = 0;
    draw();
    gpuBridge.syncFromSnapshot(snapshot, lastStepMs);
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
  };

  const frame = (ts) => {
    if (lastFrameTs !== null && state.play && snapshot) {
      const dtReal = Math.min(0.1, (ts - lastFrameTs) / 1000);
      const rate = copyForPreset(state.preset).simSpeed || SIM_SECONDS_PER_REAL_SECOND;
      simAccum += dtReal * rate;
      const steps = Math.floor(simAccum / SIM_DT_S);
      if (steps > 0) {
        simAccum -= steps * SIM_DT_S;
        const t0 = perf.now();
        snapshot = api.step(steps, SIM_DT_S);
        gpuBridge.stepWithSnapshot(snapshot);
        lastStepMs = (perf.now() - t0) / steps;
        draw();
      }
    }
    lastFrameTs = ts;
  };

  const controlHandlers = {
    onTool: (tool) => {
      activeTool = tool;
      controls?.sync(state, activeTool);
    },
    onTogglePlay: () => {
      state = { ...state, play: !state.play };
      controls?.sync(state, activeTool);
      syncUrl();
    },
    onRestart: () => {
      state = { ...state, t: 0 };
      syncUrl();
      build();
    },
    onToggleWind: () => {
      state = { ...state, showWind: !state.showWind };
      controls?.sync(state, activeTool);
      syncUrl();
      draw();
    },
    onWindSpeed: (windSpeed) => {
      state = { ...state, windSpeed };
      controls?.sync(state, activeTool);
      snapshot = api.setWind(state.windSpeed, state.windDir);
      syncUrl();
      draw();
    },
    onWindDir: (windDir) => {
      state = { ...state, windDir };
      controls?.sync(state, activeTool);
      snapshot = api.setWind(state.windSpeed, state.windDir);
      syncUrl();
      draw();
    },
    onMoisture: (moisture) => {
      state = { ...state, moisture };
      controls?.sync(state, activeTool);
      snapshot = api.setMoisture(state.moisture);
      syncUrl();
      draw();
    },
    onFuel: (fuel) => {
      state = { ...state, fuel, t: 0 };
      syncUrl();
      build();
    },
  };

  return {
    attachControls(nextControls) {
      controls = nextControls;
    },
    controlHandlers,
    selectPreset(preset) {
      const defaults = copyForPreset(preset).defaults;
      state = { ...state, preset, ...defaults, t: 0, play: true };
      syncUrl();
      build();
    },
    applyTool(tool, world, prev) {
      const next = applyWildfireTool(api, tool, world, prev);
      if (next) {
        snapshot = next;
        draw();
      }
    },
    applyHash(hash) {
      state = stateFromHash(hash);
      build();
    },
    getTool: () => activeTool,
    getState: () => ({ ...state }),
    build,
    draw,
    frame,
  };
}
