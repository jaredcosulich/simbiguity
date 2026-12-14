// demo.js — Entry point wiring simbiguity-locomotion-wasm to site/demos/gaits/.

import { loadLocomotion } from "../../js/engines/locomotion.js";
import {
  describePanelState,
  formatGaitLabel,
  formatNumber,
  gaitMechanismLabel,
  maxWalkSpeed,
} from "./readouts.js";
import { drawDiagramCard } from "./diagrams-view.js";
import { drawFootfallChart } from "./footfall-view.js";
import { drawAnimalScene } from "./scene-view.js";
import {
  DOG_PRESETS,
  HORSE_PRESETS,
  HUMAN_PRESETS,
  defaultStateForPanel,
  formatHash,
  parseHash,
} from "./state.js";

const statusEl = document.getElementById("status-msg");
const summaryEl = document.getElementById("preset-summary");
const tabButtons = Array.from(document.querySelectorAll(".tabs button[data-panel]"));
const sections = Array.from(document.querySelectorAll(".panel-section"));

let api = null;
let state = parseHash(window.location.hash);
let rafId = null;
let playing = false;
let latestSnapshot = null;

function setStatus(msg, isError = false) {
  if (!statusEl) return;
  statusEl.textContent = msg;
  statusEl.className = isError ? "error" : "";
  statusEl.hidden = !msg;
}

function stopLive() {
  playing = false;
  if (rafId !== null) {
    cancelAnimationFrame(rafId);
    rafId = null;
  }
  document.querySelectorAll(".play-toggle").forEach((btn) => {
    btn.textContent = "Play live";
  });
}

function syncTabsAndControls() {
  tabButtons.forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.panel === state.panel));
  });
  sections.forEach((sec) => {
    sec.hidden = sec.dataset.panel !== state.panel;
  });

  if (state.panel === "horse") {
    const sl = document.getElementById("horse-speed");
    const vl = document.getElementById("horse-speed-val");
    if (sl) sl.value = String(state.speed);
    if (vl) vl.textContent = `${state.speed.toFixed(2)} m/s`;
    const gSel = document.getElementById("horse-gait");
    if (gSel) gSel.value = state.gait;
  } else if (state.panel === "human") {
    const sl = document.getElementById("human-speed");
    const vl = document.getElementById("human-speed-val");
    if (sl) sl.value = String(state.speed);
    if (vl) vl.textContent = `${state.speed.toFixed(2)} m/s`;
  } else if (state.panel === "dog") {
    const sl = document.getElementById("dog-speed");
    const vl = document.getElementById("dog-speed-val");
    if (sl) sl.value = String(state.speed);
    if (vl) vl.textContent = `${state.speed.toFixed(2)} m/s`;
    const chk = document.getElementById("dog-bumpy");
    if (chk) chk.checked = state.terrain === "bumpy";
  }
}

function updateReadouts(prefix, snapshot) {
  const set = (id, text) => {
    const el = document.getElementById(`${prefix}-${id}`);
    if (el) el.textContent = text;
  };
  set("gait-val", formatGaitLabel(snapshot.gait));
  set("froude", formatNumber(snapshot.froude, 2));
  set("duty", `${Math.round(snapshot.dutyFactor * 100)}%`);
  set("freq", `${formatNumber(snapshot.strideFreqHz, 2)} Hz`);
  set("vmax", `${formatNumber(maxWalkSpeed(snapshot.legLength), 2)} m/s`);
  set("mech", gaitMechanismLabel(snapshot.gait));
  if (summaryEl) summaryEl.textContent = describePanelState(state.panel, snapshot);
}

function renderAnimal(snapshot) {
  latestSnapshot = snapshot;
  const species = state.panel === "human" ? "human" : state.panel === "dog" ? "dog" : "horse";
  const prefix = state.panel;
  const sceneCanvas = document.getElementById(`${prefix}-scene`);
  const chartCanvas = document.getElementById(`${prefix}-chart`);
  const groundAt = (x) => api.groundHeight(snapshot.terrainKind, x);
  if (sceneCanvas) drawAnimalScene(sceneCanvas, snapshot, { species, groundAt });
  if (chartCanvas) drawFootfallChart(chartCanvas, snapshot);
  updateReadouts(prefix, snapshot);
}

function renderCurrentStatic() {
  if (!api) return;
  syncTabsAndControls();
  if (state.panel === "diagrams") {
    const items = api.evalDiagrams({ dt: 1 / 60, seed: state.seed });
    const ids = ["diag-walk", "diag-trot", "diag-pace", "diag-gallop"];
    items.forEach((item, idx) => {
      const c = document.getElementById(ids[idx]);
      if (c) drawDiagramCard(c, item);
    });
    if (summaryEl) summaryEl.textContent = describePanelState("diagrams", null);
    return;
  }

  const species = state.panel === "human" ? "human" : state.panel === "dog" ? "dog" : "horse";
  const duration = state.t !== null ? state.t : 3.2;
  const snap = api.evalAnimal({
    species,
    speed: state.speed,
    gait: state.gait,
    terrain: state.terrain,
    duration,
    dt: 1 / 60,
    seed: state.seed,
  });
  renderAnimal(snap);
}

