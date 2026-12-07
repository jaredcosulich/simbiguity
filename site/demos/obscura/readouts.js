// readouts.js — the text beside the camera obscura: how bright the picture
// on the screen is, how blurred, and how the hole compares with the
// sharpest one. Pure apart from `writeReadouts`, so it is tested in Node.

/** A number with sensible significant figures. */
export function fmt(x) {
  if (!Number.isFinite(x)) return "–";
  if (x === 0) return "0";
  if (x >= 100) return x.toFixed(0);
  if (x >= 1) return x.toFixed(1);
  return x.toPrecision(2);
}

/** How the hole compares with Rayleigh's best: "about right", "too small", "too big". */
export function holeVerdict(holeMm, bestMm) {
  const r = holeMm / bestMm;
  if (r < 0.7) return "too small: diffraction blurs it";
  if (r > 1.4) return "too big: its own size blurs it";
  return "about right";
}

/**
 * What a human eye makes of a white screen at `nits` cd/m²: full colour
 * above 3 cd/m² (cones), colour fading down to 0.005 (rods taking over),
 * colourless below, and nothing at all under the threshold of vision
 * (about 10⁻⁵ cd/m², DARKEST_VISIBLE in obscura_scene.rs).
 */
export function visibility(nits) {
  if (nits >= 3) return "bright, full colour";
  if (nits >= 0.005) return "dim, colours fading";
  if (nits >= 1e-5) return "very dim, colourless";
  return "too dark to see";
}

/**
 * The readout lines for `r` (from `Obscura.readouts()`). Pure.
 * @param {{ holeMm: number, screenM: number, lux: number, blurMm: number, bestHoleMm: number, fNumber: number, screenNits: number }} r
 */
export function readoutText(r) {
  return {
    hole: `${fmt(r.holeMm)} mm (f/${fmt(r.fNumber)})`,
    screen: `${r.screenM.toFixed(2)} m`,
    lux: `${fmt(r.lux)} lux`,
    nits: `${fmt(r.screenNits)} cd/m² — ${visibility(r.screenNits)}`,
    blur: `${fmt(r.blurMm)} mm`,
    best: `${fmt(r.bestHoleMm)} mm — ${holeVerdict(r.holeMm, r.bestHoleMm)}`,
  };
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) doc.getElementById(`r-${key}`).textContent = value;
}
