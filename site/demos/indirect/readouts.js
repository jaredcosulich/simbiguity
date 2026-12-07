// readouts.js — the text beside the indirect light picture: the switch, the
// probes' work, and how much light has bounced onto the ceiling and floor.
// Pure apart from `writeReadouts`, so it is tested in Node.

/** A lux figure to a sensible precision. */
function lux(x) {
  if (x >= 10) return `${x.toFixed(0)} lx`;
  if (x >= 1) return `${x.toFixed(1)} lx`;
  return `${x.toFixed(2)} lx`;
}

/**
 * The readout lines for `r` (from `Indirect.readouts()`). Pure.
 * @param {{ on: boolean, glow: number, probes: number, rays: number, ceilingLux: number,
 *   ceilingTint: number, floorLux: number, seconds: number, effects: Record<string, boolean> }} r
 */
export function readoutText(r) {
  const probesOn = r.effects.probes;
  return {
    light: `${r.on ? "On" : "Off"} · filament ${(r.glow * 100).toFixed(0)} %`,
    probes: probesOn ? `${r.probes} · ${r.rays.toLocaleString("en-GB")} rays` : "Off (flat ambient)",
    ceiling: probesOn ? lux(r.ceilingLux) : "–",
    tint: probesOn && r.ceilingTint > 0 ? `red ${r.ceilingTint.toFixed(1)} × green` : "–",
    floor: probesOn ? lux(r.floorLux) : "–",
    since: `${r.seconds.toFixed(2)} s`,
  };
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) doc.getElementById(`r-${key}`).textContent = value;
}
