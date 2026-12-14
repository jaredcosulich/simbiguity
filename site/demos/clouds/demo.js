import { loadWeather } from "../../js/engines/weather.js";
import {
  PRESETS,
  applyPreset,
  defaultPresetForPanel,
  parseHash,
  serializeHash,
} from "./state.js";
import {
  formatControlLabels,
  formatJarReadouts,
  formatNightReadouts,
  formatParcelReadouts,
  renderReadoutsHtml,
  sampleNightAtHour,
} from "./readouts.js";
import {
  clientXToSurfaceTemp,
  drawCumulusColumn,
  drawSkewT,
  hitTestSurfaceHandle,
} from "./render-parcel.js";
import { drawNightChart, drawNightScene } from "./render-night.js";
import { drawJarChart, drawJarVessel } from "./render-jar.js";

let engine = null;
let state = parseHash(window.location.hash);
let activeDrag = null;

const $ = (id) => document.getElementById(id);

function setStatus(msg, isError = false) {
  const el = $("status-msg");
  if (!el) return;
  if (!msg) {
    el.hidden = true;
    el.textContent = "";
    el.classList.remove("error");
    return;
  }
  el.hidden = false;
  el.textContent = msg;
  el.classList.toggle("error", isError);
}

function renderReadouts(containerId, pairs) {
  const el = $(containerId);
  if (!el) return;
  el.innerHTML = renderReadoutsHtml(pairs);
}

function syncControls() {
  document.querySelectorAll("[data-panel]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.panel === state.panel));
  });
  document.querySelectorAll("[data-panel-section]").forEach((sec) => {
    sec.hidden = sec.dataset.panelSection !== state.panel;
  });
  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  });

  const preset = PRESETS[state.preset];
  const sumEl = $("preset-summary");
  if (sumEl) {
    sumEl.textContent = preset ? preset.summary : "Explore moist air thermodynamics.";
  }

  $("parcel-temp").value = String(state.surfaceTempC);
  $("parcel-dew").value = String(state.surfaceDewPointC);
  $("parcel-lapse").value = String(state.envLapseKPerKm);
  $("parcel-cap").value = String(state.capStrengthC);
  $("night-lw").value = String(state.netLongwave);
  $("night-cloud").value = String(Math.round(state.cloudCover * 100));
  $("night-wind").value = String(state.windSpeed);
  $("night-td").value = String(state.nightDewPointC);
  $("night-hour").value = String(state.inspectHour);
  $("jar-water").value = String(state.jarWaterTempC);
  $("jar-air").value = String(state.jarAirTempC);
  $("jar-lid").value = String(state.jarLidTempC);
  $("jar-rh").value = String(Math.round(state.jarInitialRh * 100));

  for (const [id, text] of Object.entries(formatControlLabels(state))) {
    const el = $(id);
    if (el) el.textContent = text;
  }
}

function evaluateAndRender() {
  if (!engine) return;
  syncControls();
  try {
    if (state.panel === "parcel") {
      const data = engine.evalParcel({
        surfaceTempC: state.surfaceTempC,
        surfaceDewPointC: state.surfaceDewPointC,
        envLapseKPerKm: state.envLapseKPerKm,
        capAltitudeM: state.capStrengthC > 0.05 ? Math.max(1800, state.capAltitudeM || 2600) : 0,
        capStrengthC: state.capStrengthC,
        tropopauseM: state.tropopauseM,
      });
      drawSkewT($("parcel-skewt-canvas"), data, state);
      drawCumulusColumn($("parcel-cloud-canvas"), data);
      renderReadouts("parcel-readouts", formatParcelReadouts(data.summary));
    } else if (state.panel === "night") {
      const data = engine.evalNight({
        initialSurfaceC: state.initialSurfaceC,
        initialAirC: state.initialAirC,
        dewPointC: Math.min(state.nightDewPointC, state.initialAirC),
        netLongwave: state.netLongwave,
        cloudCover: state.cloudCover,
        windSpeed: state.windSpeed,
        hours: state.nightHours,
        seed: 42,
      });
      drawNightScene($("night-scene-canvas"), data, state);
      drawNightChart($("night-chart-canvas"), data, state);
      const pt = sampleNightAtHour(data.series, state.inspectHour);
      renderReadouts("night-readouts", formatNightReadouts(data.summary, pt));
    } else {
      const data = engine.evalJar({
        waterTempC: state.jarWaterTempC,
        airTempC: state.jarAirTempC,
        lidTempC: state.jarLidTempC,
        initialRh: state.jarInitialRh,
        minutes: state.jarMinutes,
        seed: 42,
      });
      drawJarVessel($("jar-vessel-canvas"), data, state);
      drawJarChart($("jar-chart-canvas"), data);
      renderReadouts("jar-readouts", formatJarReadouts(data.summary));
    }
    setStatus("");
  } catch (err) {
    setStatus(`Simulation error: ${err.message}`, true);
  }
}

