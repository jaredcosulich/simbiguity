// Interactive Fireflies Pulse-Coupled Oscillators & Spatial Synchrony demo.
// Driven by simbiguity-rhythms-wasm (Mirollo–Strogatz + Ermentrout) and
// simbiguity-sky-wasm (Krisciunas–Schaefer moonlight).

import { loadRhythms } from "../../js/engines/rhythms.js";
import { loadSky } from "../../js/engines/sky.js";
import { drawChart } from "./chart-view.js";
import { showStatus, syncControls, wireControls } from "./controls.js";
import { drawMeadow } from "./meadow-view.js";
import { renderReadouts } from "./readouts.js";
import {
  STEP_DT,
  buildEvalArgs,
  buildLiveInitArgs,
  buildLiveStepArgs,
  formatHash,
  parseHash,
  stateForScene,
} from "./state.js";

const byId = (id) => document.getElementById(id);

let rhythmsApi = null;
let nightSky = null;
let state = parseHash(window.location.hash);
let latestSnap = null;
let rafId = 0;
let manualFlashGlow = 0;

function renderSnapshot(snap) {
  latestSnap = snap;
  drawMeadow(byId("meadow-canvas"), snap, state, nightSky, manualFlashGlow);
  drawChart(byId("chart-canvas"), snap, state);
  renderReadouts(document, snap, state, nightSky);
}

function updateHash() {
  const next = formatHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

function stopLoop() {
  if (rafId) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
}

function initAndRender(useFrozenEval) {
  stopLoop();
  syncControls(document, state);
  updateHash();
  if (!rhythmsApi) return;

  if (useFrozenEval) {
    renderSnapshot(rhythmsApi.evalFireflies(buildEvalArgs(state)));
    return;
  }

  renderSnapshot(rhythmsApi.initLiveFireflies(buildLiveInitArgs(state)));
  if (state.play) startLoop();
}

function startLoop() {
  stopLoop();
  const tick = () => {
    if (!state.play || !rhythmsApi) return;
    manualFlashGlow = Math.max(0, manualFlashGlow - 0.08);
    const snap = rhythmsApi.stepLiveFireflies(buildLiveStepArgs(state, 2));
    state.t = snap.time;
    renderSnapshot(snap);
    rafId = requestAnimationFrame(tick);
  };
  rafId = requestAnimationFrame(tick);
}

function triggerManualTorch() {
  if (!rhythmsApi) return;
  manualFlashGlow = 1.0;
  if (!state.play) {
    rhythmsApi.initLiveFireflies(buildLiveInitArgs(state));
    state.play = true;
    syncControls(document, state);
    startLoop();
  }
  renderSnapshot(rhythmsApi.pulseFirefliesTorch({ strength: 0.14, dt: STEP_DT }));
}

function togglePlay() {
  state.play = !state.play;
  syncControls(document, state);
  updateHash();
  if (!state.play) {
    stopLoop();
    return;
  }
  if (!latestSnap) {
    initAndRender(false);
    return;
  }
  rhythmsApi.initLiveFireflies(buildLiveInitArgs(state));
  startLoop();
}

async function boot() {
  wireControls(document, window, {
    onSelectScene: (sceneKey) => {
      state = stateForScene(sceneKey);
      initAndRender(false);
    },
    onTogglePlay: togglePlay,
    onManualTorch: triggerManualTorch,
    onReset: () => initAndRender(!state.play),
    onParamChange: (key, value) => {
      state[key] = value;
      syncControls(document, state);
      updateHash();
      if (!state.play) initAndRender(true);
    },
    onHashChange: () => {
      state = parseHash(window.location.hash);
      initAndRender(!state.play);
    },
  });
  syncControls(document, state);
  try {
    const [rhythms, sky] = await Promise.all([loadRhythms(), loadSky()]);
    rhythmsApi = rhythms;
    // Smoky Mountains (Elkmont synchronous fireflies, June 12 2025, 03:30 UTC / 11:30 PM EDT)
    nightSky = sky.evalNightSky({
      year: 2025,
      month: 6,
      day: 12,
      hours: 3.5,
      latitude: 35.65,
      longitude: -83.53,
    });
    showStatus(document, "");
    initAndRender(!state.play);
  } catch (err) {
    showStatus(document, `Failed to load WebAssembly engines: ${err.message}`, true);
  }
}

boot();
