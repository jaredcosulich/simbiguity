// controller.js — stateful WebGL2/WASM loop, GPU mesh/texture sync, ray-pick
// dye injection, and UI control bindings for the 3D coastal surf showcase.

import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { createSurfHandlers } from "./handlers.js";
import { writeReadouts } from "./readouts.js";
import { runInitialBoot } from "./startup.js";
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

/** Resizes `canvas` backing dimensions to match CSS size and DPR (capped at 1.5). */
export function syncCanvasDimensions(canvas, win) {
  const [w, h] = canvasSize(
    canvas.clientWidth,
    canvas.clientHeight,
    Math.min(win.devicePixelRatio || 1, 1.5),
  );
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}

/** Manages the throttled live simulation tick timer for an active surf view. */
export function createLiveStepLoop({ win, isRunning, onStep }) {
  let stepTimer = null;

  const clear = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const runOneStep = () => {
    stepTimer = null;
    if (!isRunning()) return;
    onStep();
    if (isRunning()) stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
  };

  const schedule = () => {
    clear();
    if (isRunning()) stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
  };

  return { clear, schedule };
}

/** Encapsulates canvas sizing, GPU mesh/texture upload, command execution, and readouts. */
export function createFramePresenter({ canvas, exec, doc, win, getSim }) {
  let uploadedMeshVersion = -1;
  const uploadedTextureVersions = new Map();

  const reset = () => {
    uploadedMeshVersion = -1;
    uploadedTextureVersions.clear();
  };

  const draw = () => {
    const sim = getSim();
    if (!sim) return;
    uploadedMeshVersion = syncSceneMeshes(sim, exec, uploadedMeshVersion);
    const [w, h] = syncCanvasDimensions(canvas, win);
    exec.execute(sim.frame(w, h));
    writeReadouts(doc, sim.readouts());
  };

  const refreshFrame = () => {
    const sim = getSim();
    if (!sim) return;
    uploadSceneTextures(sim, exec, uploadedTextureVersions);
    draw();
  };

  const prepareCurrentFrame = () => {
    const sim = getSim();
    const [w, h] = syncCanvasDimensions(canvas, win);
    return {
      words: sim.frame(w, h),
      readouts: sim.readouts(),
    };
  };

  const presentCurrentFrame = (words, readouts) => {
    const sim = getSim();
    uploadSceneTextures(sim, exec, uploadedTextureVersions);
    uploadedMeshVersion = syncSceneMeshes(sim, exec, uploadedMeshVersion);
    exec.execute(words);
    writeReadouts(doc, readouts);
  };

  return { reset, draw, refreshFrame, prepareCurrentFrame, presentCurrentFrame };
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
  onSceneReady = null,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;

  const presenter = createFramePresenter({ canvas, exec, doc, win, getSim: () => sim });
  const loop = createLiveStepLoop({
    win,
    isRunning: () => !paused && Boolean(sim),
    onStep: () => {
      sim.step(LIVE_STEP_DT);
      presenter.refreshFrame();
    },
  });

  const updateHash = () => {
    win.history.replaceState(null, "", hashFromState(state));
  };

  const buildScene = () => {
    sim?.free();
    presenter.reset();
    sim = surf.scene(state.preset);
    configureSceneFromState(sim, state);
    syncControls(doc, state, paused);
    syncInputs(doc, state);
  };

  const finishReady = () => {
    loop.schedule();
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
    onSceneReady?.();
  };

  const rebuild = () => {
    buildScene();
    presenter.refreshFrame();
    finishReady();
  };

  const bootInitial = (timer = null) =>
    runInitialBoot({
      buildScene,
      prepareCurrentFrame: presenter.prepareCurrentFrame,
      presentCurrentFrame: presenter.presentCurrentFrame,
      exec,
      finishReady,
      timer,
    });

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
    refreshFrame: presenter.refreshFrame,
    clearStepTimer: loop.clear,
    scheduleNextStep: loop.schedule,
  });

  bindControls(doc, handlers);

  const dropDyeAtClientPoint = (clientX, clientY) => {
    if (!sim) return false;
    const pt = mapClientPointToCanvas(canvas, clientX, clientY);
    if (!pt) return false;
    const hit = sim.dropDyeAtPixel(pt.px, pt.py, canvas.width, canvas.height);
    if (hit) {
      state = { ...state, dye: true };
      presenter.refreshFrame();
    }
    return hit;
  };

  return {
    bootInitial,
    rebuild,
    draw: presenter.draw,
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
      loop.clear();
      sim?.free();
      sim = null;
    },
  };
}
