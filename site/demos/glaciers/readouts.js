// readouts.js — populates the glacier telemetry sidebar from WASM JSON readouts.

function setText(doc, id, value) {
  const el = doc.getElementById(id);
  if (el) el.textContent = value;
}

/** Updates all numeric glacier readouts and scenario-specific sections. */
export function writeReadouts(doc, r) {
  setText(doc, "r-years", `${Math.round(r.elapsedYears)} yr`);
  setText(doc, "r-ela", `${Math.round(r.effectiveElaM)} m`);
  const warmStr = `${r.warmingC >= 0 ? "+" : ""}${r.warmingC.toFixed(1)} °C`;
  setText(doc, "r-warming", warmStr);
  setText(doc, "r-grad", `${(r.balanceGradient * 1000).toFixed(1)} mm/yr·m`);

  setText(doc, "r-maxh", `${r.maxThicknessM.toFixed(0)} m`);
  setText(doc, "r-area", `${r.glaciatedAreaKm2.toFixed(2)} km²`);
  setText(doc, "r-vol", `${r.volumeKm3.toFixed(3)} km³`);
  setText(doc, "r-speed", `${r.maxSpeedMYr.toFixed(1)} m/yr`);
  setText(doc, "r-sliding", `${r.maxSlidingMYr.toFixed(1)} m/yr`);
  setText(doc, "r-abrasion", `${r.maxAbrasionMmYr.toFixed(2)} mm/yr`);
  setText(doc, "r-carve", `${r.maxCarveDepthM.toFixed(0)} m`);

  if (r.terminus) {
    setText(doc, "r-term-elev", `${Math.round(r.terminus.bedElevM)} m`);
    setText(doc, "r-term-dist", `${(r.terminus.xM / 1000).toFixed(2)} km`);
  } else {
    setText(doc, "r-term-elev", "No ice");
    setText(doc, "r-term-dist", "–");
  }

  const retreatBox = doc.getElementById("retreat-box");
  if (retreatBox) {
    const hist = Array.isArray(r.terminusHistory) ? r.terminusHistory : [];
    const showRetreat = r.scene === "retreat" && hist.length >= 2;
    retreatBox.hidden = !showRetreat;
    if (showRetreat) {
      const first = hist[0];
      const latest = hist[hist.length - 1];
      const retreatM = Math.max(0, first.xM - latest.xM);
      const climbM = latest.bedElevM - first.bedElevM;
      setText(doc, "r-retreat-start", `${(first.xM / 1000).toFixed(2)} km (${Math.round(first.bedElevM)} m)`);
      setText(doc, "r-retreat-now", `${(latest.xM / 1000).toFixed(2)} km (${Math.round(latest.bedElevM)} m)`);
      setText(doc, "r-retreat-delta", `${(retreatM / 1000).toFixed(2)} km up (+${Math.round(climbM)} m)`);
    }
  }
}
