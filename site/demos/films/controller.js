// controller.js — WebGL2/WASM loop and dynamic mesh/texture sync
// for the interactive 3D Soap Films & Bubbles studio.

import { canvasSize } from "../circuit-3d/pointer.js";
import {
  bindFilmControls,
  BUBBLE_STEP_DT,
  FOAM_STEP_DT,
  MESH_STEP_DT,
  stepDtForScene,
  syncSceneUi,
} from "./controls.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, stateFromHash } from "./state.js";

export const LIVE_STEP_INTERVAL_MS = 180;
export { BUBBLE_STEP_DT, FOAM_STEP_DT, MESH_STEP_DT };

/** Uploads every texture owned by `sim` to the WebGL2 executor. */
export function uploadSceneTextures(sim, exec) {
  for (const t of sim.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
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

/** Applies initial scene parameters, optional fast-forward time, and camera overrides. */
export function applyInitialSceneParams(sim, state) {
  if (state.scene === "catenoid") {
    sim.setRatio(state.ratio);
  } else if (state.scene === "bubble") {
    sim.setEvaporation(state.evap);
    if (state.popped) sim.pop();
  }
  if (state.fixedTime !== null && state.fixedTime > 0) {
    sim.step(state.fixedTime);
  }
  if (state.yaw !== null || state.pitch !== null || state.dist !== null) {
    sim.setCamera(
      state.yaw ?? Number.NaN,
      state.pitch ?? Number.NaN,
      state.dist ?? Number.NaN,
    );
  }
  if (state.lens && typeof sim.setLens === "function") {
    sim.setLens(state.lens.focal35mm, state.lens.ev100);
  }
}

/** Creates the stateful controller coordinating WASM, WebGL2, and DOM controls. */
export function createFilmsController({
  canvas,
  films,
  exec,
  doc = document,
  win = window,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedMeshVersion = -1;
  let uploadedTexVersion = -1;
  let stepTimer = null;

  const draw = () => {
    if (!sim) return;
    uploadedMeshVersion = syncSceneMeshes(sim, exec, uploadedMeshVersion);
    const tv = sim.textureVersion();
    if (tv !== uploadedTexVersion) {
      uploadSceneTextures(sim, exec);
      uploadedTexVersion = tv;
    }
    const [w, h] = canvasSize(
      canvas.clientWidth,
      canvas.clientHeight,
      Math.min(win.devicePixelRatio || 1, 1.5),
    );
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    writeReadouts(doc, sim.readouts());
  };

  const clearTimer = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const scheduleTick = () => {
    clearTimer();
    if (paused || !sim) return;
    stepTimer = win.setTimeout(() => {
      stepTimer = null;
      if (!sim || paused) return;
      sim.step(stepDtForScene(state.scene));
      draw();
      scheduleTick();
    }, LIVE_STEP_INTERVAL_MS);
  };

  const rebuild = () => {
    clearTimer();
    if (sim) {
      sim.free();
      sim = null;
    }
    uploadedMeshVersion = -1;
    uploadedTexVersion = -1;

    sim = films.scene(state.scene, state.seed);
    applyInitialSceneParams(sim, state);
    syncSceneUi(doc, state, paused);
    draw();
    scheduleTick();
  };

  bindFilmControls(doc, {
    onSceneChange(next) {
      if (next === state.scene) return;
      state = {
        ...state,
        scene: next,
        fixedTime: null,
        popped: false,
        still: false,
        yaw: null,
        pitch: null,
        dist: null,
      };
      paused = false;
      win.history.replaceState(null, "", hashFromState(state));
      rebuild();
    },
    onRatioInput(r) {
      state.ratio = r;
      if (sim && state.scene === "catenoid") {
        sim.setRatio(r);
        draw();
      }
    },
    onEvapInput(v) {
      state.evap = v;
      if (sim && state.scene === "bubble") {
        sim.setEvaporation(v);
        draw();
      }
    },
    onBlowFresh() {
      if (!sim || state.scene !== "bubble") return;
      state.popped = false;
      sim.blowFresh();
      draw();
      if (!paused) scheduleTick();
    },
    onPopBubble() {
      if (!sim || state.scene !== "bubble") return;
      state.popped = true;
      sim.pop();
      draw();
    },
    onTogglePause() {
      paused = !paused;
      syncSceneUi(doc, state, paused);
      if (paused) clearTimer();
      else scheduleTick();
    },
    onResetView() {
      state = { ...state, yaw: null, pitch: null, dist: null, fixedTime: null, popped: false };
      rebuild();
    },
  });

  return {
    getSim: () => sim,
    draw,
    rebuild,
    applyHash(hash) {
      state = stateFromHash(hash);
      paused = state.still;
      rebuild();
    },
  };
}
