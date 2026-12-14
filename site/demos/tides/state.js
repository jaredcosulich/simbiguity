// state.js — URL hash state, presets, and date/phase helpers for the Tides demo.

/** Available demo panels. */
export const PANELS = Object.freeze(["month", "bulges", "coasts"]);

/** Bundled NOAA station ids matching `sky.js`. */
export const STATIONS = Object.freeze(["boston", "pensacola", "san-francisco"]);

/** Fixed reference month starting 2025-07-01 (covers Full Moon ~July 10, New Moon ~July 24). */
export const MONTH_EPOCH = Object.freeze({ year: 2025, month: 7, day: 1 });

/** Equatorial-Moon date (2025-03-14 Full Moon near 0° declination) for latitude bulge comparison. */
export const BULGE_EPOCH = Object.freeze({ year: 2025, month: 3, day: 14 });

/** Named presets for the three core tide scenarios. */
export const PRESETS = Object.freeze({
  "spring-full": {
    panel: "month",
    station: "boston",
    hour: 228, // Day 9.5 (near July 10 Full Moon spring tide)
    latitude: 42,
    summary:
      "Boston (NOAA 8443970) near the July 10 Full Moon: Moon and Sun align along one line, so lunar and solar bulges add into a spring tide exceeding 3.3 m.",
  },
  "neap-quarter": {
    panel: "month",
    station: "boston",
    hour: 414, // Day 17.25 (near Last Quarter neap tide)
    latitude: 42,
    summary:
      "Boston near Last Quarter moon: Moon and Sun pull at right angles, partially cancelling each other into a smaller neap tide.",
  },
  "equator-vs-polar": {
    panel: "bulges",
    station: "boston",
    hour: 12,
    latitude: 65,
    summary:
      "Equilibrium tidal bulges when the Moon crosses the celestial equator: 65° N cuts through the bulge well off its crest, shrinking its tidal range by cos² φ.",
  },
  "equator-peak": {
    panel: "bulges",
    station: "boston",
    hour: 12,
    latitude: 0,
    summary:
      "At the equator (0° N) the observer rotates directly under both the sub-lunar and antipodal crests, experiencing the full ~0.78 m spring equilibrium range.",
  },
  "coast-compare": {
    panel: "coasts",
    station: "boston",
    hour: 120,
    latitude: 42,
    summary:
      "Same Moon and Sun, three coastlines: Boston is semidiurnal (M2-dominated, 2 highs/day), San Francisco is mixed semidiurnal, and Pensacola is diurnal (K1/O1-dominated, 1 high/day).",
  },
});

/** Default demo state. */
export function defaultState() {
  return {
    panel: "month",
    preset: "spring-full",
    station: "boston",
    hour: 228,
    latitude: 65,
  };
}

/** Clamps a finite number into `[lo, hi]`, returning `fallback` for NaN/non-numbers. */
export function clampNumber(value, lo, hi, fallback) {
  const n = Number(value);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(lo, Math.min(hi, n));
}

