// Tab, preset, slider, and play/pause control bindings for the Rhythms demo.

import { PRESETS, defaultState, parseHash } from "./state.js";

/** Maps a panel tab name to its default preset id. */
export function defaultPresetForPanel(panel) {
  if (panel === "fireflies") return "synchronised";
  if (panel === "pair") return "locked-in-phase";
  return "alpha";
}

/** Synchronises tabs, visible panel section, summary text, and control values. */
export function syncTabsAndControls(
  state,
  playing,
  root = document,
  byId = (id) => root.getElementById(id),
) {
  for (const btn of root.querySelectorAll(".tabs button[data-panel]")) {
    const active = btn.dataset.panel === state.panel;
    btn.setAttribute("aria-selected", active ? "true" : "false");
  }
  for (const sec of root.querySelectorAll(".panel-section")) {
    sec.hidden = sec.dataset.panel !== state.panel;
  }

  const presetObj = PRESETS[state.preset];
  const noteEl = byId("preset-summary");
  if (noteEl && presetObj && presetObj.panel === state.panel) {
    noteEl.textContent = presetObj.summary;
  }

  byId("k-slider").value = String(state.k);
  byId("k-val").textContent = state.k.toFixed(2);
  byId("gamma-slider").value = String(state.gamma);
  byId("gamma-val").textContent = state.gamma.toFixed(2);

  byId("pair-k-slider").value = String(state.pairK);
  byId("pair-k-val").textContent = state.pairK.toFixed(2);
  byId("pair-dw-slider").value = String(state.dw);
  byId("pair-dw-val").textContent = state.dw.toFixed(2);
  byId("pair-anti").checked = state.antiPhase;

  byId("cortex-input-slider").value = String(state.input);
  byId("cortex-input-val").textContent = `${Math.round(state.input)} s⁻¹`;
  byId("cortex-noise-slider").value = String(state.cortexNoise);
  byId("cortex-noise-val").textContent = state.cortexNoise.toFixed(1);

  for (const btn of root.querySelectorAll(".play-toggle")) {
    btn.textContent = playing ? "Pause" : "Play live";
  }
}

/** Binds tab buttons, preset buttons, sliders, play toggles, and hashchange. */
export function wireEvents({
  getState,
  setState,
  isPlaying,
  stopLive,
  startLive,
  renderStatic,
  syncControls,
  root = document,
  byId = (id) => root.getElementById(id),
  win = window,
}) {
  for (const btn of root.querySelectorAll(".tabs button[data-panel]")) {
    btn.addEventListener("click", () => {
      stopLive();
      setState(defaultState(defaultPresetForPanel(btn.dataset.panel)));
      renderStatic();
    });
  }

  for (const btn of root.querySelectorAll("button[data-preset]")) {
    btn.addEventListener("click", () => {
      stopLive();
      setState(defaultState(btn.dataset.preset));
      renderStatic();
    });
  }

  byId("k-slider").addEventListener("input", (e) => {
    getState().k = Number(e.target.value);
    if (!isPlaying()) renderStatic();
    else syncControls();
  });
  byId("gamma-slider").addEventListener("input", (e) => {
    getState().gamma = Number(e.target.value);
    stopLive();
    renderStatic();
  });

  byId("pair-k-slider").addEventListener("input", (e) => {
    getState().pairK = Number(e.target.value);
    if (!isPlaying()) renderStatic();
    else syncControls();
  });
  byId("pair-dw-slider").addEventListener("input", (e) => {
    getState().dw = Number(e.target.value);
    if (!isPlaying()) renderStatic();
    else syncControls();
  });
  byId("pair-anti").addEventListener("change", (e) => {
    getState().antiPhase = e.target.checked;
    if (!isPlaying()) renderStatic();
    else syncControls();
  });

  byId("cortex-input-slider").addEventListener("input", (e) => {
    getState().input = Number(e.target.value);
    renderStatic();
  });
  byId("cortex-noise-slider").addEventListener("input", (e) => {
    getState().cortexNoise = Number(e.target.value);
    renderStatic();
  });

  for (const btn of root.querySelectorAll(".play-toggle")) {
    btn.addEventListener("click", () => {
      if (isPlaying()) stopLive();
      else startLive();
    });
  }

  win.addEventListener("hashchange", () => {
    stopLive();
    setState(parseHash(win.location.hash));
    renderStatic();
  });
}
