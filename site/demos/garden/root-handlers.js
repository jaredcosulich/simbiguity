// root-handlers.js — watering-can, drought, root-stepping, and reset callbacks
// for the Garden demo's underground soil-and-root subsystem.

const SCENE_ROOT_MODE = Object.freeze({
  "root-hydrotropism": "hydrotropism",
  "root-drought": "drought",
  "root-competition": "competition",
});

/**
 * Builds the root-and-soil interactive callbacks (`onDrought`, `onWaterSoil`,
 * `onStepRoots`, `onResetRoots`) composed by `createGardenHandlers`.
 */
export function createRootHandlers({ getState, getSim, commit, isGrowing }) {
  return {
    onDrought: (drought) => {
      const state = getState();
      state.drought = drought;
      getSim().setDrought(drought);
      commit(isGrowing());
    },
    onWaterSoil: (xFrac, depthFrac, amount = 1.2) => {
      const state = getState();
      const sim = getSim();
      sim.waterSoil(xFrac, depthFrac, amount);
      const r = sim.readouts();
      if (typeof r.droughtLevel === "number") {
        state.drought = r.droughtLevel;
      }
      commit(isGrowing());
    },
    onStepRoots: (dtDays) => {
      getSim().stepRoots(dtDays);
      commit(isGrowing());
    },
    onResetRoots: () => {
      const state = getState();
      const mode = SCENE_ROOT_MODE[state.scene] || "taproot";
      const sim = getSim();
      sim.resetRoots(mode);
      const r = sim.readouts();
      if (typeof r.droughtLevel === "number") {
        state.drought = r.droughtLevel;
      }
      commit(isGrowing());
    },
  };
}
