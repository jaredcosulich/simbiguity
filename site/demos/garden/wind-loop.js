// wind-loop.js — requestAnimationFrame wind animation loop and non-default
// scene state override application for the Botanical Garden demo.

import { defaultSceneState, isFallScene } from "./state.js";

/**
 * Manages the bounded-dt `requestAnimationFrame` loop that advances wind
 * gusts, branch sway, and grass blade oscillators whenever wind is active.
 */
export function createWindLoop({
  isActive,
  onTick,
  requestFrame = (fn) => requestAnimationFrame(fn),
  cancelFrame = (id) => cancelAnimationFrame(id),
}) {
  let rafId = 0;
  let lastFrameMs = 0;

  const stop = () => {
    if (rafId) {
      cancelFrame(rafId);
      rafId = 0;
    }
    lastFrameMs = 0;
  };

  const ensure = () => {
    if (!isActive()) {
      stop();
      return;
    }
    if (rafId) return;
    const tick = (now) => {
      rafId = 0;
      if (!isActive()) return;
      const dt = lastFrameMs
        ? Math.min(0.05, Math.max(0.004, (now - lastFrameMs) / 1000))
        : 1 / 60;
      lastFrameMs = now;
      onTick(dt);
      rafId = requestFrame(tick);
    };
    rafId = requestFrame(tick);
  };

  return { ensure, stop };
}

/**
 * Applies any URL-hash / user overrides that differ from the scene preset's
 * defaults onto a freshly constructed `GardenScene`, warming up positive wind
 * overrides deterministically so the first frame already shows sway.
 */
export function applySceneOverrides(sim, state) {
  const def = defaultSceneState(state.scene);
  if (state.competition !== def.competition) sim.setCompetition(state.competition);
  if (Math.round(state.doy) !== def.doy || Math.abs(state.temp - def.temp) > 0.05) {
    sim.setSeason(state.doy, state.temp);
  }
  if (Math.abs(state.hour - def.hour) > 0.02) sim.setSunHour(state.hour);
  if (Math.abs(state.wind - def.wind) > 0.05) {
    sim.setWind(state.wind);
    if (state.wind > 0.05) sim.stepWind(1.8);
  }
  if (isFallScene(state.scene)) {
    if (state.fallMode && state.fallMode !== def.fallMode) {
      sim.setFallMode(state.fallMode);
    }
    if (state.probeKind && state.probeKind !== def.probeKind) {
      sim.dropSingle(state.probeKind);
    }
  }
  if (Math.abs((state.drought ?? 0) - (def.drought ?? 0)) > 0.02) {
    sim.setDrought(state.drought ?? 0);
  }
  if (state.dist != null && typeof sim.zoom === "function") {
    const defDist = state.scene === "meadow-gusts" ? 12.6 : 17.5;
    sim.zoom(state.dist / defDist);
  }
}
