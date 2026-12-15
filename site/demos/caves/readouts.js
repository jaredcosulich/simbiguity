// readouts.js — formats numeric telemetry from `simbiguity-groundwater-wasm`.

/** Updates the live hydrogeology, karst, and speleothem readout panel. */
export function writeReadouts(doc, r) {
  if (!r) return;
  const set = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };

  set("r-max-head", `${r.maxHeadM.toFixed(2)} m`);
  set("r-springs", `${r.springDischargeLs.toFixed(2)} L/s (${r.springCount} cells)`);
  set("r-balance", `${r.waterBalanceRelErr.toExponential(1)}`);

  const wellBox = doc.getElementById("well-box");
  if (wellBox) wellBox.hidden = r.preset !== "well";
  set("r-well-q", `${r.wellLs.toFixed(1)} L/s`);
  set("r-well-dd", `${r.wellDrawdownM.toFixed(3)} m`);
  set("r-thiem-dd", `${r.thiemDrawdownM.toFixed(3)} m`);

  set("r-soil-ca", `${r.soilCaMmolL.toFixed(2)} mmol/L`);
  set("r-cave-ca", `${r.caveCaMmolL.toFixed(2)} mmol/L`);

  set("r-karst-yr", `${Math.round(r.karstYears).toLocaleString("en-US")} yr`);
  const gainStr =
    r.karstFlowGain >= 1000
      ? `${Math.round(r.karstFlowGain).toLocaleString("en-US")}×`
      : `${r.karstFlowGain.toFixed(1)}×`;
  set("r-karst-gain", gainStr);
  set("r-karst-ap", `${r.karstMaxApertureMm.toFixed(1)} mm`);
  set(
    "r-karst-bt",
    r.karstBreakthroughYear !== null
      ? `Year ${Math.round(r.karstBreakthroughYear).toLocaleString("en-US")}`
      : "Pre-breakthrough",
  );

  set("r-chamber-yr", `${Math.round(r.chamberYears).toLocaleString("en-US")} yr`);
  set("r-stalactite", `${r.stalactiteCm.toFixed(1)} cm`);
  set("r-stalagmite", `${r.stalagmiteCm.toFixed(1)} cm`);
  set("r-speleo-rate", `${r.speleothemRateMmYr.toFixed(3)} mm/yr`);
}
