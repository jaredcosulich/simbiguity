// readouts.js — populates the botanical & foliar optics sidebar from JSON.

import { formatDayOfYear } from "./state.js";

export function toSrgbCss(rgb) {
  const enc = (c) => {
    const v = Math.max(0, Math.min(1, c));
    const s = v <= 0.0031308 ? 12.92 * v : 1.055 * Math.pow(v, 1 / 2.4) - 0.055;
    return Math.round(Math.max(0, Math.min(1, s)) * 255);
  };
  return `rgb(${enc(rgb[0])}, ${enc(rgb[1])}, ${enc(rgb[2])})`;
}

export function writeReadouts(doc, data) {
  const set = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };
  set("r-species", data.speciesName);
  set("r-age", `${data.ageYears} yr`);
  set("r-height", `${data.heightM.toFixed(2)} m`);
  set("r-width", `${data.crownWidthM.toFixed(2)} m`);
  set("r-aspect", `${data.aspectRatio.toFixed(2)}×`);
  set("r-trunk", `${data.trunkRadiusCm.toFixed(1)} cm`);
  set("r-branches", String(data.branchCount));
  set("r-leaves", data.leafCount.toLocaleString("en-US"));
  set("r-pipe", data.pipeResidual.toExponential(1));
  set("r-season", `${formatDayOfYear(data.dayOfYear)} (${data.temperatureC.toFixed(1)} °C)`);
  set("r-pigments", `Chl ${(data.chlA + data.chlB).toFixed(0)} · Car ${data.carotenoid.toFixed(0)} · Ant ${data.anthocyanin.toFixed(0)}`);
  set("r-peak", `${Math.round(data.peakNm)} nm`);
  set("r-td", `${Math.round(data.transmissionDiffuse * 100)}%`);
  set("r-sun", `${data.sunElevationDeg.toFixed(1)}° el · ${data.sunAzimuthDeg.toFixed(0)}° az`);
  if (typeof data.windSpeedMs === "number") {
    const windText = data.windSpeedMs <= 0.05
      ? "0.0 m/s (still)"
      : `${data.windSpeedMs.toFixed(1)} m/s (gust +${data.gustSpeedMs.toFixed(1)})`;
    set("r-wind", windText);
    set("r-modes", `${data.trunkFreqHz.toFixed(2)} Hz / ${data.twigFreqHz.toFixed(2)} Hz`);
    const bendText = data.saplingBendDeg !== null && data.saplingBendDeg !== undefined
      ? `oak ${data.maxBendDeg.toFixed(1)}° · sapling ${data.saplingBendDeg.toFixed(1)}°`
      : `${data.maxBendDeg.toFixed(1)}°`;
    set("r-bend", bendText);
    set("r-grass", `${Math.round(data.grassMeanBend * 100)}% bend · ${data.grassWaveSpeedMs.toFixed(1)} m/s`);
  }
  if (data.fallActive) {
    set("r-fall-batch", `${data.fallLeafCount} leaves · ${data.fallSamaraCount} samaras (${data.fallAirborne} aloft)`);
    set("r-fall-drift", `${data.fallMeanDriftM.toFixed(2)} m · ballistic ${data.fallBallisticM.toFixed(1)} m`);
    set("r-samara-vt", `${data.fallSamaraDescentMs.toFixed(2)} m/s`);
    const probeSummary = data.probeKind === "compare"
      ? `light I*=${data.probeIStar.toFixed(2)} (${data.probeRegime}) · heavy I*=${data.compareIStar.toFixed(2)} (${data.compareRegime}, ${data.compareRevolutions.toFixed(1)} rev)`
      : data.probeKind === "samara"
        ? `autorotate · v_t ${data.probeDescentMs.toFixed(2)} m/s · ${data.probeRevolutions.toFixed(1)} rev · drift ${data.probeDriftM.toFixed(1)} m`
        : `${data.probeRegime} · I*=${data.probeIStar.toFixed(2)} · v̄ ${data.probeDescentMs.toFixed(2)} m/s · ${data.probeRevolutions.toFixed(1)} rev`;
    set("r-probe-summary", probeSummary);
  }
  if (typeof data.rootDays === "number") {
    set("r-root-len", `${data.rootTotalLengthM.toFixed(2)} m (${Math.round(data.rootDays)} d)`);
    set("r-taproot", `${data.taprootLengthM.toFixed(2)} m · depth ${data.rootMaxDepthM.toFixed(2)} m`);
    const shift = data.rootCentroidShiftCm;
    set("r-hydro", `${shift >= 0 ? "+" : ""}${shift.toFixed(1)} cm`);
    set("r-soil-psi", `${data.soilPotentialMpa.toFixed(2)} MPa`);
    const pct = Math.round(data.uptakeFraction * 100);
    set("r-uptake", `${data.uptakeLDay.toFixed(1)} / ${data.demandLDay.toFixed(1)} L/d (${pct}%)`);
    const status = data.wiltingFraction >= 0.85
      ? "Wilted (uptake stopped)"
      : data.wiltingFraction >= 0.25
        ? `Wilting (${Math.round(data.wiltingFraction * 100)}% stress)`
        : "Turgid (demand met)";
    set("r-wilt", status);
  }

  const reflSwatch = doc.getElementById("leaf-refl-swatch");
  if (reflSwatch) reflSwatch.style.background = toSrgbCss(data.reflectanceRgb);
  const transSwatch = doc.getElementById("leaf-trans-swatch");
  if (transSwatch) transSwatch.style.background = toSrgbCss(data.transmittanceRgb);
}