/** Parses URL hash (e.g. `#panel=bulges&lat=65&hour=12`) into normalized state. Pure. */
export function parseHash(hash) {
  const base = defaultState();
  const clean = typeof hash === "string" ? hash.replace(/^#/, "") : "";
  if (!clean) return base;
  const params = new URLSearchParams(clean);

  const presetKey = params.get("preset");
  if (presetKey && Object.hasOwn(PRESETS, presetKey)) {
    const p = PRESETS[presetKey];
    base.preset = presetKey;
    base.panel = p.panel;
    base.station = p.station;
    base.hour = p.hour;
    base.latitude = p.latitude;
  }

  const panel = params.get("panel");
  if (panel && PANELS.includes(panel)) {
    base.panel = panel;
    if (!presetKey) {
      base.preset =
        panel === "bulges"
          ? "equator-vs-polar"
          : panel === "coasts"
            ? "coast-compare"
            : "spring-full";
    }
  }

  const station = params.get("station");
  if (station && STATIONS.includes(station)) {
    base.station = station;
  }

  if (params.has("hour")) {
    base.hour = Math.round(clampNumber(params.get("hour"), 0, 720, base.hour));
  } else if (params.has("day")) {
    base.hour = Math.round(clampNumber(Number(params.get("day")) * 24, 0, 720, base.hour));
  }

  if (params.has("lat")) {
    base.latitude = Math.round(clampNumber(params.get("lat"), 0, 85, base.latitude));
  }

  return base;
}

/** Formats state into a canonical URL hash string. Pure. */
export function formatHash(state) {
  const params = new URLSearchParams();
  params.set("panel", PANELS.includes(state.panel) ? state.panel : "month");
  if (state.preset && Object.hasOwn(PRESETS, state.preset)) {
    params.set("preset", state.preset);
  }
  if (state.panel === "month") {
    params.set("station", STATIONS.includes(state.station) ? state.station : "boston");
    params.set("hour", String(Math.round(clampNumber(state.hour, 0, 720, 0))));
  } else if (state.panel === "bulges") {
    params.set("lat", String(Math.round(clampNumber(state.latitude, 0, 85, 65))));
    params.set("hour", String(Math.round(clampNumber(state.hour, 0, 720, 12))));
  } else if (state.panel === "coasts") {
    params.set("hour", String(Math.round(clampNumber(state.hour, 0, 720, 120))));
  }
  return `#${params.toString()}`;
}

/** Applies a named preset to produce a new state object. Pure. */
export function applyPreset(current, presetKey) {
  const p = PRESETS[presetKey];
  if (!p) return { ...current };
  return {
    ...current,
    preset: presetKey,
    panel: p.panel,
    station: p.station,
    hour: p.hour,
    latitude: p.latitude,
  };
}

/** Converts an offset in hours from `epoch` (`{year, month, day}`) into `{year, month, day, hours}`. Pure. */
export function dateFromHourOffset(epoch, offsetHours) {
  const baseMs = Date.UTC(epoch.year, epoch.month - 1, epoch.day, 0, 0, 0);
  const dt = new Date(baseMs + offsetHours * 3600 * 1000);
  return {
    year: dt.getUTCFullYear(),
    month: dt.getUTCMonth() + 1,
    day: dt.getUTCDate(),
    hours: dt.getUTCHours() + dt.getUTCMinutes() / 60 + dt.getUTCSeconds() / 3600,
  };
}

/** Classifies lunar elongation (`0..360°`) into phase label and spring/neap state. Pure. */
export function classifySpringNeap(elongationDeg) {
  const e = ((elongationDeg % 360) + 360) % 360;
  let phaseName = "Intermediate";
  if (e < 22.5 || e >= 337.5) phaseName = "New Moon";
  else if (e < 67.5) phaseName = "Waxing Crescent";
  else if (e < 112.5) phaseName = "First Quarter";
  else if (e < 157.5) phaseName = "Waxing Gibbous";
  else if (e < 202.5) phaseName = "Full Moon";
  else if (e < 247.5) phaseName = "Waning Gibbous";
  else if (e < 292.5) phaseName = "Last Quarter";
  else phaseName = "Waning Crescent";

  // Spring occurs near 0° (New) and 180° (Full); Neap near 90° and 270°.
  const align = Math.abs(Math.cos((e * Math.PI) / 180));
  const regime = align >= 0.8 ? "Spring tide" : align <= 0.35 ? "Neap tide" : "Mid-cycle";
  return { phaseName, regime, alignment: align };
}

/** Classifies Courtier form number `F = (K1 + O1) / (M2 + S2)`. Pure. */
export function classifyFormNumber(formNumber) {
  if (!Number.isFinite(formNumber) || formNumber > 3.0) return "Diurnal";
  if (formNumber >= 1.5) return "Mixed diurnal";
  if (formNumber >= 0.25) return "Mixed semidiurnal";
  return "Semidiurnal";
}
