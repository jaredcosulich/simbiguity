// readouts.js — the text beside the "light in the air" picture: what the
// air is, how much light survives ten metres of it, and how far you can
// see. Pure apart from `writeReadouts`, so it is tested in Node.

const MEDIUM = Object.freeze({ sunbeam: "Dusty air", study: "Tobacco smoke", hallway: "Fog" });

/**
 * The readout lines for `r` (from `Air.readouts()`). Pure.
 * @param {{ room: string, air: boolean, extinction: number, through10m: number, visibility: number, motes: number }} r
 * @returns {{ medium: string, extinction: string, through: string, visibility: string, motes: string }}
 */
export function readoutText(r) {
  const name = MEDIUM[r.room] ?? "Air";
  // With the air switched off the numbers describe what is on screen:
  // perfectly clear air takes nothing away.
  if (!r.air) {
    return {
      medium: `Clear air (${name.toLowerCase()} off)`,
      extinction: "0 per metre",
      through: "100 %",
      visibility: "unlimited",
      motes: "–",
    };
  }
  return {
    medium: name,
    extinction: `${r.extinction.toFixed(3)} per metre`,
    through: `${(r.through10m * 100).toFixed(1)} %`,
    visibility: Number.isFinite(r.visibility) ? `${r.visibility.toFixed(0)} m` : "unlimited",
    motes: r.motes > 0 ? String(r.motes) : "–",
  };
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) doc.getElementById(`r-${key}`).textContent = value;
}
