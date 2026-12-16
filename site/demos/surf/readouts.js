// readouts.js — writes coastal surf-zone physics telemetry into the panel DOM.

function setText(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

/** Formats breaker classification and Iribarren number concisely. */
export function formatRegime(iribarren, label) {
  const xi = Number(iribarren) || 0;
  return `${label || "Plunging"} (ξ₀ = ${xi.toFixed(2)})`;
}

/** Updates all physics readout fields from a WASM `sim.readouts()` object. */
export function writeReadouts(doc, r) {
  if (!r) return;
  setText(doc, "r-regime", formatRegime(r.iribarren, r.breakerLabel));
  const hb = Number(r.breakingDepth) || 0;
  const hh = Number(r.breakingHeight) || 0;
  const ratio = Number(r.breakingRatio) || 0;
  setText(doc, "r-break", hb > 0 ? `H = ${hh.toFixed(2)} m at h = ${hb.toFixed(2)} m (${ratio.toFixed(2)})` : "Unbroken");
  setText(doc, "r-setup", `+${(Number(r.maxSetup) || 0).toFixed(2)} m`);
  setText(doc, "r-rip", `${(Number(r.maxRipSpeed) || 0).toFixed(2)} m/s offshore`);
  setText(doc, "r-longshore", `${(Number(r.maxLongshoreSpeed) || 0).toFixed(2)} m/s`);
  setText(doc, "r-foam", `${Math.round((Number(r.meanFoam) || 0) * 100)}%`);
}
