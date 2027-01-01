// controller.js — stateful WebGL2/WASM loop, GPU mesh/texture sync, ray-pick
// dye injection, and UI control bindings for the 3D coastal surf showcase.

import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { createSurfHandlers } from "./handlers.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

/** Live simulation tick cadence (ms) keeping software WebGL responsive. */
export const LIVE_STEP_INTERVAL_MS = 280;

/** Simulated seconds advanced per live tick. */
export const LIVE_STEP_DT = 0.22;

/**
 * Uploads textures owned by `sim` to the WebGL2 executor, skipping any texture
 * whose per-texture revision already matches `uploadedVersions`.
 */
export function uploadSceneTextures(sim, exec, uploadedVersions = null) {
  const hasVersion = typeof sim.textureVersion === "function";
  if (
    uploadedVersions
    && hasVersion
    && typeof sim.textureCount === "function"
    && typeof sim.texture === "function"
  ) {
    const count = sim.textureCount();
    for (let id = 0; id < count; id++) {
      const v = sim.textureVersion(id);
      if (uploadedVersions.get(id) === v) continue;
      const t = sim.texture(id);
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      uploadedVersions.set(id, v);
    }
    return;
  }
  for (const t of sim.textures()) {
    if (uploadedVersions && hasVersion) {
      const v = sim.textureVersion(t.id);
      if (uploadedVersions.get(t.id) === v) continue;
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      uploadedVersions.set(t.id, v);
    } else {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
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

/** Returns true when `state` overrides any physical preset parameter. */
export function paramsDifferFromBase(state, base) {
  return (
    Math.abs(state.height - base.height) >= 0.01
    || Math.abs(state.period - base.period) >= 0.05
    || Math.abs(state.angle - base.angle) >= 0.25
    || Math.abs(state.slope - base.slope) >= 0.001
    || Math.abs(state.hour - base.hour) >= 0.05
  );
}

/** Applies state overrides (params, dye, fixedTime, camera) to a fresh scene. */
export function configureSceneFromState(sim, state) {
  const base = PRESET_INFO[state.preset] || PRESET_INFO.plunging;
  if (paramsDifferFromBase(state, base)) {
    sim.setParams(state.height, state.period, state.angle, state.slope, state.hour);
  }
  if (!state.dye && base.dye) {
    sim.clearDye();
  } else if (state.dye && !base.dye) {
    sim.dropDyeDefault();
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
}

/** Maps a pointer client coordinate into canvas backing-buffer pixels, or null. */
export function mapClientPointToCanvas(canvas, clientX, clientY) {
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 1 || rect.height <= 1) return null;
  return {
    px: ((clientX - rect.left) * canvas.width) / rect.width,
    py: ((clientY - rect.top) * canvas.height) / rect.height,
  };
}

/**
 * Creates the controller managing the active `SurfScene`, GPU uploads,
 * live animation timer, click-to-drop-dye ray-picking, and DOM bindings.
 */
export function createSurfController({
  canvas,
  surf,
  exec,
  doc = document,
  win = window,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;
  const uploadedTextureVersions = new Map();
  let stepTimer = null;

  const draw = () => {
    if (!sim) return;
    uploadedVersion = syncSceneMeshes(sim, exec, uploadedVersion);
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

  const refreshFrame = () => {
    if (!sim) return;
    uploadSceneTextures(sim, exec, uploadedTextureVersions);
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
    sim.step(LIVE_STEP_DT);
    refreshFrame();
    if (!paused) stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
  };

  const scheduleNextStep = () => {
    clearStepTimer();
    if (!paused && sim) stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
  };

  const updateHash = () => {
    win.history.replaceState(null, "", hashFromState(state));
  };

  const rebuild = () => {
    sim?.free();
    uploadedVersion = -1;
    uploadedTextureVersions.clear();
    sim = surf.scene(state.preset);
    configureSceneFromState(sim, state);
    syncControls(doc, state, paused);
    syncInputs(doc, state);
    refreshFrame();
    scheduleNextStep();
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
  };

  const go = (patch) => {
    state = { ...state, ...patch };
    paused = state.still;
    updateHash();
    rebuild();
  };

  const handlers = createSurfHandlers({
    doc,
    getState: () => state,
    setState: (next) => {
      state = next;
    },
    getPaused: () => paused,
    setPaused: (next) => {
      paused = next;
    },
    getSim: () => sim,
    go,
    updateHash,
    refreshFrame,
    clearStepTimer,
    scheduleNextStep,
  });

  bindControls(doc, handlers);

  const dropDyeAtClientPoint = (clientX, clientY) => {
    if (!sim) return false;
    const pt = mapClientPointToCanvas(canvas, clientX, clientY);
    if (!pt) return false;
    const hit = sim.dropDyeAtPixel(pt.px, pt.py, canvas.width, canvas.height);
    if (hit) {
      state = { ...state, dye: true };
      refreshFrame();
    }
    return hit;
  };

  return {
    rebuild,
    draw,
    handlers,
    dropDyeAtClientPoint,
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
