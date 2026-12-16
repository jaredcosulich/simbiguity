// readouts.js — formats scalar telemetry from simbiguity-epidemics into the sidebar.

const pct = (v) => `${(v * 100).toFixed(1)}%`;

/** Updates all numeric readout labels in `doc` from the latest WASM snapshot. */
export function renderReadouts(doc, snap, state) {
  if (!snap) return;
  const r = snap.readouts;
  const set = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };

  set("r-time", `${r.time.toFixed(1)} d`);
  set("r-r0", `${r.r0.toFixed(2)} / ${r.effectiveR.toFixed(2)}`);
  set("r-hit", pct(r.herdImmunityThreshold));
  set("r-final", pct(r.analyticalFinalSize));
  set("r-peak-s", `${r.odeSPeakRatio.toFixed(3)}×`);

  set("r-si", `${Math.round(r.susceptible)} / ${Math.round(r.infected)}`);
  set("r-rv", `${Math.round(r.recovered)} / ${Math.round(r.vaccinated)}`);
  set("r-peak", `${Math.round(r.peakInfected)} / ${Math.round(r.totalEverInfected)}`);
  set("r-graph", `${r.meanDegree.toFixed(1)} / ${r.clustering.toFixed(2)}`);

  const cmpBox = doc.getElementById("cmp-section");
  if (!cmpBox) return;

  if (state.scene === "vaccination") {
    cmpBox.hidden = false;
    set("cmp-heading", "Random vs targeted vaccination");
    set("cmp-row1-label", "Random vax total infected");
    set(
      "cmp-row2-label",
      state.strategy === "ring" ? "Ring vax total infected" : "Hub-targeted total infected",
    );
    set("cmp-row3-label", "Targeted ÷ Random ratio");
    set(
      "r-cmp-1",
      `${Math.round(r.totalEverInfected)} (${pct(r.totalEverInfected / r.population)})`,
    );
    set(
      "r-cmp-2",
      `${Math.round(r.cmpTotalEverInfected)} (${pct(r.cmpTotalEverInfected / r.population)})`,
    );
    const ratio = r.totalEverInfected > 0 ? r.cmpTotalEverInfected / r.totalEverInfected : 0;
    set("r-cmp-3", `${ratio.toFixed(2)}×`);
  } else if (state.scene === "distancing") {
    cmpBox.hidden = false;
    set("cmp-heading", "Curve flattening impact");
    set("cmp-row1-label", "Unmitigated peak infected");
    set("cmp-row2-label", "Distancing peak infected");
    set("cmp-row3-label", "Peak reduction");
    set("r-cmp-1", `${Math.round(r.cmpPeakInfected)} (${pct(r.cmpPeakInfected / r.population)})`);
    set("r-cmp-2", `${Math.round(r.peakInfected)} (${pct(r.peakInfected / r.population)})`);
    const drop =
      r.cmpPeakInfected > 0 ? (1 - r.peakInfected / r.cmpPeakInfected) * 100 : 0;
    set("r-cmp-3", `${drop >= 0 ? "−" : "+"}${Math.abs(drop).toFixed(0)}%`);
  } else if (state.scene === "fizzle") {
    cmpBox.hidden = false;
    set("cmp-heading", "Gillespie 12-run ensemble");
    set("cmp-row1-label", "Early fade-outs (<12%)");
    set("cmp-row2-label", "Full outbreaks (≥12%)");
    set("cmp-row3-label", "Fade-out rate");
    const total = r.ensembleFizzles + r.ensembleOutbreaks;
    set("r-cmp-1", `${Math.round(r.ensembleFizzles)} / ${Math.round(total)}`);
    set("r-cmp-2", `${Math.round(r.ensembleOutbreaks)} / ${Math.round(total)}`);
    set("r-cmp-3", total > 0 ? pct(r.ensembleFizzles / total) : "0%");
  } else {
    cmpBox.hidden = true;
  }
}
