// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D Wind Field showcase.

import { uploadSceneTexturesPreservingAtlas } from "../../js/terrain-atlas-stream.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncWindSliders } from "./controls.js";
import { drawProfileChart } from "./profile-chart.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

/** Target wall-clock cadence between automatic wind animation steps (ms). */
export const LIVE_STEP_INTERVAL_MS = 90;

/** Simulated seconds advanced per live wind animation tick. */
export const LIVE_STEP_SECONDS = 0.12;

/** Uploads every texture owned by `sim`, preserving streamed CC0 terrain atlas slots. */
export function uploadSceneTextures(sim, exec) {
  return uploadSceneTexturesPreservingAtlas(sim, exec);
}

/** Uploads meshes when `sim.meshVersion()` changes, returning the latest version. */
export function syncWindMeshes(sim, exec, uploadedVersion) {
  const version = sim.meshVersion();
  if (version !== uploadedVersion) {
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    return version;
  }
  return uploadedVersion;
}

function buildWindHandlers(ctx) {
  return {
    onScene: (scene) => {
      const info = SCENE_INFO[scene];
      ctx.go({
        scene,
        speed: info.defaultSpeed,
        dir: info.defaultDir,
        roughness: info.defaultRoughness,
        still: false,
      });
    },
    onStepSeconds: (dt) => {
      const sim = ctx.getSim();
      if (!sim) return;
      sim.advance(dt);
      uploadSceneTextures(sim, ctx.exec);
      ctx.draw();
    },
    onTogglePause: () => {
      ctx.togglePause();
    },
    onRestart: () => {
      const info = SCENE_INFO[ctx.getState().scene];
      ctx.go({
        scene: ctx.getState().scene,
        speed: info.defaultSpeed,
        dir: info.defaultDir,
        roughness: info.defaultRoughness,
        still: false,
      });
    },
    onSpeed: (speed) => {
      ctx.updateWind({ speed });
    },
    onDir: (dir) => {
      ctx.updateWind({ dir });
    },
    onRoughness: (roughness) => {
      ctx.updateRoughness(roughness);
    },
  };
}

/**
 * Creates the stateful 3D Wind Field controller managing WASM scene lifecycle,
 * GPU uploads, live animation timer, and UI controls.
 */
export function createWindController({
  wind,
  exec,
  canvas,
  profileCanvas,
  doc = document,
  win = window,
  onSceneReady = null,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;
  let stepTimer = null;

  const draw = () => {
    if (!sim) return;
    uploadedVersion = syncWindMeshes(sim, exec, uploadedVersion);
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, win.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    const readouts = sim.readouts();
    writeReadouts(doc, readouts);
    drawProfileChart(profileCanvas, readouts);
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
    uploadSceneTextures(sim, exec);
    draw();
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
    sim = wind.scene(state.scene);
    const info = SCENE_INFO[state.scene];
    if (
      Math.abs(state.speed - info.defaultSpeed) > 0.05 ||
      Math.abs(state.dir - info.defaultDir) > 0.5
    ) {
      sim.setWind(state.speed, state.dir);
    }
    if (Math.abs(state.roughness - info.defaultRoughness) > 0.001) {
      sim.setRoughness(state.roughness);
    }
    uploadSceneTextures(sim, exec);
    syncControls(doc, state, paused);
    syncWindSliders(doc, state.speed, state.dir, state.roughness);
    draw();
    scheduleNextStep();
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
    if (onSceneReady) onSceneReady();
  };

  const go = (next) => {
    state = { ...state, ...next };
    paused = state.still;
    updateHash();
    rebuild();
  };

  bindControls(
    doc,
    buildWindHandlers({
      exec,
      getSim: () => sim,
      getState: () => state,
      draw,
      go,
      togglePause: () => {
        paused = !paused;
        syncControls(doc, state, paused);
        if (!paused) scheduleNextStep();
      },
      updateWind: (patch) => {
        state = { ...state, ...patch };
        updateHash();
        sim?.setWind(state.speed, state.dir);
        if (sim) uploadSceneTextures(sim, exec);
        draw();
      },
      updateRoughness: (roughness) => {
        state = { ...state, roughness };
        updateHash();
        sim?.setRoughness(state.roughness);
        if (sim) uploadSceneTextures(sim, exec);
        draw();
      },
    }),
  );

  return {
    draw,
    rebuild,
    getSim: () => sim,
    getState: () => ({ ...state, paused }),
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
