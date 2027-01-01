// source-presets.js — Pure metadata and readout formatters for the Acoustics
// demo's simulation sound sources (physics pendulum clock, waves strings and
// organ pipes, and rigid-body book drops). Has zero WASM engine imports so
// state and UI components stay decoupled from engine loaders.

/** Sound sources that can stand in the stone hall and ring through the house. */
export const SOURCE_PRESETS = Object.freeze({
  clock: Object.freeze({
    id: "clock",
    label: "Pendulum clock (physics)",
    actionLabel: "Start the clock",
    activeLabel: "Stop the clock",
    kind: "pendulum",
    powerDb: 60,
    gainScale: 4,
  }),
  string: Object.freeze({
    id: "string",
    label: "Guitar string 110 Hz (waves)",
    actionLabel: "Pluck the string",
    kind: "wave-string",
    powerDb: 66,
    gainScale: 1.4,
    spec: Object.freeze({ length: 0.65, waveSpeed: 143, damping: 1.2, stiffness: 0 }),
    pluckPos: 0.2,
    pluckAmp: 0.005,
    durationS: 2.0,
  }),
  piano: Object.freeze({
    id: "piano",
    label: "Piano C4 wire 262 Hz (waves)",
    actionLabel: "Play piano note",
    kind: "wave-string",
    powerDb: 68,
    gainScale: 1.4,
    spec: Object.freeze({ length: 0.62, waveSpeed: 324.4212, damping: 1.2, stiffness: 1.261886 }),
    pluckPos: 0.14,
    pluckAmp: 0.005,
    durationS: 2.0,
  }),
  "open-pipe": Object.freeze({
    id: "open-pipe",
    label: "Open organ pipe (waves)",
    actionLabel: "Blow open pipe",
    kind: "wave-pipe",
    powerDb: 68,
    gainScale: 1.4,
    spec: Object.freeze({ length: 0.65, radius: 0.02, closed: false, damping: 2.0 }),
    durationS: 2.0,
  }),
  "stopped-pipe": Object.freeze({
    id: "stopped-pipe",
    label: "Stopped organ pipe (waves)",
    actionLabel: "Blow stopped pipe",
    kind: "wave-pipe",
    powerDb: 68,
    gainScale: 1.4,
    spec: Object.freeze({ length: 0.65, radius: 0.02, closed: true, damping: 2.0 }),
    durationS: 2.0,
  }),
});

/** Ordered list of sound source ids for the selector. */
export const SOURCE_IDS = Object.freeze(Object.keys(SOURCE_PRESETS));

/** Normalizes any string to a valid source preset id, defaulting to `"clock"`. */
export function normalizeSource(raw) {
  return Object.prototype.hasOwnProperty.call(SOURCE_PRESETS, raw) ? raw : "clock";
}

/** Formats a waves source summary for the simulation source readout. */
export function formatWaveReadout(wave) {
  const hz = Number.isFinite(wave.fundamentalHz) && wave.fundamentalHz > 0
    ? wave.fundamentalHz
    : wave.predictedHz;
  const pitch = Number.isFinite(hz) ? `${hz.toFixed(1)} Hz` : "– Hz";
  const count = Number.isFinite(wave.sampleCount) ? wave.sampleCount.toLocaleString("en-US") : "0";
  return `${wave.label} · ${pitch} (${count} samples)`;
}

/** Formats a pendulum clock escapement summary for the simulation source readout. */
export function formatClockReadout(clock) {
  const len = (Number.isFinite(clock.lengthM) && clock.lengthM > 0 ? clock.lengthM : 0.994).toFixed(3);
  const beat = Number.isFinite(clock.intervalS) && clock.intervalS > 0
    ? `${clock.intervalS.toFixed(3)} s beat`
    : "1.000 s nominal";
  const ticks = Number.isFinite(clock.totalTicks) ? clock.totalTicks : 0;
  return `Pendulum escapement (L = ${len} m, ${beat}, ${ticks} ticks)`;
}

/** Formats a rigid-body book drop summary for the simulation drop readout. */
export function formatDropReadout(drop, roomFloorLabel = "") {
  if (!drop || !drop.impactCount) return "no impacts recorded";
  const plural = drop.impactCount === 1 ? "impact" : "impacts";
  const floorPart = roomFloorLabel ? ` onto ${roomFloorLabel}` : "";
  return `${drop.impactCount} rigid-body ${plural} · peak ${drop.peakImpulse.toFixed(2)} N·s (${drop.peakSpeed.toFixed(1)} m/s)${floorPart}`;
}
