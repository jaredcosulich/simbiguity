// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D Dunes & Snow Drifts showcase.

import { uploadSceneTexturesPreservingAtlas } from "../../js/terrain-atlas-stream.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { drawFluxChart } from "./flux-chart.js";
import { writeReadouts } from "./readouts.js";
import { runInitialBoot } from "./startup.js";
import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

/** Default live fast-forward animation cadence (ms) so software WebGL stays responsive. */
export const LIVE_STEP_INTERVAL_MS = 220;

/** Simulated hours advanced per automatic animation tick. */
export const LIVE_STEP_HOURS = 6.0;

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

/** Builds DOM control callbacks wired into controller actions. */
function buildControlHandlers(ctx) {
  return {
    onScene: (scene) => {
      const info = SCENE_INFO[scene];
      ctx.go({
        scene,
        material: info.defaultMaterial,
        uStar: info.defaultUStar,
        dir: info.defaultDir,
        still: false,
      });
    },
    onStepHours: (hours) => {
      ctx.getSim().advance(hours);
      ctx.refreshFrame();
    },
    onFlipWind: () => {
      const state = ctx.getState();
      const flipped = (Math.round(state.dir) + 180) % 360;
      ctx.setState({ ...state, dir: flipped });
      ctx.getSim().flipWind();
      syncInputs(ctx.doc, state.uStar, flipped, state.material);
      ctx.refreshFrame();
    },
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => {
      const info = SCENE_INFO[ctx.getState().scene];
      ctx.go({
        material: info.defaultMaterial,
        uStar: info.defaultUStar,
        dir: info.defaultDir,
        still: false,
      });
    },
    onUStar: (uStar) => {
      const state = { ...ctx.getState(), uStar };
      ctx.setState(state);
      ctx.getSim().setWind(state.uStar, state.dir);
      ctx.refreshFrame();
    },
    onDir: (dir) => {
      const state = { ...ctx.getState(), dir };
      ctx.setState(state);
      ctx.getSim().setWind(state.uStar, state.dir);
      ctx.refreshFrame();
    },
    onMaterial: (material) => {
      const state = { ...ctx.getState(), material };
      ctx.setState(state);
      ctx.getSim().setMaterial(material);
      ctx.refreshFrame();
    },
  };
}

/**
 * Syncs dynamic meshes, resizes `canvas` to its DPR viewport size, and encodes
 * the current frame command buffer and physical readouts.
 */
export function prepareFrame(sim, exec, canvas, win, uploadedVersion) {
  const nextVersion = syncSceneMeshes(sim, exec, uploadedVersion);
  const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, win.devicePixelRatio);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return {
    uploadedVersion: nextVersion,
    words: sim.frame(w, h),
    readouts: sim.readouts(),
  };
}

/** Submits encoded frame commands to `exec` and updates DOM readouts and flux chart. */
export function presentFrame(exec, doc, fluxCanvas, words, readouts) {
  exec.execute(words);
  writeReadouts(doc, readouts);
  drawFluxChart(fluxCanvas, readouts);
}

/**
 * Creates the controller managing the active `AeolianScene`, GPU mesh/texture
 * synchronization, live stepping timer, and DOM control bindings.
 */
export function createDunesController({
  canvas,
  fluxCanvas,
  aeolian,
  exec,
  doc = document,
  win = window,
  onSceneReady = null,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;
  let stepTimer = null;

  const prepareCurrentFrame = () => {
    const prepared = prepareFrame(sim, exec, canvas, win, uploadedVersion);
    uploadedVersion = prepared.uploadedVersion;
    return prepared;
  };

  const presentCurrentFrame = (words, readouts) => {
    presentFrame(exec, doc, fluxCanvas, words, readouts);
  };

  const draw = () => {
    if (!sim) return;
    const { words, readouts } = prepareCurrentFrame();
    presentCurrentFrame(words, readouts);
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
    sim.advance(LIVE_STEP_HOURS);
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

  const buildScene = () => {
    sim?.free();
    uploadedVersion = -1;
    sim = aeolian.scene(state.scene);
    const info = SCENE_INFO[state.scene];
    if (state.material !== info.defaultMaterial) sim.setMaterial(state.material);
    if (
      Math.abs(state.uStar - info.defaultUStar) > 0.005 ||
      Math.abs(state.dir - info.defaultDir) > 0.5
    ) {
      sim.setWind(state.uStar, state.dir);
    }
    uploadSceneTextures(sim, exec);
    syncControls(doc, state, paused);
    syncInputs(doc, state.uStar, state.dir, state.material);
  };

  const finishReady = () => {
    scheduleNextStep();
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
    if (onSceneReady) onSceneReady();
  };

  const rebuild = () => {
    buildScene();
    draw();
    finishReady();
  };

  const bootInitial = (timer = null) =>
    runInitialBoot({
      buildScene,
      prepareCurrentFrame,
      presentCurrentFrame,
      exec,
      finishReady,
      timer,
    });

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
    bootInitial,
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
