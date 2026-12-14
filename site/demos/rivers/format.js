// Readout formatters for the Rivers demo panel.

/** Classifies flow regime from peak Froude number. */
export function flowRegimeLabel(maxFroude, maxDepth) {
  if (!Number.isFinite(maxDepth) || maxDepth < 1e-3) return "Dry";
  if (!Number.isFinite(maxFroude) || maxFroude < 0.02) return "Still lake";
  if (maxFroude < 0.95) return "Subcritical (Fr < 1)";
  if (maxFroude <= 1.05) return "Critical (Fr ≈ 1)";
  return "Supercritical (Fr > 1)";
}

/** Formats volume in cubic metres with clean unit scaling. */
export function formatVolume(m3) {
  if (!Number.isFinite(m3) || m3 <= 0) return "0 m³";
  if (m3 >= 1000) return `${(m3 / 1000).toFixed(2)} × 10³ m³`;
  return `${m3.toFixed(1)} m³`;
}

/** Formats all readouts into strings keyed by `r-<name>` element IDs. */
export function readoutTextFor(readouts, stepMs = null) {
  const r = readouts ?? {};
  return {
    time: Number.isFinite(r.time) ? `${r.time.toFixed(2)} s` : "–",
    depth: Number.isFinite(r.maxDepth) ? `${r.maxDepth.toFixed(2)} m` : "–",
    speed: Number.isFinite(r.maxSpeed) ? `${r.maxSpeed.toFixed(2)} m/s` : "–",
    froude: Number.isFinite(r.maxFroude) ? r.maxFroude.toFixed(2) : "–",
    regime: flowRegimeLabel(r.maxFroude, r.maxDepth),
    volume: formatVolume(r.waterVolume),
    discharge: Number.isFinite(r.outletDischarge) ? `${r.outletDischarge.toFixed(1)} m³/s` : "–",
    wet: Number.isFinite(r.wetFraction) ? `${Math.round(r.wetFraction * 100)}%` : "–",
    stepMs: Number.isFinite(stepMs) ? `${stepMs.toFixed(2)} ms` : "–",
  };
}
