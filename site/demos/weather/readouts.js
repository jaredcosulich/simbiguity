// readouts.js — the numbers beside the weather demo's room: the sky, the
// wind, the air, the room and the rain. Pure apart from `writeReadouts`,
// so it is tested in Node.

import { bearing, lux } from "../sun/readouts.js";

/** A temperature as "12.3 °C". Pure. */
export function celsius(v) {
  return `${v.toFixed(1)} °C`;
}

/** A 0..1 fraction as a whole percentage. Pure. */
export function percent(v) {
  return `${Math.round(100 * v)}%`;
}

/** A rain rate in words and numbers: "dry", "drizzle 0.6 mm/h", … Pure. */
export function rainText(mmPerH) {
  if (!(mmPerH > 0.05)) return "dry";
  const word = mmPerH < 1 ? "drizzle" : mmPerH < 4 ? "rain" : mmPerH < 10 ? "heavy rain" : "downpour";
  return `${word} ${mmPerH.toFixed(1)} mm/h`;
}

/** A cloud cover as oktas and a word: "3/8 scattered". Pure. */
export function cloudText(cover) {
  const oktas = Math.round(8 * Math.max(0, Math.min(1, cover)));
  const word = oktas === 0 ? "clear" : oktas <= 2 ? "few" : oktas <= 4 ? "scattered" : oktas <= 7 ? "broken" : "overcast";
  return `${oktas}/8 ${word}`;
}

/** Condensed dawn dew depth in millimetres: "none" or "0.12 mm". Pure. */
export function dewText(mm) {
  if (!(mm > 0.005)) return "none";
  return `${mm.toFixed(2)} mm`;
}

/** Gust travel time from the garden grass to the curtain, seconds: "1.2 s" or "—". Pure. */
export function gustDelayText(s) {
  if (!(s > 0.05)) return "—";
  return `${s.toFixed(1)} s`;
}

/** The readout lines for `r` (from `Weather.readouts()`). Pure. */
export function readoutText(r) {
  const raining = r.rain > 0.05;
  return {
    cloud: cloudText(r.cloud),
    daylight: `${percent(r.daylight)} of clear`,
    outdoor: r.elevation > 0 ? lux(r.outdoorLux) : "night",
    rain: rainText(r.rain),
    drops: raining ? `${r.dropSize.toFixed(1)} mm at ${r.dropSpeed.toFixed(1)} m/s` : "—",
    wind: `${r.wind.toFixed(1)} m/s from ${bearing(r.windFrom)}`,
    gust: `${r.gust.toFixed(1)} m/s`,
    "gust-delay": gustDelayText(r.gustDelay),
    temperature: celsius(r.temperature),
    feels: celsius(r.feelsLike),
    dew: celsius(r.dewPoint),
    humidity: percent(r.humidity),
    "surface-dew": dewText(r.dewMm),
    "sill-wetness": percent(r.sillWetness ?? 0),
    room: celsius(r.room),
    heating: r.heating > 1 ? `${Math.round(r.heating)} W` : "off",
    solar: `${Math.round(r.solar)} W`,
  };
}

/** Formats the cloud base (LCL altitude) and cloud shape family for the panel. Pure. */
export function cloudReadoutText(info) {
  if (!info || info.cover <= 0) {
    return {
      "cloud-base": info ? `${Math.round(info.lclM)} m (clear)` : "—",
      "cloud-type": "clear sky",
    };
  }
  return {
    "cloud-base": `${Math.round(info.lclM)} m`,
    "cloud-type": info.kind,
  };
}

/** Formats camera altitude in metres for the altitude slider readout. Pure. */
export function altitudeText(alt) {
  if (!Number.isFinite(alt)) return "—";
  return `${Math.round(alt)} m`;
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) {
    const el = doc.getElementById(`r-${key}`);
    if (el) el.textContent = value;
  }
}
