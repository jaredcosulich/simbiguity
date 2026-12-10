// controller.js — Ocean simulation lifecycle, orbit camera and animation loop
// for the open sea and lakes demo.

import { syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { PRESETS, stateFromHash } from "./state.js";

const SETTLE_STEP = 0.25;
const DEG_TO_RAD = Math.PI / 180;

/** Yields once to the macrotask queue so the browser stays responsive during settle. */
export const yieldTask = () => new Promise((r) => setTimeout(r, 0));

/**
 * Creates the sea demo controller managing the WASM ocean handle, camera,
 * readouts, parameter updates and live frame loop.
 */
export function createSeaController({
  doc,
  canvas,
  unsupported,
  exec,
  waves,
  drawFrame,
  measureCanvas,
  seed = 42,
  getHash = () => (typeof location !== "undefined" ? location.hash : ""),
  scheduleFrame = (cb) => requestAnimationFrame(cb),
  nowMs = () => performance.now(),
}) {
  let state = stateFromHash(getHash());
  let ocean = null;

  function syncCamera() {
    if (!ocean) return;
    ocean.setCamera({
      yaw: state.yaw,
      pitch: state.pitch,
      distance: state.dist,
      targetY: state.targetY,
    });
  }

  function buildOcean() {
    if (ocean) ocean.free();
    ocean = waves.ocean({
      windSpeed: state.wind,
      depth: state.depth,
      fetch: state.fetch,
      hour: state.hour,
      seed,
    });
    ocean.setWeatherWind(state.weatherWind);
    syncCamera();
    ocean.uploadMeshes(exec);
  }

  async function advanceTo(targetSeconds) {
    const steps = Math.max(1, Math.ceil(targetSeconds / SETTLE_STEP));
    const dt = targetSeconds / steps;
    for (let i = 0; i < steps; i++) {
      ocean.step(dt);
      if ((i & 3) === 3) await yieldTask();
    }
  }

  function draw() {
    if (!ocean) return;
    const [w, h] = measureCanvas();
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    ocean.uploadTextures(exec);
    drawFrame(exec, ocean.encode(w, h), unsupported);
    writeReadouts(doc, readoutText(ocean));
  }

  async function applyParams(patch, rebuildPreset = false) {
    state = { ...state, ...patch };
    if (rebuildPreset) {
      buildOcean();
      if (state.fixedTime !== null) await advanceTo(state.fixedTime);
    } else if (ocean) {
      ocean.setParams({
        windSpeed: state.wind,
        depth: state.depth,
        fetch: state.fetch,
        hour: state.hour,
      });
      ocean.setWeatherWind(state.weatherWind);
      syncCamera();
    }
    syncControls(doc, state);
    draw();
  }

  function orbit(dYawDeg, dPitchDeg) {
    state = {
      ...state,
      yaw: state.yaw + dYawDeg * DEG_TO_RAD,
      pitch: Math.max(0.04, Math.min(1.3, state.pitch + dPitchDeg * DEG_TO_RAD)),
    };
    syncCamera();
  }

  function zoom(factor) {
    state = {
      ...state,
      dist: Math.max(5.0, Math.min(80.0, state.dist * factor)),
    };
    syncCamera();
  }

  function startLoop() {
    if (state.fixedTime !== null) return;
    let lastFrame = nowMs();
    const tick = (now) => {
      const dt = Math.min(0.05, Math.max(0, (now - lastFrame) / 1000));
      lastFrame = now;
      if (state.fixedTime === null && dt > 0 && ocean) {
        ocean.step(dt);
        draw();
      }
      if (state.fixedTime === null) scheduleFrame(tick);
    };
    scheduleFrame(tick);
  }

  return {
    get state() { return state; },
    isFrozen: () => state.fixedTime !== null,
    draw,
    orbit,
    zoom,
    applyParams,
    selectPreset: (preset) => applyParams({ ...preset, fixedTime: state.fixedTime }, true),
    toggleWeather: () => applyParams({ weatherWind: !state.weatherWind }),
    resetView: () => applyParams({ ...PRESETS.buoy, fixedTime: null }, true),
    handleHashChange: () => {
      state = stateFromHash(getHash());
      return applyParams(state, true);
    },
    async initialize() {
      buildOcean();
      await yieldTask();
      await advanceTo(state.fixedTime !== null ? state.fixedTime : 4.5);
      syncControls(doc, state);
      await yieldTask();
      draw();
      startLoop();
    },
  };
}
