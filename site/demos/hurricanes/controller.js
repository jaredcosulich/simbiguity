// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D Hurricanes showcase.

import { CAMERA_MODES, PRESETS } from "../../js/engines/hurricanes.js";
import { uploadSceneTexturesPreservingAtlas } from "../../js/terrain-atlas-stream.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { drawProfileChart } from "./profile-chart.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

/** Live stepping cadence (ms) so software WebGL remains responsive. */
export const LIVE_STEP_INTERVAL_MS = 280;

/** Simulated hours advanced per live tick. */
export const LIVE_STEP_HOURS = 0.45;

/** Uploads all meshes owned by `sim` when `meshVersion()` advances. */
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

/** Uploads all dynamic 2D textures owned by `sim` when `textureVersion()` advances. */
export function syncSceneTextures(sim, exec, uploadedVersion) {
  const v = sim.textureVersion();
  if (v !== uploadedVersion) {
    uploadSceneTexturesPreservingAtlas(sim, exec);
    return v;
  }
  return uploadedVersion;
}

/** Uploads the 3D Perlin–Worley cloud noise volume to slot 0 (tileable). */
export function uploadCloudVolume(sim, exec) {
  const vol = sim.cloudVolume();
  if (vol) {
    exec.uploadVolume(0, vol.size, vol.size, vol.size, vol.data, true);
  }
}

function buildControlHandlers(ctx) {
  return {
    onPreset: (preset) => {
      const info = PRESET_INFO[preset] || PRESET_INFO.orbit;
      ctx.go({
        preset,
        sst: info.defaultSst,
        outflow: info.defaultOutflow,
        lat: info.defaultLat,
        speed: info.defaultSpeed,
        view: info.defaultView,
        landfall: info.defaultLandfall,
        hours: info.defaultHours,
        still: false,
      });
    },
    onStepHours: (hours) => {
      ctx.getSim()?.step(hours);
      ctx.refreshFrame();
    },
    onToggleView: () => {
      const state = ctx.getState();
      const view = state.view === "eye" ? "orbit" : "eye";
      const nextState = { ...state, view };
      ctx.setState(nextState);
      ctx.getSim()?.setCameraMode(CAMERA_MODES[view]);
      syncControls(ctx.doc, nextState, ctx.isPaused());
      ctx.refreshFrame();
    },
    onSteerAshore: () => {
      const state = ctx.getState();
      const landfall = !state.landfall;
      const nextState = { ...state, landfall, speed: landfall ? 7.5 : 4.5 };
      ctx.setState(nextState);
      ctx.getSim()?.setLandfall(landfall);
      syncControls(ctx.doc, nextState, ctx.isPaused());
      ctx.refreshFrame();
    },
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => {
      const info = PRESET_INFO[ctx.getState().preset] || PRESET_INFO.orbit;
      ctx.go({
        sst: info.defaultSst,
        outflow: info.defaultOutflow,
        lat: info.defaultLat,
        speed: info.defaultSpeed,
        view: info.defaultView,
        landfall: info.defaultLandfall,
        hours: info.defaultHours,
        still: false,
      });
    },
    onSst: (sst) => {
      const state = { ...ctx.getState(), sst };
      ctx.setState(state);
      ctx.getSim()?.setSst(sst);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
    onOutflow: (outflow) => {
      const state = { ...ctx.getState(), outflow };
      ctx.setState(state);
      ctx.getSim()?.setOutflow(outflow);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
    onLatitude: (lat) => {
      const state = { ...ctx.getState(), lat };
      ctx.setState(state);
      ctx.getSim()?.setLatitude(lat);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
    onSpeed: (speed) => {
      const state = { ...ctx.getState(), speed };
      ctx.setState(state);
      const steerY = state.lat < 0 ? -0.1 * speed : 0.1 * speed;
      ctx.getSim()?.setTrack(speed, steerY);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
  };
}

/**
 * Creates the stateful controller managing `HurricaneScene`, WebGL2 resource
 * uploads, live animation stepping, and DOM controls.
 */
export function createHurricaneController({
  canvas,
  chartCanvas,
  hurricanes,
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
    uploadedTexVersion = syncSceneTextures(sim, exec, uploadedTexVersion);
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

  const stopLoop = () => {
    if (stepTimer !== null) {
      win.clearInterval(stepTimer);
      stepTimer = null;
    }
  };

  const startLoop = () => {
    stopLoop();
    if (paused) return;
    stepTimer = win.setInterval(() => {
      if (!sim || paused) return;
      sim.step(LIVE_STEP_HOURS);
      draw();
    }, LIVE_STEP_INTERVAL_MS);
  };

  const applyStateToSim = (s) => {
    const info = PRESET_INFO[s.preset] || PRESET_INFO.orbit;
    if (Math.abs(s.sst - info.defaultSst) > 0.05) sim.setSst(s.sst);
    if (Math.abs(s.outflow - info.defaultOutflow) > 0.05) sim.setOutflow(s.outflow);
    if (Math.abs(s.lat - info.defaultLat) > 0.05) sim.setLatitude(s.lat);
    if (Math.abs(s.speed - info.defaultSpeed) > 0.05) {
      const steerY = s.lat < 0 ? -0.1 * s.speed : 0.1 * s.speed;
      sim.setTrack(s.speed, steerY);
    }
    if (s.landfall && !info.defaultLandfall) sim.setLandfall(true);
    sim.setCameraMode(CAMERA_MODES[s.view] ?? CAMERA_MODES.orbit);
    if (s.hours > 0) sim.step(s.hours);
  };

  const rebuild = () => {
    stopLoop();
    if (!sim) {
      sim = hurricanes.scene(PRESETS[state.preset] ?? PRESETS.orbit);
      uploadCloudVolume(sim, exec);
    } else {
      sim.setPreset(PRESETS[state.preset] ?? PRESETS.orbit);
    }
    applyStateToSim(state);
    uploadedMeshVersion = -1;
    uploadedTexVersion = -1;
    paused = state.still;
    syncControls(doc, state, paused);
    draw();
    startLoop();
  };

  const go = (patch) => {
    state = { ...state, ...patch };
    const nextHash = hashFromState(state);
    if (win.location.hash !== nextHash) {
      win.history?.replaceState?.(null, "", nextHash);
    }
    rebuild();
  };

  const applyHash = (hash) => {
    state = stateFromHash(hash);
    rebuild();
  };

  const togglePause = () => {
    paused = !paused;
    syncControls(doc, state, paused);
    if (paused) stopLoop();
    else startLoop();
  };

  const ctx = {
    doc,
    getSim: () => sim,
    getState: () => state,
    setState: (s) => {
      state = s;
      const nextHash = hashFromState(state);
      if (win.location.hash !== nextHash) {
        win.history?.replaceState?.(null, "", nextHash);
      }
    },
    isPaused: () => paused,
    go,
    togglePause,
    refreshFrame: draw,
  };

  bindControls(doc, buildControlHandlers(ctx));

  return {
    getSim: () => sim,
    getState: () => state,
    draw,
    rebuild,
    applyHash,
    stopLoop,
  };
}
