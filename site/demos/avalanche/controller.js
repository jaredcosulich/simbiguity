// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D alpine avalanche & granular debris flow showcase.

import { uploadSceneTexturesPreservingAtlas } from "../../js/terrain-atlas-stream.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { drawProfileChart } from "./profile-chart.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

/** Live stepping cadence (ms) keeping software WebGL responsive. */
export const LIVE_STEP_INTERVAL_MS = 340;

/** Simulated seconds advanced per live tick. */
export const LIVE_STEP_SECONDS = 0.55;

/** Uploads every texture owned by `sim` to the WebGL2 executor. */
export function uploadSceneTextures(sim, exec) {
  uploadSceneTexturesPreservingAtlas(sim, exec);
}

/** Uploads dynamic meshes when `sim.meshVersion()` advances, returning the latest version. */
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

/** Uploads meshes and dynamic terrain texture whenever `sim.meshVersion()` advances. */
export function syncSceneVisuals(sim, exec, uploadedVersion) {
  const v = syncSceneMeshes(sim, exec, uploadedVersion);
  if (v !== uploadedVersion) {
    uploadSceneTextures(sim, exec);
  }
  return v;
}

function buildHandlers(ctx) {
  return {
    onPreset: (preset) => {
      const info = PRESET_INFO[preset] || PRESET_INFO.dry;
      ctx.go({
        preset,
        mu: info.defaultMu,
        xi: info.defaultXi,
        slab: info.defaultSlab,
        entrainment: info.defaultEntrainment,
        t: info.defaultWarmup,
        clickMode: info.defaultClickMode,
        still: ctx.isPaused(),
        cam: null,
      });
    },
    onTriggerCrown: () => {
      ctx.getSim()?.triggerSlab(96.0, 256.0);
      ctx.refreshFrame();
    },
    onAddBerm: () => {
      ctx.getSim()?.placeBerm(318.0, 256.0);
      ctx.refreshFrame();
    },
    onToggleClickMode: () => {
      const s = ctx.getState();
      const next = { ...s, clickMode: s.clickMode === "berm" ? "slab" : "berm" };
      ctx.setState(next);
      syncControls(ctx.doc, next, ctx.isPaused());
    },
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => {
      const info = PRESET_INFO[ctx.getState().preset] || PRESET_INFO.dry;
      ctx.go({
        mu: info.defaultMu,
        xi: info.defaultXi,
        slab: info.defaultSlab,
        entrainment: info.defaultEntrainment,
        t: 0.5,
        still: false,
      });
    },
    onMu: (mu) => {
      const s = { ...ctx.getState(), mu };
      ctx.setState(s);
      ctx.getSim()?.setParams(s.mu, s.xi, s.slab, s.entrainment);
      syncInputs(ctx.doc, s);
      ctx.refreshFrame();
    },
    onXi: (xi) => {
      const s = { ...ctx.getState(), xi };
      ctx.setState(s);
      ctx.getSim()?.setParams(s.mu, s.xi, s.slab, s.entrainment);
      syncInputs(ctx.doc, s);
      ctx.refreshFrame();
    },
    onSlab: (slab) => {
      const s = { ...ctx.getState(), slab };
      ctx.setState(s);
      ctx.getSim()?.setParams(s.mu, s.xi, s.slab, s.entrainment);
      syncInputs(ctx.doc, s);
      ctx.refreshFrame();
    },
    onEntrainment: (entrainment) => {
      const s = { ...ctx.getState(), entrainment };
      ctx.setState(s);
      ctx.getSim()?.setParams(s.mu, s.xi, s.slab, s.entrainment);
      ctx.refreshFrame();
    },
  };
}

/**
 * Creates the controller managing the active `AvalancheScene`, GPU mesh/texture
 * synchronization, 3D ray-pick clicks, live stepping timer, and DOM bindings.
 */
export function createAvalancheController({
  canvas,
  chartCanvas,
  avalanche,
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
    uploadedTextureVersion = syncSceneTextures(sim, exec, uploadedTextureVersion);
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

  const stopTimer = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const startTimer = () => {
    stopTimer();
    if (paused) return;
    const schedule = () => {
      stepTimer = win.setTimeout(() => {
        stepTimer = null;
        if (!sim || paused) return;
        sim.step(LIVE_STEP_SECONDS);
        draw();
        if (!paused) schedule();
      }, LIVE_STEP_INTERVAL_MS);
    };
    schedule();
  };

  const rebuild = () => {
    stopTimer();
    sim?.free();
    sim = avalanche.scene(state.preset, state.slab, 0.0);
    sim.setParams(state.mu, state.xi, state.slab, state.entrainment);
    if (state.t > 0.0) {
      sim.step(state.t);
    }
    if (state.cam) {
      sim.setCamera(state.cam[0], state.cam[1], state.cam[2]);
    }
    uploadedVersion = -1;
    uploadedTextureVersion = -1;
    paused = state.still;
    syncControls(doc, state, paused);
    syncInputs(doc, state);
    draw();
    startTimer();
  };

  const go = (patch) => {
    state = { ...state, ...patch };
    win.history?.replaceState?.(null, "", hashFromState(state));
    rebuild();
  };

  const togglePause = () => {
    paused = !paused;
    state = { ...state, still: paused };
    syncControls(doc, state, paused);
    if (paused) stopTimer();
    else startTimer();
  };

  const handleCanvasClick = (clientX, clientY) => {
    if (!sim) return false;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return false;
    const dpr = canvas.width / rect.width;
    const px = (clientX - rect.left) * dpr;
    const py = (clientY - rect.top) * dpr;
    const hit = sim.click(px, py, canvas.width, canvas.height, state.clickMode);
    if (hit) draw();
    return hit;
  };

  const applyHash = (hash) => {
    state = stateFromHash(hash);
    rebuild();
  };

  bindControls(
    doc,
    buildHandlers({
      doc,
      go,
      togglePause,
      refreshFrame: draw,
      getSim: () => sim,
      getState: () => state,
      setState: (s) => {
        state = s;
      },
      isPaused: () => paused,
    }),
  );

  return {
    draw,
    rebuild,
    applyHash,
    togglePause,
    handleCanvasClick,
    getSim: () => sim,
    getState: () => state,
    dispose: () => {
      stopTimer();
      sim?.free();
      sim = null;
    },
  };
}
