// readouts.js — writes WASM JSON telemetry into the avalanche showcase sidebar.

function setText(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

/** Formats a downslope position with optional displacement from initial origin `x0`. */
export function formatPositionWithDelta(x, x0) {
  if (!Number.isFinite(x)) return "–";
  if (Number.isFinite(x0)) {
    return `${x.toFixed(1)} m (Δ ${(x - x0).toFixed(1)} m)`;
  }
  return `${x.toFixed(1)} m`;
}

/** Formats the centre-of-mass vs Coulomb block speed pair. */
export function formatSpeedPair(comV, blockV) {
  if (!Number.isFinite(comV) || !Number.isFinite(blockV)) return "–";
  return `${comV.toFixed(1)} / ${blockV.toFixed(1)} m/s`;
}

/** Updates all numeric telemetry rows from a `sim.readouts()` object. */
export function writeReadouts(doc, r) {
  if (!r) return;
  setText(doc, "r-time", `${r.elapsedS.toFixed(1)} s`);
  setText(doc, "r-speed", `${r.peakSpeedMps.toFixed(1)} m/s`);
  setText(doc, "r-impact", `${r.peakImpactKpa.toFixed(1)} kPa`);
  setText(doc, "r-front", `${r.frontDistanceM.toFixed(0)} m`);
  setText(doc, "r-com", formatPositionWithDelta(r.centerOfMassXM, r.initialCenterXM));
  setText(doc, "r-block", formatPositionWithDelta(r.blockPredictedXM, r.initialCenterXM));
  setText(doc, "r-com-speed", formatSpeedPair(r.centerOfMassSpeedMps, r.blockPredictedSpeedMps));
  setText(doc, "r-status", r.isArrested ? "Arrested (stick-stop)" : "Flowing");

  setText(doc, "r-powder-h", r.powderPeakHeightM > 0.5 ? `${r.powderPeakHeightM.toFixed(1)} m` : "None");
  setText(doc, "r-powder-opt", r.powderPeakOptical > 0.02 ? `${Math.round(r.powderPeakOptical * 100)}%` : "0%");
  setText(doc, "r-vol", `${Math.round(r.totalVolumeM3).toLocaleString("en-US")} m³`);
  setText(doc, "r-entrain", `+${Math.round(r.entrainedVolumeM3).toLocaleString("en-US")} m³`);

  setText(doc, "r-terminal", `${r.analyticTerminalMps.toFixed(1)} m/s`);
  setText(doc, "r-fs", `${r.crownFactorOfSafety.toFixed(2)}`);
  setText(doc, "r-berms", `${r.bermCount}`);
  setText(
    doc,
    "r-chalets",
    r.chaletsHit === 0 ? "0 / 5 (Safe)" : `${r.chaletsHit} / 5 (${r.chaletMaxImpactKpa.toFixed(0)} kPa)`,
  );
}
