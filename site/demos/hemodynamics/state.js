// Pure state management, presets and URL-hash codec for the Hemodynamics demo.
// Zero DOM dependencies so every helper can be unit-tested in Node.

export const TIMELINE_DURATION_S = 34.0;
export const TIMELINE_DT_S = 0.05;
export const PULSE_DURATION_S = 2.6;
export const PULSE_DT_S = 0.005;

export const COMPLIANT_COMPLIANCE = 1.5;
export const STIFF_COMPLIANCE = 0.68;

export const PRESETS = Object.freeze({
  single: Object.freeze({
    id: "single",
    label: "One brief thought",
    summary:
      "A single neural event at t = 4 s produces almost nothing for 1–2 s, peaks near 5 s after onset (t ≈ 9 s), and dips into a post-stimulus undershoot near 15.5 s after onset (t ≈ 19.5 s).",
    mode: "events",
    events: [4.0],
    blockStart: 4.0,
    blockDuration: 12.0,
    compliance: COMPLIANT_COMPLIANCE,
    resistance: 1.05,
    impedance: 0.05,
    restingVolumeMl: 50.0,
  }),
  "pair-1s": Object.freeze({
    id: "pair-1s",
    label: "Two events · 1 s apart",
    summary:
      "Two neural events at t = 4 s and t = 5 s are separated by less than the 5 s hemodynamic rise time, so the slow blood response blurs them into a single taller bump.",
    mode: "events",
    events: [4.0, 5.0],
    blockStart: 4.0,
    blockDuration: 12.0,
    compliance: COMPLIANT_COMPLIANCE,
    resistance: 1.05,
    impedance: 0.05,
    restingVolumeMl: 50.0,
  }),
  "pair-10s": Object.freeze({
    id: "pair-10s",
    label: "Two events · 10 s apart",
    summary:
      "Separating the two events to t = 4 s and t = 14 s lets the first hemodynamic response begin falling before the second arrives, resolving two distinct BOLD peaks.",
    mode: "events",
    events: [4.0, 14.0],
    blockStart: 4.0,
    blockDuration: 12.0,
    compliance: COMPLIANT_COMPLIANCE,
    resistance: 1.05,
    impedance: 0.05,
    restingVolumeMl: 50.0,
  }),
  block: Object.freeze({
    id: "block",
    label: "Sustained block",
    summary:
      "Sustained neural activity from t = 4 s to t = 16 s drives cerebral blood flow and venous volume to a steady plateau (v = f^0.32), followed by a slow deflation and post-stimulus undershoot.",
    mode: "block",
    events: [],
    blockStart: 4.0,
    blockDuration: 12.0,
    compliance: COMPLIANT_COMPLIANCE,
    resistance: 1.05,
    impedance: 0.05,
    restingVolumeMl: 50.0,
  }),
  "stiff-artery": Object.freeze({
    id: "stiff-artery",
    label: "Stiff vs compliant artery",
    summary:
      "Halving arterial compliance from 1.50 to 0.68 mL/mmHg shortens the diastolic decay time constant τ = R·C and roughly doubles pulse pressure while mean arterial pressure stays unchanged.",
    mode: "events",
    events: [4.0],
    blockStart: 4.0,
    blockDuration: 12.0,
    compliance: STIFF_COMPLIANCE,
    resistance: 1.05,
    impedance: 0.08,
    restingVolumeMl: 50.0,
  }),
});

export function defaultState(presetId = "single") {
  const p = PRESETS[presetId] ?? PRESETS.single;
  return {
    preset: p.id,
    mode: p.mode,
    events: [...p.events],
    blockStart: p.blockStart,
    blockDuration: p.blockDuration,
    compliance: p.compliance,
    resistance: p.resistance,
    impedance: p.impedance,
    restingVolumeMl: p.restingVolumeMl,
    showDeconvolution: false,
  };
}

function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}

function parseFinite(raw, fallback) {
  const n = Number(raw);
  return Number.isFinite(n) ? n : fallback;
}