function updateUrl() {
  const next = serializeHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

function bindSkewTDrag() {
  const canvas = $("parcel-skewt-canvas");
  if (!canvas) return;
  canvas.addEventListener("pointerdown", (e) => {
    const hit = hitTestSurfaceHandle(canvas, e.clientX, e.clientY, state);
    if (!hit) return;
    activeDrag = hit;
    canvas.setPointerCapture(e.pointerId);
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!activeDrag) return;
    const raw = clientXToSurfaceTemp(canvas, e.clientX);
    const snapped = Math.round(raw * 2) / 2;
    if (activeDrag === "temp") {
      state.surfaceTempC = Math.min(40, Math.max(0, snapped));
      if (state.surfaceDewPointC > state.surfaceTempC) {
        state.surfaceDewPointC = state.surfaceTempC;
      }
    } else {
      state.surfaceDewPointC = Math.min(state.surfaceTempC, Math.max(-10, snapped));
    }
    updateUrl();
    evaluateAndRender();
  });
  const endDrag = () => {
    activeDrag = null;
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);
}

function bindEvents() {
  document.querySelectorAll("[data-panel]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state = applyPreset(state, defaultPresetForPanel(btn.dataset.panel));
      updateUrl();
      evaluateAndRender();
    });
  });

  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state = applyPreset(state, btn.dataset.preset);
      updateUrl();
      evaluateAndRender();
    });
  });

  const bindRange = (id, key, scale = 1, after) => {
    $(id).addEventListener("input", (e) => {
      state[key] = Number(e.target.value) * scale;
      if (after) after();
      updateUrl();
      evaluateAndRender();
    });
  };

  bindRange("parcel-temp", "surfaceTempC", 1, () => {
    if (state.surfaceDewPointC > state.surfaceTempC) {
      state.surfaceDewPointC = state.surfaceTempC;
    }
  });
  bindRange("parcel-dew", "surfaceDewPointC", 1, () => {
    if (state.surfaceDewPointC > state.surfaceTempC) {
      state.surfaceTempC = state.surfaceDewPointC;
    }
  });
  bindRange("parcel-lapse", "envLapseKPerKm");
  bindRange("parcel-cap", "capStrengthC", 1, () => {
    if (state.capStrengthC > 0 && state.capAltitudeM <= 0) {
      state.capAltitudeM = 2600.0;
    }
  });
  bindRange("night-lw", "netLongwave");
  bindRange("night-cloud", "cloudCover", 0.01);
  bindRange("night-wind", "windSpeed");
  bindRange("night-td", "nightDewPointC");
  bindRange("night-hour", "inspectHour");
  bindRange("jar-water", "jarWaterTempC");
  bindRange("jar-air", "jarAirTempC");
  bindRange("jar-lid", "jarLidTempC");
  bindRange("jar-rh", "jarInitialRh", 0.01);

  bindSkewTDrag();

  window.addEventListener("hashchange", () => {
    state = parseHash(window.location.hash);
    evaluateAndRender();
  });
  window.addEventListener("resize", () => evaluateAndRender());
}

async function init() {
  setStatus("Loading simbiguity-weather WebAssembly engine…");
  try {
    engine = await loadWeather();
    bindEvents();
    evaluateAndRender();
  } catch (err) {
    setStatus(`Failed to load simbiguity-weather WASM: ${err.message}`, true);
  }
}

init();
