// readouts.js — formats live hurricane physics readouts into the sidebar DOM.

function setText(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

/** Updates all hurricane telemetry readout rows in `doc`. */
export function writeReadouts(doc, r) {
  if (!doc || !r) return;

  setText(doc, "val-category", r.category);
  setText(doc, "val-pressure", `${r.centralPressureHpa.toFixed(1)} hPa`);
  setText(doc, "val-vmax", `${r.vmaxMs.toFixed(1)} m/s (${r.vmaxKt.toFixed(0)} kt)`);
  setText(doc, "val-pi", `${r.potentialIntensityMs.toFixed(1)} m/s (${r.potentialIntensityKt.toFixed(0)} kt)`);
  setText(doc, "val-rmax", `${r.rmaxKm.toFixed(1)} km`);
  setText(doc, "val-eyewind", `${r.eyeWindMs.toFixed(1)} m/s`);

  const fScaled = (r.coriolisF * 1e5).toFixed(2);
  const spinLabel = Math.abs(r.coriolisF) < 5e-6
    ? "0 (no spin-up)"
    : r.coriolisF > 0 ? "CCW (NH)" : "CW (SH)";
  setText(doc, "val-coriolis", `${fScaled}×10⁻⁵ s⁻¹ · ${spinLabel}`);
  setText(doc, "val-sst", `${r.sstC.toFixed(1)} °C (Δk ${(r.enthalpyDk / 1000).toFixed(1)} kJ/kg)`);
  setText(doc, "val-outflow", `${r.outflowC.toFixed(1)} °C`);

  const landStatus = r.overLand
    ? `Over land (${r.hoursOverLand.toFixed(1)} h)`
    : "Over warm sea";
  setText(doc, "val-status", `${landStatus} · t = ${r.elapsedHours.toFixed(1)} h`);

  setText(doc, "val-surge-total", `${r.surgeTotalM.toFixed(2)} m`);
  setText(doc, "val-surge-ib", `${r.surgeInverseBarometerM.toFixed(2)} m`);
  const wsSign = r.surgeWindSetupM >= 0 ? "+" : "";
  setText(doc, "val-surge-wind", `${wsSign}${r.surgeWindSetupM.toFixed(2)} m`);
  setText(doc, "val-surge-townwind", `${r.surgeTownWindMs.toFixed(1)} m/s`);
}
