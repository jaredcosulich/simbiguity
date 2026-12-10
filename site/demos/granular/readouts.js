// readouts.js — readout slot indices and formatting for the Granular Materials demo.

/** Slot indices for `physics_granular_readout`. */
export const READOUT = Object.freeze({
  time: 0,
  preset: 1,
  material: 2,
  grains: 3,
  measuredRepose: 4,
  catalogRepose: 5,
  moisture: 6,
  flowRate: 7,
  beverlooRate: 8,
  grainsPassed: 9,
  footprintVol: 10,
  volumeError: 11,
});

const MATERIAL_NAMES = ["Dry sand", "Wet sand", "Crushed gravel", "Granulated sugar", "Garden soil"];

/** Formats raw numeric readouts into strings for `[data-readout]` elements. */
export function readoutText(r) {
  const matName = MATERIAL_NAMES[Math.round(r.material)] ?? "Dry sand";
  const isHourglass = Math.round(r.preset) === 0;
  const isBeach = Math.round(r.preset) === 3;
  return {
    time: `${r.time.toFixed(2)} s`,
    material: matName,
    grains: isBeach ? "height field (64×64)" : `${Math.round(r.grains)}`,
    measuredRepose: r.measuredRepose > 0.1 ? `${r.measuredRepose.toFixed(1)}°` : "–",
    catalogRepose: `${r.catalogRepose.toFixed(1)}°`,
    moisture: `${Math.round(r.moisture * 100)}%`,
    flowRate: isHourglass ? `${r.flowRate.toFixed(1)} g/s` : "–",
    beverlooRate: isHourglass ? `${r.beverlooRate.toFixed(1)} g/s` : "–",
    grainsPassed: isHourglass ? `${Math.round(r.grainsPassed)}` : "–",
    footprintVol: isBeach ? `${r.footprintVol.toFixed(2)} L` : "–",
    volumeError: isBeach ? r.volumeError.toExponential(1) : "–",
  };
}
