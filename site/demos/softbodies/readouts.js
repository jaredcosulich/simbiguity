// readouts.js — ABI readout slots and human formatting for the Soft Bodies demo.

/** Readout slot indices for `physics_softbody_readout`. */
export const READOUT = Object.freeze({
  time: 0,
  squash: 1,
  volumeError: 2,
  primaryDeflection: 3,
  secondaryDeflection: 4,
  plasticStrain: 5,
  tets: 6,
  pressing: 7,
});

/** Formats raw numeric readouts for display in the side panel. */
export function readoutText(r) {
  return {
    time: `${r.time.toFixed(2)} s`,
    squash: `${r.squash.toFixed(1)} %`,
    volumeError: `${r.volumeError.toFixed(2)} %`,
    primaryDeflection: `${r.primaryDeflection.toFixed(1)} mm`,
    secondaryDeflection: `${r.secondaryDeflection.toFixed(1)} mm`,
    plasticStrain: `${r.plasticStrain.toFixed(3)} %`,
    tets: `${Math.round(r.tets)}`,
  };
}
