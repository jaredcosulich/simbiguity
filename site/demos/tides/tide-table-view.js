// tide-table-view.js — High/low tide schedule table & constituent amplitude bar component.

import { dateFromHourOffset } from "./state.js";
import { formatMetres, formatUtcTimestamp } from "./readouts.js";

/**
 * Selects the next `limit` high/low turning points starting at or after
 * `cursorHours`. Pure.
 */
export function upcomingExtrema(extrema, cursorHours, limit = 8) {
  if (!Array.isArray(extrema)) return [];
  const after = extrema.filter((e) => e.hours >= cursorHours - 0.01);
  return after.slice(0, limit);
}

/**
 * Builds plain row models for the upcoming high/low tide table. Pure.
 */
export function buildTideTableRows(extrema, epoch, cursorHours, limit = 8) {
  return upcomingExtrema(extrema, cursorHours, limit).map((e) => ({
    kind: e.kind === "high" ? "High" : "Low",
    isHigh: e.kind === "high",
    timestamp: formatUtcTimestamp(dateFromHourOffset(epoch, e.hours)),
    height: formatMetres(e.heightM),
  }));
}

/**
 * Renders the upcoming high/low tide schedule into a `<tbody>` element.
 */
export function renderTideTable(tbody, extrema, epoch, cursorHours) {
  if (!tbody) return;
  const rows = buildTideTableRows(extrema, epoch, cursorHours, 8);
  tbody.innerHTML = rows
    .map(
      (r) =>
        `<tr><td><span class="tide-pill ${r.isHigh ? "pill-high" : "pill-low"}">${r.kind}</span></td>` +
        `<td class="mono">${r.timestamp}</td><td class="mono num">${r.height}</td></tr>`,
    )
    .join("");
}

/**
 * Renders the top harmonic constituents as horizontal amplitude bars into `container`.
 */
export function renderConstituentBars(container, constituents, limit = 8) {
  if (!container || !Array.isArray(constituents)) return;
  const top = constituents.slice(0, limit);
  const maxAmp = top.reduce((m, c) => Math.max(m, c.amplitudeM), 0.01);
  container.innerHTML = top
    .map((c) => {
      const pct = Math.max(2, Math.round((c.amplitudeM / maxAmp) * 100));
      const isDiurnal = c.periodHours > 18 && c.periodHours < 30;
      const barClass = isDiurnal ? "bar-diurnal" : "bar-semidiurnal";
      return (
        `<div class="const-row">` +
        `<span class="const-code mono">${c.code}</span>` +
        `<div class="const-track"><div class="const-fill ${barClass}" style="width:${pct}%"></div></div>` +
        `<span class="const-val mono">${c.amplitudeM.toFixed(3)} m · ${c.periodHours.toFixed(2)}h</span>` +
        `</div>`
      );
    })
    .join("");
}
