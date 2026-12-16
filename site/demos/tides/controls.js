// controls.js — DOM control synchronization and event binding for the Tides demo.

import { PRESETS, applyPreset } from "./state.js";

/**
 * Synchronizes active tab buttons, visible panels, sliders, station picker,
 * play button label, and preset summary text with `state`.
 */
export function syncTabsAndControls(state, playing, root, byId) {
  for (const btn of root.querySelectorAll('[role="tab"]')) {
    const active = btn.dataset.panel === state.panel;
    btn.setAttribute("aria-selected", active ? "true" : "false");
  }
  for (const sec of root.querySelectorAll(".panel-section")) {
    sec.hidden = sec.dataset.panel !== state.panel;
  }

  const summary = byId("preset-summary");
  if (summary) {
    summary.textContent = (PRESETS[state.preset] && PRESETS[state.preset].summary) || "";
  }

  const stationSel = byId("station-select");
  if (stationSel) stationSel.value = state.station;

  const hourSlider = byId("hour-slider");
  if (hourSlider) hourSlider.value = String(Math.round(state.hour));
  const hourVal = byId("hour-val");
  if (hourVal) {
    const day = Math.floor(state.hour / 24);
    const hr = Math.round(state.hour) % 24;
    hourVal.textContent = `Day ${day}, ${String(hr).padStart(2, "0")}:00`;
  }

  const latSlider = byId("lat-slider");
  if (latSlider) latSlider.value = String(Math.round(state.latitude));
  const latVal = byId("lat-val");
  if (latVal) latVal.textContent = `${Math.round(state.latitude)}° N`;

  for (const btn of root.querySelectorAll(".play-toggle")) {
    btn.textContent = playing ? "Pause" : "Scrub month";
  }
}

/**
 * Binds tabs, preset buttons, station select, time/latitude sliders, play toggle,
 * and hashchange events to the demo coordinator callbacks.
 */
export function wireEvents({
  getState,
  setState,
  isPlaying,
  stopLive,
  startLive,
  renderStatic,
  onHashChange,
  root,
  byId,
  win,
}) {
  for (const btn of root.querySelectorAll('[role="tab"]')) {
    btn.addEventListener("click", () => {
      stopLive();
      const panel = btn.dataset.panel;
      const defaultPreset =
        panel === "bulges"
          ? "equator-vs-polar"
          : panel === "coasts"
            ? "coast-compare"
            : "spring-full";
      setState(applyPreset(getState(), defaultPreset));
      renderStatic();
    });
  }

  for (const btn of root.querySelectorAll("[data-preset]")) {
    btn.addEventListener("click", () => {
      stopLive();
      setState(applyPreset(getState(), btn.dataset.preset));
      renderStatic();
    });
  }

  const stationSel = byId("station-select");
  if (stationSel) {
    stationSel.addEventListener("change", () => {
      setState({ ...getState(), station: stationSel.value });
      renderStatic();
    });
  }

  const hourSlider = byId("hour-slider");
  if (hourSlider) {
    hourSlider.addEventListener("input", () => {
      stopLive();
      setState({ ...getState(), hour: Number(hourSlider.value) });
      renderStatic();
    });
  }

  const latSlider = byId("lat-slider");
  if (latSlider) {
    latSlider.addEventListener("input", () => {
      setState({ ...getState(), latitude: Number(latSlider.value) });
      renderStatic();
    });
  }

  for (const btn of root.querySelectorAll(".play-toggle")) {
    btn.addEventListener("click", () => {
      if (isPlaying()) stopLive();
      else startLive();
    });
  }

  if (win && typeof win.addEventListener === "function") {
    win.addEventListener("hashchange", onHashChange);
  }
}