/** Parses URL hash (e.g. `#preset=pair-1s&compliance=0.68`) into a validated state object. */
export function parseHash(hash) {
  const clean = (hash || "").replace(/^#/, "").trim();
  if (!clean) return defaultState("single");

  const params = new URLSearchParams(clean);
  const presetParam = params.get("preset");
  const base = defaultState(presetParam && PRESETS[presetParam] ? presetParam : "single");

  if (params.has("mode")) {
    const m = params.get("mode");
    if (m === "events" || m === "block") base.mode = m;
  }
  if (params.has("events")) {
    const raw = params.get("events") || "";
    const parsed = raw
      .split(",")
      .map((s) => Number(s.trim()))
      .filter((t) => Number.isFinite(t) && t >= 0 && t <= TIMELINE_DURATION_S)
      .sort((a, b) => a - b);
    base.events = parsed;
    if (parsed.length > 0 && !params.has("mode")) base.mode = "events";
  }
  if (params.has("blockStart")) {
    base.blockStart = clamp(parseFinite(params.get("blockStart"), base.blockStart), 0, 24);
  }
  if (params.has("blockDuration")) {
    base.blockDuration = clamp(parseFinite(params.get("blockDuration"), base.blockDuration), 1, 20);
  }
  if (params.has("compliance")) {
    base.compliance = clamp(parseFinite(params.get("compliance"), base.compliance), 0.4, 2.5);
  }
  if (params.has("resistance")) {
    base.resistance = clamp(parseFinite(params.get("resistance"), base.resistance), 0.6, 1.8);
  }
  if (params.has("impedance")) {
    base.impedance = clamp(parseFinite(params.get("impedance"), base.impedance), 0.0, 0.2);
  }
  if (params.has("restingVolumeMl")) {
    base.restingVolumeMl = clamp(parseFinite(params.get("restingVolumeMl"), base.restingVolumeMl), 10, 150);
  }
  if (params.has("deconv")) {
    base.showDeconvolution = params.get("deconv") === "1" || params.get("deconv") === "true";
  }
  return base;
}

/** Serialises state back to a compact URL hash string (including leading `#`). */
export function formatHash(state) {
  const p = PRESETS[state.preset] ?? PRESETS.single;
  const parts = [`preset=${encodeURIComponent(state.preset)}`];
  if (state.mode !== p.mode) parts.push(`mode=${state.mode}`);
  const sameEvents =
    state.events.length === p.events.length &&
    state.events.every((t, i) => Math.abs(t - p.events[i]) < 1e-6);
  if (state.mode === "events" && !sameEvents) {
    parts.push(`events=${state.events.map((t) => t.toFixed(1)).join(",")}`);
  }
  if (Math.abs(state.compliance - p.compliance) > 1e-3) {
    parts.push(`compliance=${state.compliance.toFixed(2)}`);
  }
  if (Math.abs(state.resistance - p.resistance) > 1e-3) {
    parts.push(`resistance=${state.resistance.toFixed(2)}`);
  }
  if (state.showDeconvolution) {
    parts.push("deconv=1");
  }
  return `#${parts.join("&")}`;
}

/**
 * Toggles an event on the timeline near `tSeconds`: removes an existing event
 * within `snapWindowS`, otherwise inserts a rounded event and sorts ascending.
 */
export function toggleEventAtTime(events, tSeconds, snapWindowS = 0.6) {
  const clamped = clamp(Math.round(tSeconds * 2) / 2, 0.5, TIMELINE_DURATION_S - 2.0);
  const nearIdx = events.findIndex((t) => Math.abs(t - clamped) <= snapWindowS);
  if (nearIdx >= 0) {
    return events.filter((_, idx) => idx !== nearIdx);
  }
  return [...events, clamped].sort((a, b) => a - b);
}

/**
 * Builds the continuous-time neural drive series `u(t)` sampled at `dtSeconds`
 * for feeding into the Balloon–Windkessel ODE.
 *
 * Brief events are represented as narrow 0.5 s neural bursts of unit integrated
 * area (`amplitude = 1.0 / 0.5 = 2.0`), while blocks have sustained amplitude
 * `0.205` (which drives resting flow `f` to `1.5`, matching Grubb's `v = 1.1385`).
 */
export function buildNeuralDrive(state, durationSeconds = TIMELINE_DURATION_S, dtSeconds = TIMELINE_DT_S) {
  const n = Math.floor(durationSeconds / dtSeconds) + 1;
  const u = new Array(n).fill(0.0);
  if (state.mode === "block") {
    const start = state.blockStart;
    const end = state.blockStart + state.blockDuration;
    for (let i = 0; i < n; i++) {
      const t = i * dtSeconds;
      if (t >= start && t < end) {
        u[i] = 0.205;
      }
    }
    return u;
  }
  const burstWidth = 0.5;
  const burstAmp = 0.5 / burstWidth;
  for (const onset of state.events) {
    const end = onset + burstWidth;
    for (let i = 0; i < n; i++) {
      const t = i * dtSeconds;
      if (t >= onset && t < end) {
        u[i] += burstAmp;
      }
    }
  }
  return u;
}

/**
 * Finds the maximum peak and post-peak minimum (undershoot) of a time series,
 * returning their timestamps (in seconds) and values.
 */
export function findPeakAndUndershoot(series, dtSeconds) {
  if (!series || series.length === 0) {
    return { peakTime: 0, peakVal: 0, troughTime: 0, troughVal: 0 };
  }
  let peakIdx = 0;
  for (let i = 1; i < series.length; i++) {
    if (series[i] > series[peakIdx]) peakIdx = i;
  }
  let troughIdx = peakIdx;
  for (let i = peakIdx + 1; i < series.length; i++) {
    if (series[i] < series[troughIdx]) troughIdx = i;
  }
  return {
    peakTime: peakIdx * dtSeconds,
    peakVal: series[peakIdx],
    troughTime: troughIdx * dtSeconds,
    troughVal: series[troughIdx],
  };
}
