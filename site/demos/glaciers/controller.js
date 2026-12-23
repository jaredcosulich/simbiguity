// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D alpine glaciers showcase.

import { uploadSceneTexturesPreservingAtlas } from "../../js/terrain-atlas-stream.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { drawProfileChart } from "./profile-chart.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

/** Live animation cadence (ms) so software WebGL stays responsive. */
export const LIVE_STEP_INTERVAL_MS = 260;

/** Simulated years advanced per live tick. */
export const LIVE_STEP_YEARS = 4.0;

/** Uploads every texture owned by `sim` to the WebGL2 executor. */
export function uploadSceneTextures(sim, exec) {
  uploadSceneTexturesPreservingAtlas(sim, exec);
}

/** Uploads meshes when `sim.meshVersion()` advances, returning the latest version. */
export function syncSceneMeshes(sim, exec, uploadedVersion) {
  const v = sim.meshVersion();
  if (v !== uploadedVersion) {
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    return v;
  }
  return uploadedVersion;
}

function buildControlHandlers(ctx) {
  return {
    onScene: (scene) => {
      const info = SCENE_INFO[scene] || SCENE_INFO.grow;
      ctx.go({
        scene,
        ela: info.defaultEla,
        grad: info.defaultGrad,
        warming: info.defaultWarming,
        hideIce: info.defaultHideIce,
        still: false,
      });
    },
    onStepYears: (years) => {
      ctx.getSim().advance(years);
      ctx.refreshFrame();
    },
    onToggleIce: () => {
      const state = ctx.getState();
      const nextState = { ...state, hideIce: !state.hideIce };
      ctx.setState(nextState);
      ctx.getSim().setHideIce(nextState.hideIce);
      syncControls(ctx.doc, nextState, ctx.isPaused());
      ctx.refreshFrame();
    },
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => {
      const info = SCENE_INFO[ctx.getState().scene] || SCENE_INFO.grow;
      ctx.go({
        ela: info.defaultEla,
        grad: info.defaultGrad,
        warming: info.defaultWarming,
        hideIce: info.defaultHideIce,
        still: false,
      });
    },
    onEla: (ela) => {
      const state = { ...ctx.getState(), ela };
      ctx.setState(state);
      ctx.getSim().setClimate(state.ela, state.grad, state.warming);
      ctx.refreshFrame();
    },
    onWarming: (warming) => {
      const state = { ...ctx.getState(), warming };
      ctx.setState(state);
      ctx.getSim().setClimate(state.ela, state.grad, state.warming);
      ctx.refreshFrame();
    },
    onGrad: (grad) => {
      const state = { ...ctx.getState(), grad };
      ctx.setState(state);
      ctx.getSim().setClimate(state.ela, state.grad, state.warming);
      ctx.refreshFrame();
    },
  };
}

/**
 * Creates the controller managing the active `GlacierScene`, GPU mesh/texture
 * synchronization, live stepping timer, and DOM control bindings.
 */
export function createGlacierController({
  canvas,
  chartCanvas,
  glaciers,
  frameHost = null,
  exec,
  doc = document,
  win = window,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;
  let stepTimer = null;

  const draw = () => {
    if (!sim) return;
    uploadedVersion = syncSceneMeshes(sim, exec, uploadedVersion);
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, win.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    const r = sim.readouts();
    writeReadouts(doc, r);
    drawProfileChart(chartCanvas, r);
  };

  const refreshFrame = () => {
    if (!sim) return;
    uploadSceneTextures(sim, exec);
    draw();
  };

  const clearStepTimer = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const runOneStep = () => {
    stepTimer = null;
    if (paused || !sim) return;
    sim.advance(LIVE_STEP_YEARS);
    refreshFrame();
    if (!paused) stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
  };

  const scheduleNextStep = () => {
    clearStepTimer();
    if (!paused && sim) stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
  };

  const updateHash = () => {
    const nextHash = hashFromState(state) || win.location.pathname + win.location.search;
    win.history.replaceState(null, "", nextHash);
  };

  const rebuild = () => {
    sim?.free();
    uploadedVersion = -1;
    sim = glaciers.scene(state.scene, frameHost);
    const info = SCENE_INFO[state.scene] || SCENE_INFO.grow;
    if (
      Math.abs(state.ela - info.defaultEla) >= 5 ||
      Math.abs(state.grad - info.defaultGrad) >= 0.0002 ||
      Math.abs(state.warming - info.defaultWarming) >= 0.05
    ) {
      sim.setClimate(state.ela, state.grad, state.warming);
    }
    if (state.hideIce) {
      sim.setHideIce(true);
    }
    syncControls(doc, state, paused);
    syncInputs(doc, state.ela, state.grad, state.warming);
    refreshFrame();
    scheduleNextStep();
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
  };

  const go = (next) => {
    state = { ...state, ...next };
    paused = state.still;
    updateHash();
    rebuild();
  };

  const handlers = buildControlHandlers({
    doc,
    go,
    refreshFrame,
    getSim: () => sim,
    getState: () => state,
    isPaused: () => paused,
    setState: (next) => {
      state = next;
      updateHash();
    },
    togglePause: () => {
      paused = !paused;
      syncControls(doc, state, paused);
      if (paused) clearStepTimer();
      else scheduleNextStep();
    },
  });

  bindControls(doc, handlers);

  return {
    rebuild,
    draw,
    handlers,
    getState: () => ({ ...state, paused }),
    getSim: () => sim,
    applyHash: (hash) => {
      state = stateFromHash(hash);
      paused = state.still;
      rebuild();
    },
    dispose: () => {
      clearStepTimer();
      sim?.free();
      sim = null;
    },
  };
}
