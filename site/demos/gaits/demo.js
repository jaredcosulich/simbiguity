// demo.js — Entry point wiring simbiguity-locomotion-wasm to site/demos/gaits/.

import { loadLocomotion } from "../../js/engines/locomotion.js";
import { syncTabsAndControls, wireControls } from "./controls.js";
import { drawDiagramCard } from "./diagrams-view.js";
import { drawFlyChart } from "./fly-chart.js";
import { drawFlyScene } from "./fly-view.js";
import { drawFootfallChart } from "./footfall-view.js";
import {
  describeFlyState,
  describePanelState,
  describeSwimState,
  formatFlightRegime,
  formatGaitLabel,
  formatNumber,
  gaitMechanismLabel,
  maxWalkSpeed,
  swimLabelsForState,
} from "./readouts.js";
import { drawAnimalScene } from "./scene-view.js";
import { formatHash, parseHash } from "./state.js";
import { drawSwimChart } from "./swim-chart.js";
import { drawSwimTank } from "./swim-view.js";

const statusEl = document.getElementById("status-msg");
const summaryEl = document.getElementById("preset-summary");
const tabButtons = Array.from(document.querySelectorAll(".tabs button[data-panel]"));
const sections = Array.from(document.querySelectorAll(".panel-section"));

let api = null;
let state = parseHash(window.location.hash);
let rafId = null;
let playing = false;
let latestSnapshot = null;
let latestSwimPair = null;
let latestFlySnapshot = null;
let cachedFlyFreqTable = null;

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

function renderSwim(primary, secondary) {
  latestSwimPair = { primary, secondary };
  const meta = swimLabelsForState(state);
  const sceneCanvas = document.getElementById("swim-scene");
  const chartCanvas = document.getElementById("swim-chart");
  if (sceneCanvas) drawSwimTank(sceneCanvas, primary, secondary, meta);
  if (chartCanvas) drawSwimChart(chartCanvas, primary, secondary, meta);

  const set = (id, text) => {
    const el = document.getElementById(id);
    if (el) el.textContent = text;
  };
  set("swim-p-speed", `${formatNumber(primary.speed, 2)} m/s`);
  set("swim-p-st", formatNumber(primary.strouhal, 3));
  set("swim-s-speed", secondary ? `${formatNumber(secondary.speed, 2)} m/s` : "—");
  set("swim-s-st", secondary ? formatNumber(secondary.strouhal, 3) : "—");
  set("swim-thrust", `${formatNumber(primary.thrustN, 3)} N`);
  set("swim-power", `${formatNumber(primary.powerW, 2)} W (${Math.round(primary.efficiency * 100)}%)`);
  if (summaryEl) summaryEl.textContent = describeSwimState(primary, secondary, meta);
}

function getFlyFreqTable() {
  if (cachedFlyFreqTable || !api) return cachedFlyFreqTable;
  const gull = api.evalFlyer({ preset: "gull", duration: 0.1 });
  const pigeon = api.evalFlyer({ preset: "pigeon", duration: 0.1 });
  const hum = api.evalFlyer({ preset: "hummingbird", duration: 0.1 });
  cachedFlyFreqTable = [
    { id: "gull", label: "Gull (1.0 kg)", hz: gull.pennycuickHz, colour: "#64748b" },
    { id: "pigeon", label: "Pigeon (0.4 kg)", hz: pigeon.pennycuickHz, colour: "#1d4ed8" },
    { id: "hummingbird", label: "Hummingbird (3.2 g)", hz: hum.pennycuickHz, colour: "#0f766e" },
  ];
  return cachedFlyFreqTable;
}

function renderFly(snapshot) {
  latestFlySnapshot = snapshot;
  const species = state.species ?? "pigeon";
  const sceneCanvas = document.getElementById("fly-scene");
  const chartCanvas = document.getElementById("fly-chart");
  if (sceneCanvas) drawFlyScene(sceneCanvas, snapshot, { species });
  if (chartCanvas) drawFlyChart(chartCanvas, snapshot, { species, freqTable: getFlyFreqTable() });

  const set = (id, text) => {
    const el = document.getElementById(id);
    if (el) el.textContent = text;
  };
  set("fly-regime", formatFlightRegime(snapshot.regime));
  set("fly-airspeed", `${formatNumber(snapshot.airspeed, 2)} m/s`);
  set("fly-vmin", `${formatNumber(snapshot.minSpeed, 2)} m/s`);
  set("fly-hz", `${formatNumber(snapshot.pennycuickHz, 2)} Hz`);
  set("fly-loading", `${formatNumber(snapshot.wingLoading, 1)} N/m²`);
  set("fly-power", `${formatNumber(snapshot.powerW, 2)} W`);
  if (summaryEl) summaryEl.textContent = describeFlyState(snapshot, species);
}

