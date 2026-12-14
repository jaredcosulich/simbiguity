// trunk-handlers.js — interactive handlers for the "Cut the trunk" growth-ring view.

import { defaultSceneState } from "./state.js";

/**
 * Builds the handler entries specific to the "Cut the trunk" dendrochronology
 * view so `createGardenHandlers` stays concise and modular.
 */
export function createTrunkHandlers({
  getState,
  setState,
  stopGrow,
  commit,
  updateHash,
  sync,
  defer,
  rebuild,
}) {
  return {
    onCutTrunk: () => {
      stopGrow();
      const prevSpecies = getState().species;
      const next = defaultSceneState("cut-trunk");
      next.species = prevSpecies;
      setState(next);
      updateHash();
      sync(false);
      defer(() => { rebuild(); });
    },
    onTrunkView: (trunkView) => {
      const state = getState();
      state.trunkView = trunkView;
      commit(false);
    },
    onTrunkSpecies: (species) => {
      const state = getState();
      state.species = species;
      commit(false);
    },
    onDroughtStart: (droughtStart) => {
      const state = getState();
      state.droughtStart = Math.round(droughtStart);
      commit(false);
    },
    onDroughtSeverity: (droughtSeverity) => {
      const state = getState();
      state.droughtSeverity = droughtSeverity;
      commit(false);
    },
    onSampleShift: (sampleShift) => {
      const state = getState();
      state.sampleShift = Math.round(sampleShift);
      commit(false);
    },
  };
}
