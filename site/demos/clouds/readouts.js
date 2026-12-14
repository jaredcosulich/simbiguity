export function formatClockHour(hoursSinceSunset) {
  const h = (20 + hoursSinceSunset) % 24;
  const hh = Math.floor(h);
  const mm = Math.round((h - hh) * 60);
  const pad = (n) => String(n).padStart(2, "0");
  const label =
    hoursSinceSunset <= 0.05
      ? " (sunset)"
      : Math.abs(hoursSinceSunset - 4.0) < 0.26
        ? " (midnight)"
        : hoursSinceSunset >= 9.75
          ? " (dawn)"
          : "";
  return `${pad(hh)}:${pad(mm)}${label}`;
}

export function formatControlLabels(state) {
  return {
    "parcel-temp-val": `${state.surfaceTempC.toFixed(1)} °C`,
    "parcel-dew-val": `${state.surfaceDewPointC.toFixed(1)} °C`,
    "parcel-lapse-val": `${state.envLapseKPerKm.toFixed(1)} K/km`,
    "parcel-cap-val": state.capStrengthC > 0.05 ? `+${state.capStrengthC.toFixed(1)} °C` : "None",
    "night-lw-val": `${state.netLongwave.toFixed(0)} W/m²`,
    "night-cloud-val": `${Math.round(state.cloudCover * 100)}%`,
    "night-wind-val": `${state.windSpeed.toFixed(1)} m/s`,
    "night-td-val": `${state.nightDewPointC.toFixed(1)} °C`,
    "night-hour-val": formatClockHour(state.inspectHour),
    "jar-water-val": `${state.jarWaterTempC.toFixed(0)} °C`,
    "jar-air-val": `${state.jarAirTempC.toFixed(0)} °C`,
    "jar-lid-val": `${state.jarLidTempC.toFixed(0)} °C`,
    "jar-rh-val": `${Math.round(state.jarInitialRh * 100)}%`,
  };
}

export function formatParcelReadouts(summary) {
  const fmtAlt = (m) => (m == null ? "None (stable)" : `${Math.round(m).toLocaleString("en-US")} m`);
  const depth =
    summary.equilibriumLevelM != null && summary.equilibriumLevelM > summary.lclM
      ? `${((summary.equilibriumLevelM - summary.lclM) / 1000).toFixed(2)} km`
      : "0 km";
  const cloudKind =
    summary.capeJPerKg <= 1
      ? "Clear sky"
      : summary.equilibriumLevelM != null && summary.equilibriumLevelM >= 8000 && summary.capeJPerKg >= 1000
        ? "Cumulonimbus"
        : summary.equilibriumLevelM != null && summary.equilibriumLevelM - summary.lclM >= 3500
          ? "Cumulus congestus"
          : "Fair-weather cumulus";
  return [
    ["Cloud", cloudKind],
    ["LCL (exact)", `${Math.round(summary.lclM)} m`],
    ["LCL (Espy)", `${Math.round(summary.espyLclM)} m`],
    ["Cloud top (EL)", fmtAlt(summary.equilibriumLevelM)],
    ["Cloud depth", depth],
    ["CAPE", `${Math.round(summary.capeJPerKg)} J/kg`],
    ["Max updraft", `${summary.maxUpdraftMS.toFixed(1)} m/s`],
    ["Lapse (dry / moist)", `${summary.dryLapseKPerKm.toFixed(2)} / ${summary.moistLapseAtLclKPerKm.toFixed(1)} K/km`],
  ];
}

export function sampleNightAtHour(series, hour) {
  if (!series || series.length === 0) return null;
  let best = series[0];
  let bestDist = Math.abs(best.hour - hour);
  for (let i = 1; i < series.length; i++) {
    const d = Math.abs(series[i].hour - hour);
    if (d < bestDist) {
      best = series[i];
      bestDist = d;
    }
  }
  return best;
}

export function formatNightReadouts(summary, point) {
  const p = point || summary;
  const vis =
    p.visibilityM >= 10000
      ? `${(p.visibilityM / 1000).toFixed(0)} km (clear)`
      : p.visibilityM >= 1000
        ? `${(p.visibilityM / 1000).toFixed(1)} km (mist)`
        : `${Math.round(p.visibilityM)} m (fog)`;
  const fmtOnset = (h) => (h == null ? "None" : formatClockHour(h).split(" ")[0]);
  return [
    ["Surface T", `${p.surfaceTempC.toFixed(1)} °C`],
    ["Air T (2 m)", `${p.airTempC.toFixed(1)} °C`],
    ["Dew point", `${p.dewPointC.toFixed(1)} °C`],
    ["Dew", `${p.dewMm.toFixed(3)} mm`],
    ["Frost", `${p.frostMm.toFixed(3)} mm`],
    ["Fog LWC", `${p.fogLwcGPerM3.toFixed(2)} g/m³`],
    ["Visibility", vis],
    ["Onset (dew / fog)", `${fmtOnset(summary.dewOnsetHour)} / ${fmtOnset(summary.fogOnsetHour)}`],
  ];
}

export function formatJarReadouts(summary) {
  return [
    ["Relative humidity", `${(summary.relativeHumidity * 100).toFixed(1)}%`],
    ["Vapour pressure e", `${summary.vapourPressureHpa.toFixed(1)} hPa`],
    ["e_s(water) / e_s(lid)", `${summary.esWaterHpa.toFixed(1)} / ${summary.esLidHpa.toFixed(1)} hPa`],
    ["Dew point", `${summary.dewPointC.toFixed(1)} °C`],
    ["Lid mist", `${(summary.lidCondensateG * 1000).toFixed(1)} mg`],
    ["Evap / Cond", `${(summary.evaporationRateGPerH * 1000).toFixed(0)} / ${(summary.condensationRateGPerH * 1000).toFixed(0)} mg/h`],
    ["Lid state", summary.lidMisting ? "Misting / dripping" : "Clear glass"],
  ];
}

export function renderReadoutsHtml(pairs) {
  return pairs.map(([label, value]) => `<span>${label}:<strong>${value}</strong></span>`).join("");
}