function startLive() {
  if (!api || state.panel === "diagrams") return;
  stopLive();
  playing = true;
  state.t = null;
  document.querySelectorAll(".play-toggle").forEach((btn) => {
    btn.textContent = "Pause";
  });
  const species = state.panel === "human" ? "human" : state.panel === "dog" ? "dog" : "horse";
  const snap = api.initLive({
    species,
    speed: state.speed,
    gait: state.gait,
    terrain: state.terrain,
    seed: state.seed,
  });
  renderAnimal(snap);

  let lastTs = performance.now();
  const tick = (now) => {
    if (!playing) return;
    const elapsed = Math.min(0.05, Math.max(0.004, (now - lastTs) / 1000));
    lastTs = now;
    const steps = Math.max(1, Math.round(elapsed * 60));
    const next = api.stepLive({
      speed: state.speed,
      gait: state.gait,
      steps,
      dt: 1 / 60,
    });
    renderAnimal(next);
    rafId = requestAnimationFrame(tick);
  };
  rafId = requestAnimationFrame(tick);
}

function pushHash() {
  const nextHash = formatHash(state);
  if (window.location.hash !== nextHash) {
    history.replaceState(null, "", nextHash);
  }
}

function wireControls() {
  tabButtons.forEach((btn) => {
    btn.addEventListener("click", () => {
      stopLive();
      state = defaultStateForPanel(btn.dataset.panel);
      pushHash();
      renderCurrentStatic();
    });
  });

  document.querySelectorAll("[data-horse-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = HORSE_PRESETS[btn.dataset.horsePreset];
      if (!p) return;
      state.speed = p.speed;
      state.gait = p.gait;
      state.preset = btn.dataset.horsePreset;
      pushHash();
      if (!playing) renderCurrentStatic();
      else syncTabsAndControls();
    });
  });

  document.querySelectorAll("[data-human-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = HUMAN_PRESETS[btn.dataset.humanPreset];
      if (!p) return;
      state.speed = p.speed;
      state.gait = p.gait;
      state.preset = btn.dataset.humanPreset;
      pushHash();
      if (!playing) renderCurrentStatic();
      else syncTabsAndControls();
    });
  });

  document.querySelectorAll("[data-dog-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = DOG_PRESETS[btn.dataset.dogPreset];
      if (!p) return;
      state.speed = p.speed;
      state.terrain = p.terrain;
      state.gait = p.gait;
      state.preset = btn.dataset.dogPreset;
      pushHash();
      stopLive();
      renderCurrentStatic();
    });
  });

  const horseSpeed = document.getElementById("horse-speed");
  horseSpeed?.addEventListener("input", () => {
    state.speed = Number(horseSpeed.value);
    state.preset = "custom";
    pushHash();
    if (!playing) renderCurrentStatic();
    else syncTabsAndControls();
  });

  const horseGait = document.getElementById("horse-gait");
  horseGait?.addEventListener("change", () => {
    state.gait = horseGait.value;
    pushHash();
    if (!playing) renderCurrentStatic();
    else syncTabsAndControls();
  });

  const humanSpeed = document.getElementById("human-speed");
  humanSpeed?.addEventListener("input", () => {
    state.speed = Number(humanSpeed.value);
    state.preset = "custom";
    pushHash();
    if (!playing) renderCurrentStatic();
    else syncTabsAndControls();
  });

  const dogSpeed = document.getElementById("dog-speed");
  dogSpeed?.addEventListener("input", () => {
    state.speed = Number(dogSpeed.value);
    state.preset = "custom";
    pushHash();
    if (!playing) renderCurrentStatic();
    else syncTabsAndControls();
  });

  const dogBumpy = document.getElementById("dog-bumpy");
  dogBumpy?.addEventListener("change", () => {
    state.terrain = dogBumpy.checked ? "bumpy" : "flat";
    pushHash();
    stopLive();
    renderCurrentStatic();
  });

  document.querySelectorAll(".play-toggle").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (playing) stopLive();
      else startLive();
    });
  });

  window.addEventListener("hashchange", () => {
    stopLive();
    state = parseHash(window.location.hash);
    renderCurrentStatic();
  });

  window.addEventListener("resize", () => {
    if (state.panel === "diagrams") renderCurrentStatic();
    else if (latestSnapshot) renderAnimal(latestSnapshot);
  });
}

async function init() {
  wireControls();
  try {
    api = await loadLocomotion();
    setStatus("");
    renderCurrentStatic();
  } catch (err) {
    setStatus(`Failed to load locomotion engine: ${err?.message ?? err}`, true);
  }
}

init();
