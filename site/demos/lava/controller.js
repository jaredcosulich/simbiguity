// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D volcanic lava flows showcase.

import { uploadSceneTexturesPreservingAtlas } from "../../js/terrain-atlas-stream.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { writeReadouts } from "./readouts.js";
import { drawRheologyChart } from "./rheology-chart.js";
import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

/** Live animation cadence (ms) so software WebGL stays responsive. */
export const LIVE_STEP_INTERVAL_MS = 220;

/** Simulated seconds advanced per live tick. */
export const LIVE_STEP_SECONDS = 8.0;

/** Uploads every texture owned by `sim` to the WebGL2 executor. */
export function uploadSceneTextures(sim, exec) {
  uploadSceneTexturesPreservingAtlas(sim, exec);
}

/** Uploads scene textures only when `sim.textureVersion()` advances, returning the latest version. */
export function syncSceneTextures(sim, exec, uploadedVersion) {
  const v = typeof sim.textureVersion === "function"
    ? sim.textureVersion()
    : uploadedVersion + 1;
  if (v !== uploadedVersion) {
    uploadSceneTextures(sim, exec);
    return v;
  }
  return uploadedVersion;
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
      const info = SCENE_INFO[scene];
      ctx.go({
        scene,
        lava: info.defaultLava,
        effusion: info.defaultEffusion,
        temp: info.defaultTemp,
        still: false,
      });
    },
    onStepTime: (seconds) => {
      ctx.getSim().advance(seconds);
      ctx.refreshFrame();
    },
    onToggleVent: () => {
      const state = ctx.getState();
      const info = SCENE_INFO[state.scene];
      const nextEff = state.effusion > 0 ? 0 : (info.defaultEffusion || 18);
      const nextState = { ...state, effusion: nextEff };
      ctx.setState(nextState);
      ctx.getSim().setVent(nextEff, nextState.temp);
      syncControls(ctx.doc, nextState, ctx.isPaused());
      syncInputs(ctx.doc, nextState.effusion, nextState.temp, nextState.lava);
      ctx.refreshFrame();
    },
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => {
      const info = SCENE_INFO[ctx.getState().scene];
      ctx.go({
        lava: info.defaultLava,
        effusion: info.defaultEffusion,
        temp: info.defaultTemp,
        still: false,
      });
    },
    onEffusion: (effusion) => {
      const state = { ...ctx.getState(), effusion };
      ctx.setState(state);
      ctx.getSim().setVent(state.effusion, state.temp);
      syncControls(ctx.doc, state, ctx.isPaused());
      ctx.refreshFrame();
    },
    onTemp: (temp) => {
      const state = { ...ctx.getState(), temp };
      ctx.setState(state);
      ctx.getSim().setVent(state.effusion, state.temp);
      ctx.refreshFrame();
    },
    onLava: (lava) => {
      const defaultTemp = lava === "andesite" ? 1273 : 1440;
      const state = { ...ctx.getState(), lava, temp: defaultTemp };
      ctx.setState(state);
      ctx.getSim().setKind(lava);
      ctx.getSim().setVent(state.effusion, state.temp);
      syncInputs(ctx.doc, state.effusion, state.temp, state.lava);
      ctx.refreshFrame();
    },
  };
}

/**
 * Creates the controller managing the active `LavaScene`, GPU mesh/texture
 * synchronization, live stepping timer, and DOM control bindings.
 */
export function createLavaController({
  canvas,
  chartCanvas,
  lava,
  exec,
  doc = document,
  win = window,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;
  let uploadedTextureVersion = -1;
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
    drawRheologyChart(chartCanvas, r);
  };

  const refreshFrame = () => {
    if (!sim) return;
    uploadedTextureVersion = syncSceneTextures(sim, exec, uploadedTextureVersion);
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
    sim.advance(LIVE_STEP_SECONDS);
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
    uploadedTextureVersion = -1;
    sim = lava.scene(state.scene);
    const info = SCENE_INFO[state.scene];
    if (state.scene !== "compare" && state.lava !== info.defaultLava) {
      sim.setKind(state.lava);
    }
    if (
      Math.abs(state.effusion - info.defaultEffusion) > 0.5 ||
      Math.abs(state.temp - info.defaultTemp) > 2
    ) {
      sim.setVent(state.effusion, state.temp);
    }
    syncControls(doc, state, paused);
    syncInputs(doc, state.effusion, state.temp, state.lava);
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
