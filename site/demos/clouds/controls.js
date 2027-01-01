// controls.js — DOM control synchronization and pointer/input event wiring
// for the "Moist Air & Cumulus Clouds" demo.

import { PRESETS, applyPreset, defaultPresetForPanel, parseHash } from "./state.js";
import { formatControlLabels } from "./readouts.js";
import { clientXToSurfaceTemp, hitTestSurfaceHandle } from "./render-parcel.js";

/**
 * Synchronizes panel tabs, preset buttons, 3D viewport header, range slider
 * values, and formatted numeric labels with `state`.
 */
export function syncControls(state, doc = document) {
  const getEl = (id) => doc.getElementById(id);

  doc.querySelectorAll("[data-panel]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.panel === state.panel));
  });
  doc.querySelectorAll("[data-panel-section]").forEach((sec) => {
    sec.hidden = sec.dataset.panelSection !== state.panel;
  });
  doc.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  });

  const preset = PRESETS[state.preset];
  const sumEl = getEl("preset-summary");
  if (sumEl) {
    sumEl.textContent = preset ? preset.summary : "Explore moist air thermodynamics.";
  }

  const panel3d = getEl("clouds-3d-panel");
  if (panel3d) {
    panel3d.hidden = state.panel === "jar";
    const title3d = getEl("clouds-3d-title");
    if (title3d) {
      title3d.textContent =
        state.panel === "night"
          ? "3D Nocturnal Valley & Radiation Fog"
          : "3D Volumetric Cumulus & Valley Atmosphere";
    }
  }

  const values = {
    "parcel-temp": String(state.surfaceTempC),
    "parcel-dew": String(state.surfaceDewPointC),
    "parcel-lapse": String(state.envLapseKPerKm),
    "parcel-cap": String(state.capStrengthC),
    "night-lw": String(state.netLongwave),
    "night-cloud": String(Math.round(state.cloudCover * 100)),
    "night-wind": String(state.windSpeed),
    "night-td": String(state.nightDewPointC),
    "night-hour": String(state.inspectHour),
    "jar-water": String(state.jarWaterTempC),
    "jar-air": String(state.jarAirTempC),
    "jar-lid": String(state.jarLidTempC),
    "jar-rh": String(Math.round(state.jarInitialRh * 100)),
  };
  for (const [id, val] of Object.entries(values)) {
    const el = getEl(id);
    if (el) el.value = val;
  }

  for (const [id, text] of Object.entries(formatControlLabels(state))) {
    const el = getEl(id);
    if (el) el.textContent = text;
  }
}

/**
 * Binds pointer drag interaction on the Skew-T surface temperature (`T`) and
 * dew-point (`T_d`) handles, snapping to 0.5 °C increments.
 */
export function bindSkewTDrag(canvas, getState, onChange) {
  if (!canvas) return;
  let activeDrag = null;
  canvas.addEventListener("pointerdown", (e) => {
    const hit = hitTestSurfaceHandle(canvas, e.clientX, e.clientY, getState());
    if (!hit) return;
    activeDrag = hit;
    if (typeof canvas.setPointerCapture === "function") {
      canvas.setPointerCapture(e.pointerId);
    }
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!activeDrag) return;
    const state = getState();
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
    onChange();
  });
  const endDrag = () => {
    activeDrag = null;
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);
}

/**
 * Wires panel tabs, preset buttons, all 13 range sliders, Skew-T pointer
 * dragging, and window `hashchange` / `resize` listeners.
 */
export function bindEvents({
  doc = document,
  win = window,
  getState,
  setState,
  updateUrl,
  evaluateAndRender,
}) {
  const getEl = (id) => doc.getElementById(id);
  const onChange = () => {
    updateUrl();
    evaluateAndRender();
  };

  doc.querySelectorAll("[data-panel]").forEach((btn) => {
    btn.addEventListener("click", () => {
      setState(applyPreset(getState(), defaultPresetForPanel(btn.dataset.panel)));
      onChange();
    });
  });

  doc.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      setState(applyPreset(getState(), btn.dataset.preset));
      onChange();
    });
  });

  const bindRange = (id, key, scale = 1, after) => {
    const el = getEl(id);
    if (!el) return;
    el.addEventListener("input", (e) => {
      const state = getState();
      state[key] = Number(e.target.value) * scale;
      if (after) after(state);
      onChange();
    });
  };

  bindRange("parcel-temp", "surfaceTempC", 1, (s) => {
    if (s.surfaceDewPointC > s.surfaceTempC) s.surfaceDewPointC = s.surfaceTempC;
  });
  bindRange("parcel-dew", "surfaceDewPointC", 1, (s) => {
    if (s.surfaceDewPointC > s.surfaceTempC) s.surfaceTempC = s.surfaceDewPointC;
  });
  bindRange("parcel-lapse", "envLapseKPerKm");
  bindRange("parcel-cap", "capStrengthC", 1, (s) => {
    if (s.capStrengthC > 0 && s.capAltitudeM <= 0) s.capAltitudeM = 2600.0;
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

  bindSkewTDrag(getEl("parcel-skewt-canvas"), getState, onChange);

  win.addEventListener("hashchange", () => {
    setState(parseHash(win.location.hash));
    evaluateAndRender();
  });
  win.addEventListener("resize", () => evaluateAndRender());
}
