// Pure helpers for the "torch running down" preset: no DOM, no WASM.

/** The two cells compared side by side: [chemistry code, capacity Ah, label]. */
export const TORCH_CELLS = Object.freeze([
  Object.freeze({ chemistry: 0, capacityAh: 2.5, label: "Alkaline AA" }),
  Object.freeze({ chemistry: 1, capacityAh: 2.0, label: "NiMH AA" }),
]);

/** Simulated seconds to advance per real tick of `tickSeconds`, at `minutesPerSecond`. */
export function torchStepSeconds(minutesPerSecond, tickSeconds) {
  return minutesPerSecond * 60 * tickSeconds;
}

/** How far one tick moves a preset's clock: sped up for the torch, real time otherwise. */
export function presetStepSeconds(preset, minutesPerSecond, tickSeconds) {
  return preset === "torch" ? torchStepSeconds(minutesPerSecond, tickSeconds) : tickSeconds;
}

/** The plot's voltage axis `[min, max]`: 0–2 V for a 1.5 V cell, 0–12 V for the 10 V RC/LC circuits. */
export function presetPlotRange(preset) {
  return preset === "torch" ? [0.0, 2.0] : [0.0, 12.0];
}

/** A simulated time as `h:mm` (hours can exceed 24). */
export function formatClock(seconds) {
  const totalMinutes = Math.floor(Math.max(0, seconds) / 60);
  const h = Math.floor(totalMinutes / 60);
  const m = totalMinutes % 60;
  return `${h}:${String(m).padStart(2, "0")}`;
}

/** A state of charge `0..1` as a whole percentage string, e.g. `"73%"`. */
export function formatPercent(soc) {
  if (soc === null || soc === undefined || Number.isNaN(soc)) return "–";
  return `${Math.round(soc * 100)}%`;
}

/**
 * What to tell the learner about one torch's cell: the issue message for a
 * flat cell, otherwise a dimming hint once the bulb is below half brightness.
 */
export function torchStatus(issues, cellId, brightness) {
  const flat = issues.find((i) => i.kind === "battery-drained" && i.part === cellId);
  if (flat) return flat.message;
  if (brightness !== null && brightness < 0.5) {
    return "dimming: the cell's voltage has fallen and its internal resistance has risen";
  }
  return "";
}
