// handlers.js — interactive control callbacks and growth timer for the Garden demo.

import { createRootHandlers } from "./root-handlers.js";
import { defaultSceneState } from "./state.js";
import { createTrunkHandlers } from "./trunk-handlers.js";

function createGrowthHandlers({
  getState,
  getSim,
  draw,
  sync,
  commit,
  stopGrow,
  getGrowTimer,
  setGrowTimer,
  schedule,
}) {
  return {
    onAge: (age) => {
      stopGrow();
      const state = getState();
      state.age = age;
      getSim().setAge(age);
      commit(false);
    },
    onStepYear: () => {
      stopGrow();
      const state = getState();
      if (state.age < 60) {
        state.age += 1;
        getSim().growYear();
        commit(false);
      }
    },
    onResetSeedling: () => {
      stopGrow();
      const state = getState();
      state.age = 1;
      getSim().setAge(1);
      commit(false);
    },
    onToggleGrow: () => {
      if (getGrowTimer() !== null) {
        stopGrow();
        sync(false);
        return;
      }
      const state = getState();
      if (state.age >= 50) {
        state.age = 1;
        getSim().setAge(1);
        draw();
      }
      sync(true);
      setGrowTimer(schedule(() => {
        const cur = getState();
        if (cur.age >= 50) {
          stopGrow();
          sync(false);
          return;
        }
        cur.age += 1;
        getSim().growYear();
        sync(true);
        draw();
      }, 140));
    },
  };
}

function createEnvironmentHandlers({
  getState,
  getSim,
  drawProbe,
  updateHash,
  sync,
  commit,
  isGrowing,
}) {
  return {
    onDoy: (doy) => {
      const state = getState();
      state.doy = doy;
      getSim().setSeason(state.doy, state.temp);
      commit(isGrowing());
    },
    onTemp: (temp) => {
      const state = getState();
      state.temp = temp;
      getSim().setSeason(state.doy, state.temp);
      commit(isGrowing());
    },
    onSeasonPreset: (doy, temp) => {
      const state = getState();
      state.doy = doy;
      state.temp = temp;
      getSim().setSeason(state.doy, state.temp);
      commit(isGrowing());
    },
    onHour: (hour) => {
      const state = getState();
      state.hour = hour;
      getSim().setSunHour(hour);
      commit(isGrowing());
    },
    onWind: (speed) => {
      const state = getState();
      state.wind = speed;
      const sim = getSim();
      sim.setWind(speed);
      if (speed > 0 && state.still) {
        sim.stepWind(1.8);
      } else if (speed > 0) {
        sim.stepWind(0.05);
      }
      commit(isGrowing());
    },
    onFallMode: (mode) => {
      const state = getState();
      state.fallMode = mode;
      getSim().setFallMode(mode);
      commit(isGrowing());
    },
    onDropSingle: (kind) => {
      const state = getState();
      state.probeKind = kind;
      getSim().dropSingle(kind);
      updateHash();
      sync(isGrowing());
      drawProbe();
    },
  };
}

/**
 * Builds the handler table passed to `bindControls` and exposes `stopGrow()`
 * for scene rebuilds. Keeps DOM event logic pure and testable in Node.
 */
export function createGardenHandlers({
  getState,
  setState,
  getSim,
  rebuild,
  draw,
  drawProbe = draw,
  updateHash,
  sync,
  schedule = (fn, ms) => setInterval(fn, ms),
  cancel = (id) => clearInterval(id),
  defer = (fn) => setTimeout(fn, 0),
}) {
  let growTimer = null;

  const stopGrow = () => {
    if (growTimer !== null) {
      cancel(growTimer);
      growTimer = null;
    }
  };

  const isGrowing = () => growTimer !== null;

  const commit = (growing) => {
    updateHash();
    sync(growing);
    draw();
  };

  const handlers = {
    onScene: (scene) => {
      stopGrow();
      setState(defaultSceneState(scene));
      updateHash();
      sync(false);
      defer(() => { rebuild(); });
    },
    onSpecies: (species) => {
      stopGrow();
      const state = getState();
      const sim = getSim();
      state.species = species;
      sim.setSpecies(species);
      sim.setCompetition(state.competition);
      sim.setSeason(state.doy, state.temp);
      sim.setSunHour(state.hour);
      commit(false);
    },
    onCompetition: (comp) => {
      stopGrow();
      const state = getState();
      state.competition = comp;
      getSim().setCompetition(comp);
      commit(false);
    },
    ...createGrowthHandlers({
      getState,
      getSim,
      draw,
      sync,
      commit,
      stopGrow,
      getGrowTimer: () => growTimer,
      setGrowTimer: (id) => { growTimer = id; },
      schedule,
    }),
    ...createEnvironmentHandlers({
      getState,
      getSim,
      drawProbe,
      updateHash,
      sync,
      commit,
      isGrowing,
    }),
    ...createRootHandlers({ getState, getSim, commit, isGrowing }),
    ...createTrunkHandlers({ getState, setState, stopGrow, commit, updateHash, sync, defer, rebuild }),
  };

  return { handlers, stopGrow, isGrowing };
}
