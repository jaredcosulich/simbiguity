// Interactive Perception engine demo driven by simbiguity-perception-wasm.

import { loadPerception } from "../../js/engines/perception.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { formatHash, parseHash } from "./state.js";
import { syncTabsAndVisibility, wireControls } from "./controls.js";
import { renderDetectionView } from "./sdt-view.js";
import { createUserStaircase, renderStaircaseView } from "./staircase-view.js";
import { createUserRt, renderReactionView } from "./reaction-view.js";
import { renderRetinotopyView } from "./retinotopy-view.js";

const byId = (id) => document.getElementById(id);

let api = null;
let state = parseHash(window.location.hash);

const userStaircase = createUserStaircase();
const userRt = createUserRt();
const retinotopyInteraction = {
  drawnBlindPoints: [],
  inverseCandidates: [],
  isDraggingCortex: false,
  isDrawingVisual: false,
};

function showStatus(msg, isError = false) {
  const el = byId("status-msg");
  if (!msg) {
    el.hidden = true;
    return;
  }
  el.textContent = msg;
  el.className = isError ? "error" : "";
  el.hidden = false;
}

function updateHash() {
  const next = formatHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

function renderActiveView() {
  syncTabsAndVisibility(state);
  updateHash();
  if (!api) return;
  if (state.view === "detection") renderDetectionView(api, state);
  else if (state.view === "staircase") renderStaircaseView(api, state, userStaircase);
  else if (state.view === "reaction") renderReactionView(api, state);
  else if (state.view === "retinotopy") renderRetinotopyView(api, state, retinotopyInteraction);
}

async function init() {
  wireControls({
    getApi: () => api,
    getState: () => state,
    setState: (next) => {
      state = next;
    },
    render: renderActiveView,
    userStaircase,
    userRt,
    retinotopy: retinotopyInteraction,
  });
  syncTabsAndVisibility(state);
  try {
    api = await loadPerception();
    showStatus("");
    renderActiveView();
    markReadyAfterFirstFrame();
  } catch (err) {
    showStatus(`Failed to load perception WASM module: ${err.message}`, true);
  }
}

init();
