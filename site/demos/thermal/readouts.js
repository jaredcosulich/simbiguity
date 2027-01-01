// Turns the readouts JSON from the WASM bridge into table rows. The bridge
// has already formatted every number; this only arranges them.

// Rows for the temperatures list: [colour, name, value].
export function probeRows(readouts) {
  return readouts.probes.map((p) => [p.color, p.name, p.celsius]);
}

// Rows for the heat-flow list: [name, value].
export function gaugeRows(readouts) {
  return readouts.gauges.map((g) => [g.name, g.watts]);
}

// Rows for "the same network as a circuit": [part, acts as, value].
export function circuitRows(readouts) {
  return readouts.circuit.map((c) => [c.part, c.as, c.value]);
}

// The heater button's label, or null when the scene has no heater.
export function heaterLabel(readouts) {
  if (readouts.heater === null) return null;
  return readouts.heater === "on" ? `Heat on (${readouts.heaterWatts})` : "Heat off";
}

// Rows comparing the simulated cooling-fin network against the closed-form formula.
export function finRows(readouts) {
  const f = readouts.fin;
  if (!f) return [];
  return [
    ["Heat flow", f.simHeat, f.formulaHeat],
    ["Tip temperature", f.simTip, f.formulaTip],
    ["Fin efficiency η", f.simEfficiency, f.formulaEfficiency],
    ["Dimensionless mL", f.mL, "—"],
  ];
}

// Maps a temperature (°C) on [minC, maxC] to an RGB colour from cool blue to hot red-orange.
function tempColor(celsius, minC, maxC) {
  const span = maxC - minC;
  const u = span > 0 ? Math.min(1, Math.max(0, (celsius - minC) / span)) : 0;
  // Cool slate-blue (#3b82b6) -> warm amber (#f0a830) -> hot copper-red (#d93818).
  const r = Math.round(u < 0.5 ? 59 + (240 - 59) * (u * 2) : 240 + (217 - 240) * ((u - 0.5) * 2));
  const g = Math.round(u < 0.5 ? 130 + (168 - 130) * (u * 2) : 168 + (56 - 168) * ((u - 0.5) * 2));
  const b = Math.round(u < 0.5 ? 182 + (48 - 182) * (u * 2) : 48 + (24 - 48) * ((u - 0.5) * 2));
  return `rgb(${r}, ${g}, ${b})`;
}

// CSS linear-gradient string painting the cooling fin's axial temperature strip.
export function finStripGradient(profile, minC = 25, maxC = 100) {
  if (!Array.isArray(profile) || profile.length === 0) return "none";
  if (profile.length === 1) return tempColor(profile[0], minC, maxC);
  const stops = profile.map((c, i) => {
    const pct = ((i / (profile.length - 1)) * 100).toFixed(1);
    return `${tempColor(c, minC, maxC)} ${pct}%`;
  });
  return `linear-gradient(to right, ${stops.join(", ")})`;
}
