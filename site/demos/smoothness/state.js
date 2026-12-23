// state.js — the Smoothness demo's switches, read from and written to the
// URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #taa=0     temporal anti-aliasing off (default on)
//   #interp=0  draw the latest step as it is, no interpolation (default on)
//   #drift=0   hold the camera still (default: drifting)
//   #heavy=1   the heavy moment has happened (default not)
//   #paused=1  the simulation is paused (default running)

/**
 * Parses the page hash: `#taa=0&interp=0&drift=0&heavy=1&paused=1`.
 * Defaults: TAA, interpolation and drift on; heavy moment and pause off.
 */
function parseLens(raw) {
  if (!raw) return null;
  const parts = String(raw).split(",");
  if (parts.length !== 2) return null;
  const focal35mm = Number(parts[0]);
  const ev100 = Number(parts[1]);
  if (!Number.isFinite(focal35mm) || focal35mm <= 0 || !Number.isFinite(ev100)) return null;
  return { focal35mm, ev100 };
}

function formatLens(lens) {
  if (!lens || !Number.isFinite(lens.focal35mm) || lens.focal35mm <= 0 || !Number.isFinite(lens.ev100)) {
    return null;
  }
  return `lens=${Number(lens.focal35mm.toFixed(2))},${Number(lens.ev100.toFixed(2))}`;
}

export function stateFromHash(hash) {
  const p = new URLSearchParams((hash || "").replace(/^#/, ""));
  const flag = (k, d) => (p.has(k) ? p.get(k) !== "0" : d);
  const out = {
    taa: flag("taa", true), interpolate: flag("interp", true), drift: flag("drift", true),
    heavy: flag("heavy", false), paused: flag("paused", false),
  };
  const lens = parseLens(p.get("lens"));
  if (lens) out.lens = lens;
  return out;
}

/** The hash for a state, listing only what differs from the defaults. */
export function hashFromState(s) {
  const parts = [];
  if (!s.taa) parts.push("taa=0");
  if (!s.interpolate) parts.push("interp=0");
  if (!s.drift) parts.push("drift=0");
  if (s.heavy) parts.push("heavy=1");
  if (s.paused) parts.push("paused=1");
  const lensToken = formatLens(s.lens);
  if (lensToken) parts.push(lensToken);
  return parts.length ? `#${parts.join("&")}` : "";
}

/**
 * The state after pressing switch `key`: that switch flipped, the rest
 * unchanged. The heavy moment only ever switches on — books that fell
 * stay fallen.
 */
export function toggled(state, key) {
  if (key === "heavy") return { ...state, heavy: true };
  return { ...state, [key]: !state[key] };
}

/** Valid locked render-scale presets for the Smoothness temporal upscaler selector. */
export const SCALE_PRESETS = Object.freeze(["auto", "1", "0.77", "0.67", "0.5"]);

/**
 * Parses an optional `#scale=auto|1|0.77|0.67|0.5` (or any number in `[0.5, 1]`)
 * render-scale lock from the URL hash. Defaults to `"auto"` (frame-cost driven).
 */
export function scaleFromHash(hash) {
  const p = new URLSearchParams((hash || "").replace(/^#/, ""));
  const raw = p.get("scale");
  if (!raw || raw === "auto") return "auto";
  const n = Number(raw);
  if (!Number.isFinite(n)) return "auto";
  return Math.max(0.5, Math.min(1, n));
}

/**
 * Parses an optional `#t=<seconds>` deterministic simulation advance time from
 * the URL hash (`null` when omitted or invalid), clamped to `[0, 10]`.
 */
export function timeFromHash(hash) {
  const p = new URLSearchParams((hash || "").replace(/^#/, ""));
  if (!p.has("t")) return null;
  const n = Number(p.get("t"));
  if (!Number.isFinite(n) || n < 0) return null;
  return Math.min(10, n);
}

/** Encodes `state` plus an optional locked temporal-upscaler `scale` into a URL hash. */
export function hashWithScale(state, scale = "auto") {
  const base = hashFromState(state).replace(/^#/, "");
  const parts = base ? [base] : [];
  if (scale !== "auto" && typeof scale === "number" && Number.isFinite(scale)) {
    const label = Number(scale.toFixed(2)).toString();
    parts.push(`scale=${label}`);
  }
  return parts.length ? `#${parts.join("&")}` : "";
}
