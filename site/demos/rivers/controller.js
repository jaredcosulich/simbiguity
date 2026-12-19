// controller.js — stateful WebGL2/WASM loop and UI controller for the 3D Rivers demo.

import { copyForScene } from "./copy.js";
import { readoutTextFor } from "./format.js";
import { createRiversGpuBridge } from "./gpu-compute.js";
import { renderProfileCanvas } from "./render.js";
import { hashFromState, stateFromHash } from "./state.js";
import { flushAndAwaitFence } from "../../js/gl-pace.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";

/** Fixed shallow-water physics step size (seconds). */
export const STEP_DT = 0.06;

/** Target wall-clock cadence between automatic 3D animation steps (ms). */
export const LIVE_STEP_INTERVAL_MS = 140;

/** Uploads all dynamic PBR textures owned by `api` to `exec`, preserving any GPU-compute bound texture slot. */
export function uploadSceneTextures(api, exec) {
  for (const t of api.textures()) {
    if (exec.hasExternalTexture?.(t.id)) continue;
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

/** Uploads meshes and textures whenever `api.meshVersion()` advances. */
export function syncSceneAssets(api, exec, uploadedVersion) {
  const version = api.meshVersion();
  if (version !== uploadedVersion) {
    for (const m of api.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    uploadSceneTextures(api, exec);
    return version;
  }
  return uploadedVersion;
}

/** Computes backed WebGL2 canvas pixel dimensions clamped to `[320x240 .. DPR<=2]`. */
export function computeCanvasDims(canvas, dpr = 1) {
  const scale = Math.min(Number.isFinite(dpr) && dpr > 0 ? dpr : 1, 2);
  const width = Math.max(320, Math.round((canvas?.clientWidth || 640) * scale));
  const height = Math.max(240, Math.round((canvas?.clientHeight || 480) * scale));
  return [width, height];
}

/** Maps a client-space click onto backing canvas pixels and invokes `api.clickTerrain`. */
function pickTerrainHit(canvas, api, clientX, clientY) {
  const rect = canvas.getBoundingClientRect?.();
  if (!rect || rect.width <= 0 || rect.height <= 0) return null;
  const px = ((clientX - rect.left) / rect.width) * canvas.width;
  const py = ((clientY - rect.top) / rect.height) * canvas.height;
  return api.clickTerrain(px, py, canvas.width, canvas.height);
}

function buildControlHandlers(ctx) {
  return {
    onRestart: () => ctx.build(),
    onBreachDam: () => {
      ctx.updateState({ damBreak: true }, ctx.api.breachDam());
    },
    onToggleWeir: (dropped) => {
      const weirHeight = dropped ? 0.55 : 0;
      ctx.updateState({ weirHeight }, ctx.api.setWeir(weirHeight));
    },
    onRain: (rain) => {
      ctx.updateState({ rain }, ctx.api.setRain(rain));
    },
    onManning: (manningN) => {
      ctx.updateState({ manningN }, ctx.api.setManning(manningN));
    },
    onOverlay: (overlay) => {
      ctx.api.setOverlay(overlay);
      ctx.updateState({ overlay }, ctx.getSnapshot());
    },
    onArrows: (arrows) => {
      ctx.updateState({ arrows }, ctx.getSnapshot());
    },
  };
}

function scenePatchForTab(scene) {
  const defaults = copyForScene(scene).defaults;
  return {
    scene,
    manningN: defaults.manningN,
    rain: defaults.rain,
    damBreak: defaults.damBreak,
    weirHeight: defaults.weirHeight,
    overlay: scene === "weir" ? "froude" : "depth",
    warm: 0,
  };
}

function renderRiverViewport({ canvas, profileCanvas, api, exec, snapshot, uploadedVersion, dpr, readouts, lastStepMs, gpuBridge }) {
  const [w, h] = computeCanvasDims(canvas, dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  const nextVersion = syncSceneAssets(api, exec, uploadedVersion);
  const words = api.renderFrame(w, h);
  const finish = () => {
    readouts.show(readoutTextFor(snapshot.readouts, lastStepMs));
    gpuBridge.updateBadge(snapshot, lastStepMs);
    if (profileCanvas) renderProfileCanvas(profileCanvas, snapshot);
    return nextVersion;
  };
  if (words.length > 0 && typeof exec.executePaced === "function") {
    return exec.executePaced(words).then(async () => {
      if (exec.gl) await flushAndAwaitFence(exec.gl);
      return finish();
    });
  }
  if (words.length > 0) exec.execute(words, w, h, 1.0);
  return finish();
}

function createWarmedRiverSnapshot(api, state) {
  let snap = api.createScene({
    scene: state.scene,
    manningN: state.manningN,
    rainMmHr: state.rain,
    damBroken: state.damBreak,
    weirHeight: state.weirHeight,
  });
  api.setOverlay(state.overlay);
  if (state.warm > 0) {
    snap = api.step(Math.max(1, Math.round(state.warm / STEP_DT)), STEP_DT);
  }
  return snap;
}

/**
 * Creates the stateful 3D Rivers controller managing the WASM scene, GPU
 * mesh/texture uploads, interactive controls, and live animation stepping.
 */
export function createRiversController({
  canvas,
  profileCanvas = null,
  api,
  exec,
  gpuCtx = null,
  doc = document,
  win = window,
}) {
  let state = stateFromHash(win.location.hash);
  let snapshot = null;
  let lastStepMs = null;
  let uploadedVersion = -1;
  let stepTimer = null;
  let buildGen = 0;
  let stepInFlight = false;
  const isPaced = typeof exec.executePaced === "function";
  const statusEl = doc.getElementById?.("status") ?? null;
  const yieldTurn = () => new Promise((r) => setTimeout(r, 0));

  const gpuBridge = createRiversGpuBridge({
    doc,
    win,
    exec,
    gpuCtx,
    onAfterSync: (reSync = false) => {
      if (reSync) gpuBridge.syncFromSnapshot(snapshot, state, lastStepMs);
      else draw();
    },
    onCpuSelected: () => {
      uploadedVersion = -1;
      gpuBridge.updateBadge(snapshot, lastStepMs);
      draw();
    },
  });

  const tabs = new Tabs((scene) => go(scenePatchForTab(scene)));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();
  const syncUrl = () => win.history.replaceState(null, "", hashFromState(state));

  const draw = () => {
    if (!snapshot) return undefined;
    const out = renderRiverViewport({
      canvas,
      profileCanvas,
      api,
      exec,
      snapshot,
      uploadedVersion,
      dpr: win.devicePixelRatio,
      readouts,
      lastStepMs,
      gpuBridge,
    });
    if (out && typeof out.then === "function") {
      return out.then((v) => {
        uploadedVersion = v;
        return v;
      });
    }
    uploadedVersion = out;
    return out;
  };

  const updateState = (patch, nextSnapshot) => {
    state = { ...state, ...patch };
    snapshot = nextSnapshot;
    syncUrl();
    draw();
  };

  const clearStepTimer = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const controls = new Controls(
    buildControlHandlers({
      api,
      build: () => build(),
      updateState,
      getSnapshot: () => snapshot,
    }),
  );

  const runOneStep = () => {
    stepTimer = null;
    if (controls.paused || !snapshot || stepInFlight) return;
    const gen = buildGen;
    const t0 = performance.now();
    snapshot = api.step(2, STEP_DT);
    gpuBridge.stepWithSnapshot(snapshot, state, STEP_DT);
    lastStepMs = (performance.now() - t0) / 2;
    if (!isPaced) {
      draw();
      if (!controls.paused) {
        stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
      }
      return;
    }
    stepInFlight = true;
    void Promise.resolve(draw())
      .then(() => yieldTurn())
      .finally(() => {
        stepInFlight = false;
        if (gen === buildGen && !controls.paused && snapshot) {
          stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
        }
      });
  };

  const scheduleNextStep = () => {
    clearStepTimer();
    if (!controls.paused && snapshot) {
      stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
    }
  };

  const build = () => {
    buildGen += 1;
    const gen = buildGen;
    clearStepTimer();
    if (doc.body?.dataset) doc.body.dataset.ready = "false";
    if (isPaced && statusEl) statusEl.textContent = "Loading…";
    uploadedVersion = -1;
    const t0 = performance.now();
    snapshot = createWarmedRiverSnapshot(api, state);
    lastStepMs = performance.now() - t0;
    tabs.show(state.scene);
    sceneCopy.show(state.scene);
    controls.sync(state);
    if (!isPaced) {
      draw();
      gpuBridge.syncFromSnapshot(snapshot, state, lastStepMs);
      scheduleNextStep();
      if (doc.body?.dataset) doc.body.dataset.ready = "true";
      return;
    }
    void Promise.resolve(draw()).then(() => {
      if (gen !== buildGen) return;
      if (statusEl) statusEl.textContent = "";
      gpuBridge.syncFromSnapshot(snapshot, state, lastStepMs);
      scheduleNextStep();
      if (doc.body?.dataset) doc.body.dataset.ready = "true";
    });
  };

  const go = (next) => {
    state = { ...state, ...next };
    syncUrl();
    build();
  };

  const handleTerrainClick = (clientX, clientY) => {
    if (!snapshot) return false;
    const hitSnapshot = pickTerrainHit(canvas, api, clientX, clientY);
    if (!hitSnapshot) return false;
    const patch = state.scene === "dam-break" && !state.damBreak ? { damBreak: true } : {};
    if (patch.damBreak) controls.setDamBroken(true);
    updateState(patch, hitSnapshot);
    return true;
  };

  return {
    build,
    draw,
    go,
    handleTerrainClick,
    getState: () => ({ ...state, paused: controls.paused }),
    getSnapshot: () => snapshot,
    applyHash: (hash) => {
      state = stateFromHash(hash);
      build();
    },
    dispose: () => {
      buildGen += 1;
      clearStepTimer();
      gpuBridge.dispose();
    },
  };
}
