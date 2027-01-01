// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D Frozen Lake & Polar Sea showcase.

import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { drawProfileChart } from "./profile-chart.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

/** Live animation cadence (ms) so software WebGL stays responsive. */
export const LIVE_STEP_INTERVAL_MS = 420;

/** Base simulated days advanced per live tick at speed = 1×. */
export const LIVE_STEP_DAYS = 0.35;

/** Uploads every texture owned by `sim` to the WebGL2 executor. */
export function uploadSceneTextures(sim, exec) {
  for (const t of sim.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

/** Uploads scene textures only when `sim.textureVersion()` advances. */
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

/** Uploads meshes when `sim.meshVersion()` advances, returning the latest version. */
export function syncSceneMeshes(sim, exec, uploadedVersion) {
  const v = sim.meshVersion();
  if (v !== uploadedVersion) {
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, null, m.skin ?? null);
    }
    return v;
  }
  return uploadedVersion;
}

function buildControlHandlers(ctx) {
  return {
    onPreset: (preset) => {
      const info = PRESET_INFO[preset] || PRESET_INFO["black-ice"];
      ctx.go({
        preset,
        temp: info.defaultTemp,
        wind: info.defaultWind,
        snow: info.defaultSnow,
        salinity: info.defaultSalinity,
        load: info.defaultLoad,
        thickness: info.defaultThickness,
        snowDepth: null,
        days: 0,
        still: ctx.isPaused(),
      });
    },
    onStepDays: (days) => {
      ctx.getSim().advance(days);
      ctx.refreshFrame();
    },
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => {
      const info = PRESET_INFO[ctx.getState().preset] || PRESET_INFO["black-ice"];
      ctx.go({
        temp: info.defaultTemp,
        wind: info.defaultWind,
        snow: info.defaultSnow,
        salinity: info.defaultSalinity,
        load: info.defaultLoad,
        thickness: info.defaultThickness,
        snowDepth: null,
        days: 0,
        still: false,
      });
    },
    onTemp: (temp) => {
      const state = { ...ctx.getState(), temp };
      ctx.setState(state);
      ctx.getSim().setWeather(state.temp, state.wind, state.snow / 100);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
    onWind: (wind) => {
      const state = { ...ctx.getState(), wind };
      ctx.setState(state);
      ctx.getSim().setWeather(state.temp, state.wind, state.snow / 100);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
    onWindDirection: (wind) => {
      const state = { ...ctx.getState(), wind };
      ctx.setState(state);
      ctx.getSim().setWeather(state.temp, state.wind, state.snow / 100);
      ctx.getSim().advance(1.5);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
    onSnow: (snow) => {
      const state = { ...ctx.getState(), snow };
      ctx.setState(state);
      ctx.getSim().setWeather(state.temp, state.wind, state.snow / 100);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
    onSalinity: (salinity) => {
      const state = { ...ctx.getState(), salinity };
      ctx.setState(state);
      ctx.getSim().setSalinity(state.salinity);
      syncControls(ctx.doc, state, ctx.isPaused());
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
    onThickness: (thickness) => {
      const state = { ...ctx.getState(), thickness };
      ctx.setState(state);
      ctx.getSim().setThicknessCm(thickness);
      syncInputs(ctx.doc, state, thickness);
      ctx.refreshFrame();
    },
    onSpeed: (speed) => {
      const state = { ...ctx.getState(), speed };
      ctx.setState(state);
      syncInputs(ctx.doc, state);
    },
    onLoad: (load) => {
      const state = { ...ctx.getState(), load };
      ctx.setState(state);
      ctx.getSim().setLoad(load);
      syncInputs(ctx.doc, state);
      ctx.refreshFrame();
    },
  };
}

/**
 * Creates the controller managing the active `IceScene`, GPU mesh/texture
 * synchronization, live stepping timer, and DOM control bindings.
 */
export function createIceController({
  canvas,
  chartCanvas,
  ice,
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
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, win.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    const r = sim.readouts();
    writeReadouts(doc, r);
    syncInputs(doc, state, r.totalIceCm);
    drawProfileChart(chartCanvas, r);
  };

  const refreshFrame = () => {
    if (!sim) return;
    uploadedTextureVersion = syncSceneTextures(sim, exec, uploadedTextureVersion);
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
    sim.advance(LIVE_STEP_DAYS * state.speed);
    refreshFrame();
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
    uploadedTextureVersion = -1;
    sim = ice.scene(state.preset);
    const info = PRESET_INFO[state.preset] || PRESET_INFO["black-ice"];
    if (
      Math.abs(state.temp - info.defaultTemp) >= 0.2 ||
      Math.abs(state.wind - info.defaultWind) >= 0.2 ||
      Math.abs(state.snow - info.defaultSnow) >= 0.1
    ) {
      sim.setWeather(state.temp, state.wind, state.snow / 100);
    }
    if (Math.abs(state.salinity - info.defaultSalinity) >= 0.2) {
      sim.setSalinity(state.salinity);
    }
    if (state.load !== info.defaultLoad) {
      sim.setLoad(state.load);
    }
    if (state.snowDepth !== null) {
      sim.setSnowDepthCm(state.snowDepth);
    }
    if (state.thickness !== null) {
      sim.setThicknessCm(state.thickness);
    }
    if (state.days > 0) {
      sim.advance(state.days);
    }
    syncControls(doc, state, paused);
    syncInputs(doc, state);
    refreshFrame();
    scheduleNextStep();
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
  };

  const go = (next) => {
    state = { ...state, ...next };
    paused = state.still;
    updateHash();
    rebuild();
  };

  const handlers = buildControlHandlers({
    doc,
    go,
    refreshFrame,
    getSim: () => sim,
    getState: () => state,
    isPaused: () => paused,
    setState: (next) => {
      state = next;
      updateHash();
    },
    togglePause: () => {
      paused = !paused;
      syncControls(doc, state, paused);
      if (paused) clearStepTimer();
      else scheduleNextStep();
    },
  });

  bindControls(doc, handlers);

  return {
    rebuild,
    draw,
    handlers,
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
