// demo.js — Interactive Tides demo coordinator driven by simbiguity-sky-wasm.

import { TIDE_STATIONS, loadSky } from "../../js/engines/sky.js";
import {
  BULGE_EPOCH,
  MONTH_EPOCH,
  dateFromHourOffset,
  formatHash,
  parseHash,
} from "./state.js";
import { drawOrbitBulgeView } from "./orbit-bulge-view.js";
import { drawHarbourWallView } from "./harbour-wall-view.js";
import {
  drawCoastComparisonChart,
  drawLatitudeComparisonChart,
  drawMonthTideChart,
} from "./tide-chart-view.js";
import { renderConstituentBars, renderTideTable } from "./tide-table-view.js";
import {
  updateBulgeReadouts,
  updateCoastReadouts,
  updateMonthReadouts,
} from "./readouts.js";
import { syncTabsAndControls, wireEvents } from "./controls.js";

const byId = (id) => document.getElementById(id);

let api = null;
let state = parseHash(window.location.hash);
let playing = false;
let rafId = 0;

function showStatus(msg, isError = false) {
  const el = byId("status-msg");
  if (!el) return;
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

function syncControls() {
  syncTabsAndControls(state, playing, document, byId);
}

function renderStatic() {
  syncControls();
  updateHash();
  if (!api) return;

  if (state.panel === "month") {
    const snap = api.evalStation({
      station: state.station,
      year: MONTH_EPOCH.year,
      month: MONTH_EPOCH.month,
      day: MONTH_EPOCH.day,
      cursorHours: state.hour,
      spanHours: 720,
      stepHours: 1,
    });
    const dt = dateFromHourOffset(MONTH_EPOCH, state.hour);
    const ring = api.evalBulgeRing({
      year: dt.year,
      month: dt.month,
      day: dt.day,
      hours: dt.hours,
      latitude: snap.latitude,
      samples: 96,
    });
    const constituents = api.stationConstituents(state.station);
    const meta = TIDE_STATIONS.find((s) => s.id === state.station) ?? TIDE_STATIONS[0];

    drawOrbitBulgeView(byId("month-orbit-canvas"), ring, { observerLonDeg: snap.longitude });
    drawHarbourWallView(byId("harbour-canvas"), snap, {
      stationLabel: `${meta.name} (NOAA ${meta.noaaId}) · Harbour Wall`,
    });
    drawMonthTideChart(byId("month-chart-canvas"), snap, state.hour);
    renderTideTable(byId("tide-table-body"), snap.extrema, MONTH_EPOCH, state.hour);
    renderConstituentBars(byId("constituent-bars"), constituents, 8);
    updateMonthReadouts(snap, MONTH_EPOCH, state.hour, state.station, byId);
  } else if (state.panel === "bulges") {
    const dt = dateFromHourOffset(BULGE_EPOCH, state.hour);
    const ring = api.evalBulgeRing({
      year: dt.year,
      month: dt.month,
      day: dt.day,
      hours: dt.hours,
      latitude: state.latitude,
      samples: 120,
    });
    drawOrbitBulgeView(byId("bulge-orbit-canvas"), ring, { compareLatitude: state.latitude });
    drawLatitudeComparisonChart(byId("bulge-lat-canvas"), ring, state.latitude);
    updateBulgeReadouts(ring, state.latitude, byId);
  } else if (state.panel === "coasts") {
    const opts = {
      year: MONTH_EPOCH.year,
      month: MONTH_EPOCH.month,
      day: MONTH_EPOCH.day,
      cursorHours: state.hour,
      spanHours: 120,
      stepHours: 0.5,
    };
    const boston = api.evalStation({ ...opts, station: "boston" });
    const sanFrancisco = api.evalStation({ ...opts, station: "san-francisco" });
    const pensacola = api.evalStation({ ...opts, station: "pensacola" });

    drawCoastComparisonChart(byId("coasts-chart-canvas"), { boston, sanFrancisco, pensacola });
    renderConstituentBars(byId("coasts-boston-bars"), api.stationConstituents("boston"), 6);
    renderConstituentBars(byId("coasts-sf-bars"), api.stationConstituents("san-francisco"), 6);
    renderConstituentBars(byId("coasts-pensacola-bars"), api.stationConstituents("pensacola"), 6);
    updateCoastReadouts(boston, sanFrancisco, pensacola, byId);
  }
}

function stopLive() {
  playing = false;
  if (rafId) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
  syncControls();
}

function startLive() {
  if (!api || state.panel !== "month") return;
  stopLive();
  playing = true;
  syncControls();

  const tick = () => {
    if (!playing || !api) return;
    state = { ...state, hour: (state.hour + 1) % 720 };
    renderStatic();
    rafId = requestAnimationFrame(tick);
  };
  rafId = requestAnimationFrame(tick);
}

async function init() {
  wireEvents({
    getState: () => state,
    setState: (next) => {
      state = next;
    },
    isPlaying: () => playing,
    stopLive,
    startLive,
    renderStatic,
    onHashChange: () => {
      stopLive();
      state = parseHash(window.location.hash);
      renderStatic();
    },
    root: document,
    byId,
    win: window,
  });
  syncControls();
  try {
    api = await loadSky();
    showStatus("");
    renderStatic();
    document.body.dataset.ready = "true";
  } catch (err) {
    showStatus(`Failed to load sky WASM module: ${err.message}`, true);
  }
}

init();
