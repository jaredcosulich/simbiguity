// readouts.js — pure readout formatting and DOM metadata sync for the orbits demo.

import { PRESET_META, stepButtonLabel } from "./state.js";

export function formatReadoutMap(ro) {
  if (!ro) return {};
  const map = {
    "r-scale": ro.scaleMode === "true" ? "True scale (AU)" : "Orrery (log)",
    "r-integrator": ro.integrator,
    "r-elapsed": ro.elapsedYears >= 2
      ? `${ro.elapsedYears.toFixed(1)} yr`
      : `${ro.elapsedDays.toFixed(1)} d`,
    "r-energy": ro.relEnergyErr.toExponential(2),
    "r-angmom": ro.relAngMomErr.toExponential(2),
    "r-merc-v": `${ro.mercurySpeedKmS.toFixed(2)} km/s`,
    "r-merc-pa": `${ro.mercuryPeriKmS.toFixed(1)} / ${ro.mercuryAphKmS.toFixed(1)} km/s`,
    "r-wedge-spread": ro.equalAreaSpread.toExponential(2),
    "r-dv1": `${ro.hohmannDv1KmS.toFixed(3)} km/s`,
    "r-dv2": `${ro.hohmannDv2KmS.toFixed(3)} km/s`,
    "r-dv-tot": `${ro.hohmannTotalKmS.toFixed(3)} km/s`,
    "r-t-trans": `${ro.hohmannTimeDays.toFixed(1)} d`,
    "r-t-rem": `${ro.hohmannRemainingDays.toFixed(1)} d`,
    "r-craft": `${ro.craftRadiusAu.toFixed(3)} AU · ${ro.craftSpeedKmS.toFixed(1)} km/s`,
    "r-craft-status": ro.craftStatus,
    "r-jup-mu": ro.jupiterMu.toExponential(3),
    "r-se-l1": `${(ro.sunEarthL1Km / 1e6).toFixed(4)} M km`,
    "r-trojan-bound": `${ro.trojansBound} / ${ro.trojansTotal}`,
    "r-trojan-dev": `${ro.trojansMaxDevDeg.toFixed(1)}°`,
    "r-l1-esc": `${ro.l1Escaped} / ${ro.l1Total}`,
    "r-ratio": ro.neptunePlutoRatio.toFixed(3),
    "r-phi": `${ro.resonanceAngleDeg.toFixed(1)}°`,
    "r-res-status": ro.resonanceStatus,
    "r-res-amp": `±${ro.resonanceHalfAmpDeg.toFixed(1)}°`,
    "r-min-sep": `${ro.neptunePlutoMinAu.toFixed(2)} AU`,
  };
  if (ro.showdownSeries && ro.showdownSeries.length > 0) {
    const last = ro.showdownSeries[ro.showdownSeries.length - 1];
    map["r-sd-y4"] = last[1].toExponential(2);
    map["r-sd-lf"] = last[2].toExponential(2);
    map["r-sd-rk4"] = last[3].toExponential(2);
  }
  if (Number.isFinite(ro.kozaiEccentricity)) {
    map["r-kozai-i0"] = `${ro.kozaiInitInclDeg.toFixed(1)}°`;
    map["r-kozai-e"] = ro.kozaiEccentricity.toFixed(4);
    map["r-kozai-i"] = `${ro.kozaiInclinationDeg.toFixed(2)}°`;
    map["r-kozai-const"] = ro.kozaiConstant.toFixed(4);
    map["r-kozai-emax-pred"] = ro.kozaiPredictedEMax.toFixed(4);
    map["r-kozai-emax-obs"] = ro.kozaiObservedEMax.toFixed(4);
  }
  return map;
}

export function writeReadouts(doc, ro) {
  if (!doc || !ro) return;
  const badge = doc.getElementById("scale-badge");
  if (badge) {
    badge.textContent = ro.scaleLabel;
    if (badge.dataset) badge.dataset.scale = ro.scaleMode;
  }
  const formatted = formatReadoutMap(ro);
  for (const [id, text] of Object.entries(formatted)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}

export function syncUiMeta(els, state, paused) {
  const meta = PRESET_META[state.preset] || PRESET_META.inner;
  for (const b of els.tabs || []) {
    b.setAttribute("aria-selected", String(b.dataset?.preset === state.preset));
  }
  if (els.title) els.title.textContent = meta.title;
  if (els.blurb) els.blurb.textContent = meta.blurb;
  if (els.caption) els.caption.textContent = meta.caption;
  if (els.chartTitle) els.chartTitle.textContent = meta.chartTitle;
  if (els.stepBtn) els.stepBtn.textContent = stepButtonLabel(state.preset);
  if (els.pauseBtn) els.pauseBtn.textContent = paused ? "Resume" : "Pause";
  if (els.hohmannActions) els.hohmannActions.hidden = state.preset !== "hohmann";
  if (els.trojanActions) els.trojanActions.hidden = state.preset !== "trojans";
  if (els.kozaiActions) els.kozaiActions.hidden = state.preset !== "kozai";
  const kozaiInc = Number.isFinite(state.inclination) ? state.inclination : 65;
  if (els.kozaiIncSlider) els.kozaiIncSlider.value = String(kozaiInc);
  if (els.kozaiIncVal) els.kozaiIncVal.textContent = `${kozaiInc.toFixed(0)}°`;
  for (const [k, box] of Object.entries(els.boxes || {})) {
    if (box) box.hidden = k !== state.preset;
  }
  const isTrue = state.scale === "true";
  if (els.scaleBtn) els.scaleBtn.textContent = isTrue ? "Switch to Orrery" : "Switch to True scale";
  if (els.scaleSelect) els.scaleSelect.value = state.scale;
  if (els.scaleVal) els.scaleVal.textContent = isTrue ? "True scale" : "Orrery";
}
