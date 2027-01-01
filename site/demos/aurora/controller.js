// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D Polar Aurora & Magnetospheric Curtains showcase.

import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { drawProfileChart } from "./profile-chart.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

/** Live animation cadence (ms) keeping software WebGL smooth & responsive. */
export const LIVE_STEP_INTERVAL_MS = 350;

/** Simulated seconds advanced per live tick. */
export const LIVE_STEP_SECONDS = 0.16;

/**
 * Uploads only meshes whose per-id version advanced since the last sync,
 * falling back to uploading all meshes when per-id version queries are absent.
 */
function syncDirtyMeshes(sim, exec, uploadedMeshes) {
  const hasMeshVersions = Boolean(
    uploadedMeshes
    && typeof sim.meshVersionAt === "function"
    && typeof sim.meshCount === "function"
    && typeof sim.mesh === "function",
  );
  if (!hasMeshVersions) {
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    return;
  }
  const count = sim.meshCount();
  for (let id = 0; id < count; id++) {
    const mv = sim.meshVersionAt(id);
    if (uploadedMeshes.get(id) === mv) continue;
    const m = sim.mesh(id);
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    uploadedMeshes.set(id, mv);
  }
}

/**
 * Uploads only textures whose per-id version advanced since the last sync,
 * falling back to uploading all textures when per-id version queries are absent.
 */
function syncDirtyTextures(sim, exec, uploadedTextures) {
  const hasTexVersions = Boolean(
    uploadedTextures
    && typeof sim.textureVersion === "function"
    && typeof sim.textureCount === "function"
    && typeof sim.texture === "function",
  );
  if (!hasTexVersions) {
    for (const t of sim.textures()) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
    return;
  }
  const count = sim.textureCount();
  for (let id = 0; id < count; id++) {
    const tv = sim.textureVersion(id);
    if (uploadedTextures.get(id) === tv) continue;
    const t = sim.texture(id);
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    uploadedTextures.set(id, tv);
  }
}

/**
 * Uploads only dirty meshes and textures when `sim.meshVersion()` advances.
 * When `uploadedResources` (`{ meshes: Map, textures: Map }`) is provided and
 * `sim` exposes per-id version queries, static meshes and unchanged textures
 * are skipped without copying their buffers out of WASM memory.
 */
export function syncSceneGpuResources(sim, exec, uploadedVersion, uploadedResources = null) {
  const v = sim.meshVersion();
  if (v === uploadedVersion) {
    return uploadedVersion;
  }
  syncDirtyMeshes(sim, exec, uploadedResources?.meshes ?? null);
  syncDirtyTextures(sim, exec, uploadedResources?.textures ?? null);
  return v;
}

/**
 * Applies non-default `(kp, e0)` overrides, initial simulation advance `state.t`,
 * and camera framing `state.cam` to a freshly constructed scene, skipping
 * `setParams` when `(kp, e0)` already match the preset's defaults.
 */
export function applyStateToScene(sim, state) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO.quiet;
  if (state.kp !== info.defaultKp || state.e0 !== info.defaultE0) {
    sim.setParams(state.kp, state.e0);
  }
  if (state.t > 0) {
    sim.step(state.t);
  }
  if (state.cam) {
    const [yawDeg, pitchDeg, dist] = state.cam;
    sim.setCamera((yawDeg * Math.PI) / 180, (pitchDeg * Math.PI) / 180, dist);
  }
}

/**
 * Updates GPU resource version maps across a scene switch. Between two fjord
 * presets, static fjord meshes (0: terrain, 1: water, 2: star) and static
 * textures (0: terrain albedo, 2: water normal) are identical and stay cached,
 * while dynamic curtain meshes (>= 3) and dynamic water/curtain textures (1, 3)
 * are invalidated so only dynamic assets re-upload.
 */
export function resetUploadedResourcesForPresetSwitch(
  uploadedResources,
  prevWasFjord,
  nextIsFjord,
) {
  if (prevWasFjord && nextIsFjord && uploadedResources?.meshes && uploadedResources?.textures) {
    for (const id of Array.from(uploadedResources.meshes.keys())) {
      if (id >= 3) uploadedResources.meshes.delete(id);
    }
    uploadedResources.textures.delete(1);
    uploadedResources.textures.delete(3);
    return uploadedResources;
  }
  return { meshes: new Map(), textures: new Map() };
}

