// readouts.js — words for the camera demo's numbers. Pure except
// `writeReadouts`, which puts them into the page's `r-*` elements.

/** "12 700" style thousands, with `digits` decimals below 10. */
export function fmt(x, digits = 1) {
  if (!Number.isFinite(x)) return "–";
  if (Math.abs(x) >= 10) return Math.round(x).toLocaleString("en-US").replace(/,/g, " ");
  return x.toFixed(digits);
}

/**
 * What a camera makes of a surface whose exposed value is `v` (1 = white
 * before the tone curve): far above white it is blown out, far below it is
 * lost in black.
 */
export function verdict(v) {
  if (v >= 4) return "blown out";
  if (v < 0.005) return "lost in black";
  return "within range";
}

/** Formats a metered `(shutterS, iso)` pair as `"1/30 s · ISO 1470"`. Pure. */
export function formatMetered(shutterS, iso) {
  if (!Number.isFinite(shutterS) || shutterS <= 0 || !Number.isFinite(iso) || iso <= 0) {
    return "–";
  }
  const shutterStr = shutterS >= 0.5
    ? `${shutterS.toFixed(1)} s`
    : `1/${Math.max(1, Math.round(1 / shutterS))} s`;
  return `${shutterStr} · ISO ${Math.round(iso)}`;
}

/** The text for every readout, keyed by element id suffix. */
export function readoutText(r, state, metered = null) {
  const focus = state.focus ?? 3.1;
  const isAp = state.mode === "aperture-priority";
  const meteredStr = metered ? formatMetered(metered.shutterS, metered.iso) : `1/${state.shutter} s · ISO ${state.iso}`;
  const dialsStr = isAp && metered
    ? `f/${state.aperture} · ${meteredStr} (AP)`
    : `f/${state.aperture} · 1/${state.shutter} s · ISO ${state.iso}`;
  return {
    dials: dialsStr,
    metered: meteredStr,
    ev: `EV ${r.ev100.toFixed(1)}`,
    focus: `${focus.toFixed(2)} m${state.autofocus ? " (AF)" : ""}`,
    bulb: `${fmt(r.bulbNits)} cd/m² → ${fmt(r.bulbValue, 2)} (${verdict(r.bulbValue)})`,
    window: `${fmt(r.windowNits, 2)} cd/m² → ${fmt(r.windowValue, 2)} (${verdict(r.windowValue)})`,
    wall: `${fmt(r.wallValue, 3)} (${verdict(r.wallValue)})`,
  };
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) {
    const el = doc.getElementById(`r-${key}`);
    if (el) el.textContent = value;
  }
}
