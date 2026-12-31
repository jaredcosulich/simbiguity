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
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;
  let uploadedResources = { meshes: new Map(), textures: new Map() };
  let stepTimer = null;

  const stopTimer = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const draw = () => {
    if (!sim) return;
    uploadedVersion = syncSceneGpuResources(sim, exec, uploadedVersion, uploadedResources);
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

  const startTimer = () => {
    scheduleNextTick();
  };

  const rebuild = () => {
    stopTimer();
    if (sim) sim.free();
    sim = aurora.scene(state.preset);
    sim.setParams(state.kp, state.e0);
    if (state.t > 0) {
      sim.step(state.t);
    }
    if (state.cam) {
      const [yawDeg, pitchDeg, dist] = state.cam;
      sim.setCamera((yawDeg * Math.PI) / 180, (pitchDeg * Math.PI) / 180, dist);
    }
    uploadedVersion = -1;
    uploadedResources = { meshes: new Map(), textures: new Map() };
    paused = state.still;
    syncControls(doc, state, paused);
    syncInputs(doc, state);
    draw();
    startTimer();
  };

  const go = (patch) => {
    state = { ...state, ...patch };
    const nextHash = hashFromState(state);
    if (win.location.hash !== nextHash) {
      win.history.replaceState(null, "", nextHash);
    }
    rebuild();
  };

  bindControls(doc, {
    onPreset: (preset) => {
      const info = PRESET_INFO[preset] || PRESET_INFO.quiet;
      go({
        preset,
        kp: info.defaultKp,
        e0: info.defaultE0,
        t: 0,
        still: paused,
        cam: null,
      });
    },
    onKp: (kp) => {
      state = { ...state, kp };
      if (sim) sim.setParams(state.kp, state.e0);
      syncControls(doc, state, paused);
      draw();
    },
    onE0: (e0) => {
      state = { ...state, e0 };
      if (sim) sim.setParams(state.kp, state.e0);
      syncControls(doc, state, paused);
      draw();
    },
    onSubstorm: () => {
      if (!sim) return;
      sim.triggerSubstorm(1.8);
      sim.step(0.15);
      draw();
    },
    onTogglePause: () => {
      paused = !paused;
      state = { ...state, still: paused };
      syncControls(doc, state, paused);
      if (paused) stopTimer();
      else startTimer();
    },
    onRestart: () => {
      const info = PRESET_INFO[state.preset] || PRESET_INFO.quiet;
      go({
        kp: info.defaultKp,
        e0: info.defaultE0,
        t: 0,
        still: false,
        cam: null,
      });
    },
  });

  const applyHash = (hash) => {
    state = stateFromHash(hash);
    rebuild();
  };

  return {
    getSim: () => sim,
    draw,
    rebuild,
    applyHash,
  };
}
