// readouts.js — the text beside the shadows picture: which light, how big
// it is, and how wide the chair seat's soft shadow edge is on the floor.
// Pure apart from `writeReadouts`, so it is tested in Node.

/**
 * The readout lines for `r` (from `Shadows.readouts()`). Pure.
 * @param {{ room: string, size: number, penumbraCm: number }} r
 * @returns {{ light: string, size: string, penumbra: string }}
 */
export function readoutText(r) {
  const sun = r.room === "window";
  return {
    light: sun ? "The sun" : "A bare bulb",
    size: sun ? `${r.size.toFixed(2)}° across its radius` : `${(r.size * 100).toFixed(1)} cm radius`,
    penumbra: r.room === "bulb" ? `${r.penumbraCm.toFixed(1)} cm` : "–",
  };
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) doc.getElementById(`r-${key}`).textContent = value;
}
