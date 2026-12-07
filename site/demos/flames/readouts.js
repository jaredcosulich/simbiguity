// Turns the flames readouts JSON from the WASM bridge into page text. The
// bridge has already formatted every number; this only arranges them.

// Rows for the "what the flame gives" table: [what, how much].
export function flameRows(readouts) {
  return readouts.rows;
}

// The fuel's source row: [fuel, measured or fitted, source].
export function fuelRows(readouts) {
  const { name, basis, source } = readouts.fuel;
  return [[name, basis, source]];
}

// The door button's label, or null when the scene has no door.
export function doorLabel(readouts) {
  if (readouts.door === null) return null;
  return readouts.door === "open" ? "Door open" : "Door shut";
}

// A one-line status: burning, or out.
export function litLabel(readouts) {
  return readouts.lit ? "burning" : "out";
}
