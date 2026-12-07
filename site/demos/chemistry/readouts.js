// Turns the readouts JSON from the WASM bridge into table rows. The bridge
// has already formatted every number; this only arranges them.

// Rows for the reactions list: [colour, name, progress, what you would see].
export function reactionRows(readouts) {
  return readouts.reactions.map((r) => [r.color, r.name, r.progress, r.seen]);
}

// Rows for "how fast, and from where": [name, half-life now, measured or fitted, source].
export function sourceRows(readouts) {
  return readouts.reactions.map((r) => [r.name, r.halfLife, r.basis, r.source]);
}

// The lamp button's label, or null when the scene has no lamp.
export function lampLabel(readouts) {
  if (readouts.lamp === null) return null;
  return readouts.lamp === "on" ? "Held to the lamp" : "Pulled away";
}
