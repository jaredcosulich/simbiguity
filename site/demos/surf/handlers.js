// handlers.js — builds UI action handlers for the coastal surf showcase
// (preset selection, swell/beach sliders, dye tracers, pause/reset).

import { syncControls, syncInputs } from "./controls.js";
import { PRESET_INFO } from "./state.js";

/** Creates the preset patch object that preserves the current `paused` mode. */
export function buildPresetPatch(preset, paused) {
  const info = PRESET_INFO[preset] || PRESET_INFO.plunging;
  return {
    preset: info.slug,
    height: info.height,
    period: info.period,
    angle: info.angle,
    slope: info.slope,
    hour: info.hour,
    dye: info.dye,
    yaw: null,
    pitch: null,
    dist: null,
    fixedTime: null,
    still: paused,
  };
}

/** Creates the reset patch object restoring active preset defaults in live mode. */
export function buildResetPatch(preset) {
  const info = PRESET_INFO[preset] || PRESET_INFO.plunging;
  return {
    height: info.height,
    period: info.period,
    angle: info.angle,
    slope: info.slope,
    hour: info.hour,
    dye: info.dye,
    yaw: null,
    pitch: null,
    dist: null,
    fixedTime: null,
    still: false,
  };
}

/** Builds the DOM event handler map bound by `bindControls`. */
export function createSurfHandlers({
  doc,
  getState,
  setState,
  getPaused,
  setPaused,
  getSim,
  go,
  updateHash,
  refreshFrame,
  clearStepTimer,
  scheduleNextStep,
}) {
  return {
    onPreset: (preset) => {
      go(buildPresetPatch(preset, getPaused()));
    },
    onParam: (key, value) => {
      const next = { ...getState(), [key]: value, fixedTime: null };
      setState(next);
      syncInputs(doc, next);
      updateHash();
      getSim()?.setParams(next.height, next.period, next.angle, next.slope, next.hour);
      refreshFrame();
    },
    onDropDye: () => {
      setState({ ...getState(), dye: true });
      updateHash();
      getSim()?.dropDyeDefault();
      refreshFrame();
    },
    onClearDye: () => {
      setState({ ...getState(), dye: false });
      updateHash();
      getSim()?.clearDye();
      refreshFrame();
    },
    onTogglePause: () => {
      const nextPaused = !getPaused();
      setPaused(nextPaused);
      const next = { ...getState(), still: nextPaused, fixedTime: null };
      setState(next);
      syncControls(doc, next, nextPaused);
      updateHash();
      if (nextPaused) clearStepTimer();
      else scheduleNextStep();
    },
    onReset: () => {
      go(buildResetPatch(getState().preset));
    },
  };
}
