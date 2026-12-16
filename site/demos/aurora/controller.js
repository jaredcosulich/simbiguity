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

/** Uploads every mesh and texture when `sim.meshVersion()` advances. */
export function syncSceneGpuResources(sim, exec, uploadedVersion) {
  const v = sim.meshVersion();
  if (v !== uploadedVersion) {
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    for (const t of sim.textures()) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
    return v;
  }
  return uploadedVersion;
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
  let stepTimer = null;

  const stopTimer = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const draw = () => {
    if (!sim) return;
    uploadedVersion = syncSceneGpuResources(sim, exec, uploadedVersion);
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
