// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D Caves & Groundwater showcase.

import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { writeReadouts } from "./readouts.js";
import { drawSectionChart } from "./section-chart.js";
import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

/** Live animation cadence (ms) so software WebGL stays responsive. */
export const LIVE_STEP_INTERVAL_MS = 320;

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

function buildControlHandlers(ctx) {
  return {
    onPreset: (preset) => {
      const info = PRESET_INFO[preset] || PRESET_INFO.hillside;
      ctx.go({
        preset,
        rain: info.defaultRain,
        wellRate: info.defaultWell,
        soilPco2: info.defaultSoilPco2,
        cavePco2: info.defaultCavePco2,
        years: 0,
        still: false,
      });
    },
    onStepYears: () => {
      const info = PRESET_INFO[ctx.getState().preset] || PRESET_INFO.hillside;
      ctx.getSim().advance(info.stepYears);
      ctx.refreshFrame();
    },
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => {
      const info = PRESET_INFO[ctx.getState().preset] || PRESET_INFO.hillside;
      ctx.go({
        rain: info.defaultRain,
        wellRate: info.defaultWell,
        soilPco2: info.defaultSoilPco2,
        cavePco2: info.defaultCavePco2,
        years: 0,
        still: false,
      });
    },
    onRain: (rain) => {
      const state = { ...ctx.getState(), rain };
      ctx.setState(state);
      ctx.getSim().setRain(rain);
      ctx.refreshFrame();
    },
    onWell: (wellRate) => {
      const state = { ...ctx.getState(), wellRate };
      ctx.setState(state);
      ctx.getSim().setWell(wellRate);
      ctx.refreshFrame();
    },
    onSoilPco2: (soilPco2) => {
      const state = { ...ctx.getState(), soilPco2 };
      ctx.setState(state);
      ctx.getSim().setPco2(state.soilPco2, state.cavePco2);
      ctx.refreshFrame();
    },
    onCavePco2: (cavePco2) => {
      const state = { ...ctx.getState(), cavePco2 };
      ctx.setState(state);
      ctx.getSim().setPco2(state.soilPco2, state.cavePco2);
      ctx.refreshFrame();
    },
  };
}

/**
 * Creates the controller managing the active `GroundwaterScene`, GPU mesh &
 * texture synchronization, live geological time stepping, and DOM controls.
 */
export function createCavesController({
  canvas,
  chartCanvas,
  groundwater,
  exec,
  doc = document,
  win = window,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still || state.preset === "hillside" || state.preset === "well";
  let uploadedVersion = -1;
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
    drawSectionChart(chartCanvas, r);
  };

  const refreshFrame = () => {
    if (!sim) return;
    uploadSceneTextures(sim, exec);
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
    const stepYr = state.preset === "karst" ? 240.0 : state.preset === "chamber" ? 120.0 : 0.0;
    if (stepYr > 0) {
      sim.advance(stepYr);
      refreshFrame();
    }
    if (!paused) stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
  };

  const scheduleNextStep = () => {
    clearStepTimer();
    if (!paused && sim && (state.preset === "karst" || state.preset === "chamber")) {
      stepTimer = win.setTimeout(runOneStep, LIVE_STEP_INTERVAL_MS);
    }
  };

  const updateHash = () => {
    const nextHash = hashFromState(state) || win.location.pathname + win.location.search;
    win.history.replaceState(null, "", nextHash);
  };

  const rebuild = () => {
    sim?.free();
    uploadedVersion = -1;
    sim = groundwater.scene(state.preset);
    const info = PRESET_INFO[state.preset] || PRESET_INFO.hillside;
    if (Math.abs(state.rain - info.defaultRain) >= 5) {
      sim.setRain(state.rain);
    }
    if (Math.abs(state.wellRate - info.defaultWell) >= 0.2) {
      sim.setWell(state.wellRate);
    }
    if (
      Math.abs(state.soilPco2 - info.defaultSoilPco2) >= 0.0005 ||
      Math.abs(state.cavePco2 - info.defaultCavePco2) >= 0.0002
    ) {
      sim.setPco2(state.soilPco2, state.cavePco2);
    }
    if (state.years > 0) {
      sim.advance(state.years);
    }
    syncControls(doc, state, paused);
    syncInputs(doc, state);
    refreshFrame();
    scheduleNextStep();
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
  };

  const go = (next) => {
    state = { ...state, ...next };
    paused = state.still || state.preset === "hillside" || state.preset === "well";
    updateHash();
    rebuild();
  };

  const handlers = buildControlHandlers({
    doc,
    go,
    refreshFrame,
    getSim: () => sim,
    getState: () => state,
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

  const applyHash = (hash) => {
    state = stateFromHash(hash);
    paused = state.still || state.preset === "hillside" || state.preset === "well";
    rebuild();
  };

  return {
    draw,
    rebuild,
    applyHash,
    getSim: () => sim,
    getState: () => state,
    destroy: () => {
      clearStepTimer();
      sim?.free();
      sim = null;
    },
  };
}