function renderCurrentStatic() {
  if (!api) return;
  syncTabsAndControls(state, tabButtons, sections);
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

  if (state.panel === "swim") {
    const duration = state.t !== null ? state.t : 4.0;
    const primary = api.evalSwimmer({
      preset: state.primary ?? "trout",
      freqHz: state.freq ?? 4.0,
      ampM: state.amp ?? 0.06,
      duration,
      dt: 1 / 60,
      seed: state.seed,
    });
    const secondary = api.evalSwimmer({
      preset: state.secondary ?? "eel",
      freqHz: state.freq2 ?? 3.0,
      ampM: state.amp2 ?? 0.08,
      duration,
      dt: 1 / 60,
      seed: state.seed + 1,
    });
    renderSwim(primary, secondary);
    return;
  }

  if (state.panel === "fly") {
    const defaultDur = state.flyMode === "sequence" ? 7.2 : state.flyMode === "takeoff" ? 4.5 : 3.5;
    const duration = state.t !== null ? state.t : defaultDur;
    const snap = api.evalFlyer({
      preset: state.species ?? "pigeon",
      mode: state.flyMode ?? "normal",
      targetSpeed: state.speed ?? 13.5,
      throttle: state.throttle ?? 1.0,
      duration,
      dt: 1 / 60,
      seed: state.seed,
    });
    renderFly(snap);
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

  if (state.panel === "swim") {
    const p0 = api.initSwimLive({
      slot: 0,
      preset: state.primary ?? "trout",
      freqHz: state.freq ?? 4.0,
      ampM: state.amp ?? 0.06,
      seed: state.seed,
    });
    const s0 = api.initSwimLive({
      slot: 1,
      preset: state.secondary ?? "eel",
      freqHz: state.freq2 ?? 3.0,
      ampM: state.amp2 ?? 0.08,
      seed: state.seed + 1,
    });
    renderSwim(p0, s0);
    let lastTs = performance.now();
    const tickSwim = (now) => {
      if (!playing) return;
      const elapsed = Math.min(0.05, Math.max(0.004, (now - lastTs) / 1000));
      lastTs = now;
      const steps = Math.max(1, Math.round(elapsed * 60));
      const pn = api.stepSwimLive({ slot: 0, freqHz: state.freq, ampM: state.amp, steps, dt: 1 / 60 });
      const sn = api.stepSwimLive({ slot: 1, freqHz: state.freq2, ampM: state.amp2, steps, dt: 1 / 60 });
      renderSwim(pn, sn);
      rafId = requestAnimationFrame(tickSwim);
    };
    rafId = requestAnimationFrame(tickSwim);
    return;
  }

  if (state.panel === "fly") {
    const f0 = api.initFlyLive({
      preset: state.species ?? "pigeon",
      mode: state.flyMode === "takeoff" ? "takeoff" : "normal",
      targetSpeed: state.speed ?? 13.5,
      throttle: state.throttle ?? 1.0,
      seed: state.seed,
    });
    renderFly(f0);
    let lastTs = performance.now();
    const tickFly = (now) => {
      if (!playing) return;
      const elapsed = Math.min(0.05, Math.max(0.004, (now - lastTs) / 1000));
      lastTs = now;
      const steps = Math.max(1, Math.round(elapsed * 60));
      const fn = api.stepFlyLive({
        targetSpeed: state.speed,
        throttle: state.throttle,
        steps,
        dt: 1 / 60,
      });
      renderFly(fn);
      rafId = requestAnimationFrame(tickFly);
    };
    rafId = requestAnimationFrame(tickFly);
    return;
  }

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

function handleResize() {
  if (state.panel === "diagrams") renderCurrentStatic();
  else if (state.panel === "swim" && latestSwimPair) {
    renderSwim(latestSwimPair.primary, latestSwimPair.secondary);
  } else if (state.panel === "fly" && latestFlySnapshot) {
    renderFly(latestFlySnapshot);
  } else if (latestSnapshot) renderAnimal(latestSnapshot);
}

async function init() {
  wireControls({
    tabButtons,
    getState: () => state,
    setState: (next) => {
      state = next;
    },
    isPlaying: () => playing,
    startLive,
    stopLive,
    pushHash,
    renderCurrentStatic,
    onSoftChange: () => {
      pushHash();
      if (!playing) renderCurrentStatic();
      else syncTabsAndControls(state, tabButtons, sections);
    },
    onHardChange: () => {
      pushHash();
      stopLive();
      renderCurrentStatic();
    },
    onResize: handleResize,
  });
  try {
    api = await loadLocomotion();
    setStatus("");
    renderCurrentStatic();
  } catch (err) {
    setStatus(`Failed to load locomotion engine: ${err?.message ?? err}`, true);
  }
}

init();
