// state.js — pure preset catalog and URL-hash state serialization for the
// Breaking Ocean Surf, Rip Currents & Coastal Swash showcase.

export const PRESET_INFO = Object.freeze({
  plunging: Object.freeze({
    slug: "plunging",
    label: "Steep Plunging Barrel",
    height: 1.75,
    period: 8.5,
    angle: 8.0,
    slope: 0.105,
    hour: 17.55,
    dye: false,
    caption: "Steep beach slope (ξ₀ ≈ 0.84) pitches shoaling crests forward into translucent backlit turquoise barrels over glistening wet swash sand.",
  }),
  spilling: Object.freeze({
    slug: "spilling",
    label: "Gentle Spilling Beach",
    height: 0.85,
    period: 6.5,
    angle: 5.0,
    slope: 0.032,
    hour: 14.5,
    dye: false,
    caption: "Gentle beach slope (ξ₀ ≈ 0.28 < 0.5) creates a broad surf zone where foamy crests spill steadily down the wave face.",
  }),
  rip: Object.freeze({
    slug: "rip",
    label: "Sandbar Rip Current Channel",
    height: 1.55,
    period: 9.0,
    angle: 0.0,
    slope: 0.060,
    hour: 15.2,
    dye: true,
    caption: "Waves breaking on flanking sandbars pile water up in the shoreward trough, driving a fast offshore rip jet out through the calm-looking central gap.",
  }),
  longshore: Object.freeze({
    slug: "longshore",
    label: "Oblique Swell Longshore Drift",
    height: 1.45,
    period: 8.5,
    angle: 28.0,
    slope: 0.068,
    hour: 16.0,
    dye: true,
    caption: "Oblique incoming swell refracts by Snell's law and transfers S_xy radiation momentum into a steady current sweeping foam and dye parallel to shore.",
  }),
});

export const DEFAULT_PRESET = "plunging";

function clampNum(val, min, max, fallback) {
  const n = Number(val);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

function optNum(val, min, max) {
  if (val === null || val === undefined || val === "") return null;
  const n = Number(val);
  if (!Number.isFinite(n)) return null;
  return Math.min(max, Math.max(min, n));
}

/** Parses URL hash parameters into a normalized surf showcase state. */
export function stateFromHash(hash) {
  const raw = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const requested = params.get("preset") || DEFAULT_PRESET;
  const preset = Object.prototype.hasOwnProperty.call(PRESET_INFO, requested)
    ? requested
    : DEFAULT_PRESET;
  const base = PRESET_INFO[preset];

  const dyeParam = params.get("dye");
  const dye = dyeParam === null ? base.dye : (dyeParam === "1" || dyeParam === "true");
  const stillParam = params.get("still");
  const fixedTime = optNum(params.get("t"), 0, 120);
  const still = stillParam === "1" || stillParam === "true" || fixedTime !== null;

  return {
    preset,
    height: clampNum(params.get("height") ?? base.height, 0.4, 3.0, base.height),
    period: clampNum(params.get("period") ?? base.period, 4.0, 16.0, base.period),
    angle: clampNum(params.get("angle") ?? base.angle, -35, 35, base.angle),
    slope: clampNum(params.get("slope") ?? base.slope, 0.015, 0.22, base.slope),
    hour: clampNum(params.get("hour") ?? base.hour, 6.5, 18.8, base.hour),
    dye,
    yaw: optNum(params.get("yaw"), -6.3, 6.3),
    pitch: optNum(params.get("pitch"), 0.08, 1.42),
    dist: optNum(params.get("dist"), 8.0, 70.0),
    fixedTime,
    still,
  };
}

/** Serializes state back into a compact shareable URL hash. */
export function hashFromState(state) {
  const base = PRESET_INFO[state.preset] || PRESET_INFO[DEFAULT_PRESET];
  const p = new URLSearchParams();
  p.set("preset", base.slug);
  if (Math.abs(state.height - base.height) >= 0.02) p.set("height", state.height.toFixed(2));
  if (Math.abs(state.period - base.period) >= 0.1) p.set("period", state.period.toFixed(1));
  if (Math.abs(state.angle - base.angle) >= 0.5) p.set("angle", state.angle.toFixed(0));
  if (Math.abs(state.slope - base.slope) >= 0.002) p.set("slope", state.slope.toFixed(3));
  if (Math.abs(state.hour - base.hour) >= 0.1) p.set("hour", state.hour.toFixed(2));
  if (state.dye !== base.dye) p.set("dye", state.dye ? "1" : "0");
  if (state.fixedTime !== null) p.set("t", state.fixedTime.toFixed(1));
  else if (state.still) p.set("still", "1");
  return `#${p.toString()}`;
}

/** Formats decimal solar hour (`17.55`) into `HH:MM` clock text (`17:33`). */
export function formatHour(hour) {
  const clamped = Math.min(23.99, Math.max(0, Number(hour) || 0));
  const h = Math.floor(clamped);
  const m = Math.round((clamped - h) * 60);
  const hh = m === 60 ? h + 1 : h;
  const mm = m === 60 ? 0 : m;
  return `${String(hh).padStart(2, "0")}:${String(mm).padStart(2, "0")}`;
}