function createControlHandlers(ctx) {
  return {
    onPreset: (preset) => {
      const info = PRESET_INFO[preset] || PRESET_INFO.quiet;
      ctx.go({
        preset,
        kp: info.defaultKp,
        e0: info.defaultE0,
        t: 0,
        still: ctx.isPaused(),
        cam: null,
      });
    },
    onKp: (kp) => {
      const next = ctx.patchState({ kp });
      const sim = ctx.getSim();
      if (sim) sim.setParams(next.kp, next.e0);
      ctx.syncUiAndDraw();
    },
    onE0: (e0) => {
      const next = ctx.patchState({ e0 });
      const sim = ctx.getSim();
      if (sim) sim.setParams(next.kp, next.e0);
      ctx.syncUiAndDraw();
    },
    onSubstorm: () => {
      const sim = ctx.getSim();
      if (!sim) return;
      sim.triggerSubstorm(1.8);
      sim.step(0.15);
      ctx.draw();
    },
    onTogglePause: () => {
      const nextPaused = !ctx.isPaused();
      ctx.setPaused(nextPaused);
      ctx.patchState({ still: nextPaused });
      ctx.syncUi();
      if (nextPaused) ctx.stopTimer();
      else ctx.startTimer();
    },
    onRestart: () => {
      const info = PRESET_INFO[ctx.getState().preset] || PRESET_INFO.quiet;
      ctx.go({
        kp: info.defaultKp,
        e0: info.defaultE0,
        t: 0,
        still: false,
        cam: null,
      });
    },
  };
}

/**
 * Creates the controller managing the active `AuroraScene`, GPU mesh/texture
 * synchronization, live stepping timer, and DOM control bindings.
 */
export function createAuroraController({
  canvas,
  chartCanvas,
  aurora,
  exec,
  doc = document,
  win = window,
  onSceneReady = null,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let activePreset = null;
  let paused = state.still;
  let uploadedVersion = -1;
  let uploadedResources = { meshes: new Map(), textures: new Map() };
  let stepTimer = null;

  const isFjordPreset = (preset) => preset !== "dipole";

  const stopTimer = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const prepareFrame = () => {
    if (!sim) return null;
    uploadedVersion = syncSceneGpuResources(sim, exec, uploadedVersion, uploadedResources);
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, win.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return { words: sim.frame(w, h), readouts: sim.readouts() };
  };

  const presentFrame = (prepared) => {
    if (!prepared) return;
    exec.execute(prepared.words);
    writeReadouts(doc, prepared.readouts);
    drawProfileChart(chartCanvas, prepared.readouts);
  };

  const draw = () => presentFrame(prepareFrame());

  const scheduleNextTick = () => {
    stopTimer();
    if (paused || !sim) return;
    stepTimer = win.setTimeout(() => {
      stepTimer = null;
      if (!sim || paused) return;
      sim.step(LIVE_STEP_SECONDS);
      draw();
      scheduleNextTick();
    }, LIVE_STEP_INTERVAL_MS);
  };

  const buildScene = () => {
    stopTimer();
    const prevWasFjord = activePreset !== null && isFjordPreset(activePreset);
    const nextIsFjord = isFjordPreset(state.preset);
    if (sim) sim.free();
    sim = aurora.scene(state.preset);
    activePreset = state.preset;
    applyStateToScene(sim, state);
    uploadedVersion = -1;
    uploadedResources = resetUploadedResourcesForPresetSwitch(
      uploadedResources,
      prevWasFjord,
      nextIsFjord,
    );
    paused = state.still;
    syncControls(doc, state, paused);
    syncInputs(doc, state);
  };

  const rebuild = () => {
    buildScene();
    draw();
    scheduleNextTick();
  };

  const bootInitial = async () => {
    buildScene();
    const prepared = prepareFrame();
    if (typeof exec?.waitForPrewarm === "function") {
      await exec.waitForPrewarm();
    }
    presentFrame(prepared);
    onSceneReady?.();
    scheduleNextTick();
  };

  const go = (patch) => {
    state = { ...state, ...patch };
    const nextHash = hashFromState(state);
    if (win.location.hash !== nextHash) {
      win.history.replaceState(null, "", nextHash);
    }
    rebuild();
  };

  bindControls(
    doc,
    createControlHandlers({
      getState: () => state,
      getSim: () => sim,
      isPaused: () => paused,
      setPaused: (v) => {
        paused = v;
      },
      patchState: (patch) => {
        state = { ...state, ...patch };
        return state;
      },
      go,
      draw,
      syncUi: () => syncControls(doc, state, paused),
      syncUiAndDraw: () => {
        syncControls(doc, state, paused);
        draw();
      },
      stopTimer,
      startTimer: scheduleNextTick,
    }),
  );

  const applyHash = (hash) => {
    state = stateFromHash(hash);
    rebuild();
  };

  return {
    getSim: () => sim,
    draw,
    rebuild,
    bootInitial,
    applyHash,
  };
}
