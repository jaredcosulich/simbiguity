// readouts.js — writes live geomagnetic, spectral, and Boris dipole metrics to the sidebar.

function setText(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

/** Updates all numeric sidebar readouts from `AuroraScene.readouts()`. */
export function writeReadouts(doc, r) {
  if (!r) return;
  setText(doc, "r-kp", `Kp ${r.kp.toFixed(1)}`);
  setText(doc, "r-e0", `${r.energyKev.toFixed(2)} keV`);
  setText(doc, "r-oval", `${r.ovalLatDeg.toFixed(1)}° N/S`);
  setText(doc, "r-power", `${r.powerGw.toFixed(0)} GW`);

  setText(doc, "r-peak-green", `${r.peakGreenKm.toFixed(0)} km`);
  setText(doc, "r-peak-red", `${r.peakRedKm.toFixed(0)} km`);
  setText(doc, "r-peak-violet", `${r.peakVioletKm.toFixed(0)} km`);
  setText(doc, "r-sep", `+${r.redAboveGreenKm.toFixed(0)} km`);

  setText(doc, "r-lshell", `L = ${r.lShell.toFixed(2)}`);
  setText(doc, "r-losscone", `${r.lossConeDeg.toFixed(2)}°`);
  setText(doc, "r-beq", `${r.bEqNt.toFixed(0)} nT`);
  setText(doc, "r-drift", r.energyDrift < 1e-13 ? "< 1e-13" : r.energyDrift.toExponential(1));

  const dipoleBox = doc.getElementById("dipole-box");
  if (dipoleBox) {
    dipoleBox.hidden = r.preset !== "dipole";
    setText(doc, "r-bounces", `${r.mirrorBounces}`);
    setText(doc, "r-precip", `${r.precipitations}`);
  }
}
