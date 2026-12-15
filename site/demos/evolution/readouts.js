// readouts.js — formats live population-genetics, camouflage-predation, drift,
// and spatial-cline metrics into the showcase sidebar DOM.

function setText(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

function pct(v) {
  return `${(v * 100).toFixed(1)}%`;
}

/** Populates every readout element from the JSON payload returned by WASM. */
export function writeReadouts(doc, r) {
  if (!r) return;

  setText(doc, "r-year", `${Math.round(r.year)} (gen ${r.generation})`);
  setText(doc, "r-soot", `${pct(r.soot)} · L = ${r.barkLightness.toFixed(2)}`);
  setText(doc, "r-allele-p", `p = ${r.alleleP.toFixed(3)}`);
  setText(doc, "r-melanic", pct(r.melanic));
  setText(
    doc,
    "r-hw",
    `${pct(r.hwAA)} / ${pct(r.hwAa)} / ${pct(r.hwaa)}`,
  );

  setText(doc, "r-surv-typ", pct(r.survivalTypica));
  setText(doc, "r-surv-carb", pct(r.survivalCarbonaria));
  const sSign = r.selectionS >= 0 ? "+" : "";
  setText(doc, "r-sel-s", `${sSign}${r.selectionS.toFixed(3)}`);
  setText(doc, "r-kimura", pct(r.kimuraU));

  const driftBox = doc.getElementById("drift-box");
  if (driftBox) driftBox.hidden = r.preset !== "drift-lab";
  setText(doc, "r-drift-n", `N = ${r.n} (1/2N = ${pct(r.neutralFixProb)})`);
  setText(doc, "r-drift-fixed", pct(r.driftFixedFrac));
  setText(
    doc,
    "r-drift-time",
    r.driftMeanFixTime !== null
      ? `${r.driftMeanFixTime.toFixed(0)} gen (4N = ${r.neutralFixTime.toFixed(0)})`
      : `— (4N = ${r.neutralFixTime.toFixed(0)})`,
  );
  setText(
    doc,
    "r-drift-counts",
    `${r.driftFixedCount} fixed · ${r.driftLostCount} lost · ${r.driftPolyCount} seg.`,
  );

  const clineBox = doc.getElementById("cline-box");
  if (clineBox) clineBox.hidden = r.preset !== "cline";
  setText(doc, "r-cline-width", `${r.clineWidth.toFixed(1)} demes`);
  setText(doc, "r-cline-sigma", `σ = √m = ${r.clineSigma.toFixed(2)} demes`);
}
