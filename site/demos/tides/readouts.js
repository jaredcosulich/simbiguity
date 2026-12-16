// readouts.js — pure readout formatters and DOM updater for the Tides demo.

import { TIDE_STATIONS } from "../../js/engines/sky.js";
import { classifyFormNumber, classifySpringNeap, dateFromHourOffset } from "./state.js";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** Formats a UTC date object (`{year, month, day, hours}`) as `Jul 10 · 12:00 UTC`. Pure. */
export function formatUtcTimestamp(dt) {
  const mon = MONTHS[(dt.month - 1) % 12] ?? "Jan";
  const totalMin = Math.round(dt.hours * 60);
  const hh = Math.floor(totalMin / 60) % 24;
  const mm = totalMin % 60;
  return `${mon} ${String(dt.day).padStart(2, "0")} · ${String(hh).padStart(2, "0")}:${String(mm).padStart(2, "0")} UTC`;
}

/** Formats signed or absolute height in metres with fixed decimals. Pure. */
export function formatMetres(m, signed = false) {
  if (!Number.isFinite(m)) return "—";
  const prefix = signed && m > 0 ? "+" : "";
  return `${prefix}${m.toFixed(2)} m`;
}

/** Computes formatted readout strings for the Month (Harmonic Station) panel. Pure. */
export function monthReadoutValues(snap, epoch, cursorHours, stationId) {
  const dt = dateFromHourOffset(epoch, cursorHours);
  const { phaseName, regime } = classifySpringNeap(snap.elongationDeg);
  const stationMeta = TIDE_STATIONS.find((s) => s.id === stationId) ?? TIDE_STATIONS[0];
  const nextHighDt = dateFromHourOffset(epoch, snap.nextHigh.hours);
  const nextLowDt = dateFromHourOffset(epoch, snap.nextLow.hours);
  return {
    time: formatUtcTimestamp(dt),
    height: `${formatMetres(snap.currentHeightM)} MLLW`,
    phase: `${phaseName} (${regime})`,
    nextHigh: `${formatMetres(snap.nextHigh.heightM)} at ${formatUtcTimestamp(nextHighDt).slice(8)}`,
    nextLow: `${formatMetres(snap.nextLow.heightM)} at ${formatUtcTimestamp(nextLowDt).slice(8)}`,
    station: `${stationMeta.name} · NOAA ${stationMeta.noaaId} (F = ${snap.formNumber.toFixed(2)}, ${classifyFormNumber(snap.formNumber)})`,
  };
}

/** Computes formatted readout strings for the Equilibrium Bulges panel. Pure. */
export function bulgeReadoutValues(ring, latitude) {
  const { phaseName, regime } = classifySpringNeap(ring.elongationDeg);
  const ratio = ring.equatorRangeM > 1e-6 ? ring.latitudeRangeM / ring.equatorRangeM : 0;
  return {
    equatorRange: formatMetres(ring.equatorRangeM),
    latRange: `${formatMetres(ring.latitudeRangeM)} at ${Math.round(latitude)}° N`,
    latRatio: `${(ratio * 100).toFixed(0)}% of equatorial`,
    moonDeclination: `${ring.moonDecDeg >= 0 ? "+" : ""}${ring.moonDecDeg.toFixed(1)}°`,
    phase: `${phaseName} (${regime})`,
  };
}

/** Computes formatted readout strings for the Diurnal vs Semidiurnal Coasts panel. Pure. */
export function coastReadoutValues(boston, sf, pensacola) {
  const rangeOf = (snap) => {
    let hi = -Infinity;
    let lo = Infinity;
    for (const p of snap.curve) {
      if (p.heightM > hi) hi = p.heightM;
      if (p.heightM < lo) lo = p.heightM;
    }
    return Number.isFinite(hi - lo) ? hi - lo : 0;
  };
  return {
    boston: `F = ${boston.formNumber.toFixed(2)} (${classifyFormNumber(boston.formNumber)}) · range ${formatMetres(rangeOf(boston))}`,
    sanFrancisco: `F = ${sf.formNumber.toFixed(2)} (${classifyFormNumber(sf.formNumber)}) · range ${formatMetres(rangeOf(sf))}`,
    pensacola: `F = ${pensacola.formNumber.toFixed(2)} (${classifyFormNumber(pensacola.formNumber)}) · range ${formatMetres(rangeOf(pensacola))}`,
  };
}

function setText(byId, id, text) {
  const el = byId(id);
  if (el) el.textContent = text;
}

/** Writes Month panel readouts to DOM elements. */
export function updateMonthReadouts(snap, epoch, cursorHours, stationId, byId) {
  const v = monthReadoutValues(snap, epoch, cursorHours, stationId);
  setText(byId, "ro-month-time", v.time);
  setText(byId, "ro-month-height", v.height);
  setText(byId, "ro-month-phase", v.phase);
  setText(byId, "ro-month-next-high", v.nextHigh);
  setText(byId, "ro-month-next-low", v.nextLow);
  setText(byId, "ro-month-station", v.station);
}

/** Writes Equilibrium Bulges panel readouts to DOM elements. */
export function updateBulgeReadouts(ring, latitude, byId) {
  const v = bulgeReadoutValues(ring, latitude);
  setText(byId, "ro-bulge-eq", v.equatorRange);
  setText(byId, "ro-bulge-lat", v.latRange);
  setText(byId, "ro-bulge-ratio", v.latRatio);
  setText(byId, "ro-bulge-dec", v.moonDeclination);
  setText(byId, "ro-bulge-phase", v.phase);
}

/** Writes Coasts comparison panel readouts to DOM elements. */
export function updateCoastReadouts(boston, sf, pensacola, byId) {
  const v = coastReadoutValues(boston, sf, pensacola);
  setText(byId, "ro-coast-boston", v.boston);
  setText(byId, "ro-coast-sf", v.sanFrancisco);
  setText(byId, "ro-coast-pensacola", v.pensacola);
}
