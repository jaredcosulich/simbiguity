// controls.js — Preset table, DOM control synchronization, and event wiring for the Signals demo.

import { parseHash } from "./state.js";

const byId = (id) => document.getElementById(id);

export const PRESETS = Object.freeze({
  "preset-clean": Object.freeze({
    humAmp: 0,
    noiseAmp: 0,
    notchOn: false,
    bandpassOn: false,
    robustScaleOn: false,
  }),
  "preset-buried": Object.freeze({
    humAmp: 1.8,
    noiseAmp: 1.4,
    notchOn: false,
    bandpassOn: false,
    robustScaleOn: false,
  }),
  "preset-restored": Object.freeze({
    humAmp: 1.8,
    noiseAmp: 1.4,
    notchOn: true,
    bandpassOn: true,
    bpLowHz: 6,
    bpHighHz: 18,
    zeroPhase: true,
    robustScaleOn: false,
  }),
  "preset-ubm": Object.freeze({
    humAmp: 1.8,
    noiseAmp: 1.4,
    notchOn: true,
    bandpassOn: true,
    bpLowHz: 1,
    bpHighHz: 40,
    zeroPhase: true,
    robustScaleOn: true,
  }),
  "preset-alias-130": Object.freeze({ toneHz: 130, aliasRateHz: 200 }),
  "preset-alias-ok": Object.freeze({ toneHz: 130, aliasRateHz: 320 }),
  "preset-alias-180": Object.freeze({ toneHz: 180, aliasRateHz: 200 }),
  "preset-trials-1": Object.freeze({ numTrials: 1, epochNoise: 2.0 }),
  "preset-trials-10": Object.freeze({ numTrials: 10, epochNoise: 2.0 }),
  "preset-trials-100": Object.freeze({ numTrials: 100, epochNoise: 2.0 }),
  "preset-sync-locked": Object.freeze({
    detuneHz: 0,
    phaseOffsetDeg: 45,
    driftStrength: 0,
    syncNoise: 0,
  }),
  "preset-sync-drift": Object.freeze({
    detuneHz: 0.55,
    phaseOffsetDeg: 0,
    driftStrength: 1.8,
    syncNoise: 0.15,
  }),
  "preset-sync-uncoupled": Object.freeze({
    detuneHz: 1.1,
    phaseOffsetDeg: 0,
    driftStrength: 2.5,
    syncNoise: 0.8,
  }),
});

export function applyPreset(state, presetId) {
  const patch = PRESETS[presetId];
  if (!patch) return state;
  return { ...state, ...patch };
}

export function clampBandpassPair(bpLowHz, bpHighHz, edited) {
  let low = bpLowHz;
  let high = bpHighHz;
  if (edited === "low" && high <= low + 1) {
    high = Math.min(45, low + 2);
  } else if (edited === "high" && low >= high - 1) {
    low = Math.max(1, high - 2);
  }
  return { bpLowHz: low, bpHighHz: high };
}

export function setActiveTab(view) {
  document.querySelectorAll("[data-view-tab]").forEach((btn) => {
    const active = btn.dataset.viewTab === view;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-selected", String(active));
  });
  document.querySelectorAll("[data-view-panel]").forEach((panel) => {
    panel.hidden = panel.dataset.viewPanel !== view;
  });
}

export function syncControlsFromState(state) {
  setActiveTab(state.view);

  byId("f-hum").value = String(state.humAmp);
  byId("f-hum-val").textContent = state.humAmp.toFixed(1);
  byId("f-noise").value = String(state.noiseAmp);
  byId("f-noise-val").textContent = state.noiseAmp.toFixed(1);
  byId("f-bplow").value = String(state.bpLowHz);
  byId("f-bplow-val").textContent = `${Math.round(state.bpLowHz)} Hz`;
  byId("f-bphigh").value = String(state.bpHighHz);
  byId("f-bphigh-val").textContent = `${Math.round(state.bpHighHz)} Hz`;
  byId("f-notch").checked = state.notchOn;
  byId("f-bandpass").checked = state.bandpassOn;
  byId("f-zerophase").checked = state.zeroPhase;
  byId("f-robust").checked = state.robustScaleOn;

  byId("a-tone").value = String(state.toneHz);
  byId("a-tone-val").textContent = `${Math.round(state.toneHz)} Hz`;
  byId("a-rate").value = String(state.aliasRateHz);
  byId("a-rate-val").textContent = `${Math.round(state.aliasRateHz)} Hz`;

  byId("e-trials").value = String(state.numTrials);
  byId("e-trials-val").textContent = String(Math.round(state.numTrials));
  byId("e-noise").value = String(state.epochNoise);
  byId("e-noise-val").textContent = state.epochNoise.toFixed(1);

  byId("s-detune").value = String(state.detuneHz);
  byId("s-detune-val").textContent = `${state.detuneHz.toFixed(2)} Hz`;
  byId("s-phase").value = String(state.phaseOffsetDeg);
  byId("s-phase-val").textContent = `${Math.round(state.phaseOffsetDeg)}°`;
  byId("s-drift").value = String(state.driftStrength);
  byId("s-drift-val").textContent = `${state.driftStrength.toFixed(1)} rad`;
  byId("s-noise").value = String(state.syncNoise);
  byId("s-noise-val").textContent = state.syncNoise.toFixed(2);
}

function wireRange(id, getState, field, render) {
  byId(id).addEventListener("input", (e) => {
    getState()[field] = Number(e.target.value);
    render(true);
  });
}

function wireCheckbox(id, getState, field, render) {
  byId(id).addEventListener("change", (e) => {
    getState()[field] = e.target.checked;
    render(true);
  });
}

export function wireControls(getState, setState, render) {
  document.querySelectorAll("[data-view-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      getState().view = btn.dataset.viewTab;
      render(true);
    });
  });

  wireRange("f-hum", getState, "humAmp", render);
  wireRange("f-noise", getState, "noiseAmp", render);
  byId("f-bplow").addEventListener("input", (e) => {
    const s = getState();
    const pair = clampBandpassPair(Number(e.target.value), s.bpHighHz, "low");
    s.bpLowHz = pair.bpLowHz;
    s.bpHighHz = pair.bpHighHz;
    render(true);
  });
  byId("f-bphigh").addEventListener("input", (e) => {
    const s = getState();
    const pair = clampBandpassPair(s.bpLowHz, Number(e.target.value), "high");
    s.bpLowHz = pair.bpLowHz;
    s.bpHighHz = pair.bpHighHz;
    render(true);
  });
  wireCheckbox("f-notch", getState, "notchOn", render);
  wireCheckbox("f-bandpass", getState, "bandpassOn", render);
  wireCheckbox("f-zerophase", getState, "zeroPhase", render);
  wireCheckbox("f-robust", getState, "robustScaleOn", render);

  wireRange("a-tone", getState, "toneHz", render);
  wireRange("a-rate", getState, "aliasRateHz", render);
  wireRange("e-trials", getState, "numTrials", render);
  wireRange("e-noise", getState, "epochNoise", render);
  wireRange("s-detune", getState, "detuneHz", render);
  wireRange("s-phase", getState, "phaseOffsetDeg", render);
  wireRange("s-drift", getState, "driftStrength", render);
  wireRange("s-noise", getState, "syncNoise", render);

  for (const presetId of Object.keys(PRESETS)) {
    byId(presetId).addEventListener("click", () => {
      setState(applyPreset(getState(), presetId));
      render(true);
    });
  }

  window.addEventListener("hashchange", () => {
    setState(parseHash(window.location.hash));
    render(false);
  });
}
