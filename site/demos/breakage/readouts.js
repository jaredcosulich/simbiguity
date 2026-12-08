// readouts.js — ABI readout slots and human formatting for the Breakage demo.

/** Readout slot indices for `physics_breakage_readout`. */
export const READOUT = Object.freeze({
  time: 0,
  dropHeight: 1,
  floorId: 2,
  totalPieces: 3,
  fractureCount: 4,
  peakStressMpa: 5,
  strengthMpa: 6,
  impactEnergyJ: 7,
  glassPieces: 8,
  porcelainPieces: 9,
  brassPieces: 10,
});

const FLOOR_NAMES = ["Stone (granite)", "Oak", "Wool carpet"];

/** Formats raw numeric readouts for display in the side panel. */
export function readoutText(r) {
  const floorIdx = Math.round(r.floorId);
  return {
    time: `${r.time.toFixed(2)} s`,
    floor: FLOOR_NAMES[floorIdx] ?? "Stone (granite)",
    totalPieces: `${Math.round(r.totalPieces)}`,
    glassPieces: r.glassPieces > 0 ? `${Math.round(r.glassPieces)}` : "–",
    porcelainPieces: r.porcelainPieces > 0 ? `${Math.round(r.porcelainPieces)}` : "–",
    brassPieces: r.brassPieces > 0 ? `${Math.round(r.brassPieces)}` : "–",
    peakStress: r.peakStressMpa > 0 ? `${r.peakStressMpa.toFixed(1)} MPa` : "below threshold",
    strength: r.strengthMpa > 0 ? `${r.strengthMpa.toFixed(1)} MPa` : "–",
    impactEnergy: r.impactEnergyJ > 0 ? `${r.impactEnergyJ.toFixed(2)} J` : "0.00 J",
  };
}
