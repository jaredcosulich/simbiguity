// state.js — URL hash state for the "One walkable world" demo.

export const PLACES = Object.freeze(["inside", "doorway", "hillside", "look-back"]);

export const DEFAULTS = Object.freeze({
  place: "inside",
  hour: 12.0,
  doorOpen: true,
  seed: 1,
  noFloat: false,
  pauseStream: false,
});

export function clampHour(h) {
  return Number.isFinite(h) ? Math.min(20.5, Math.max(5.5, h)) : DEFAULTS.hour;
}

export function clampSeed(seed) {
  return Number.isFinite(seed) && seed >= 0 ? Math.floor(seed) >>> 0 : DEFAULTS.seed;
}

/**
 * Parses URL hash parameters into walkable-world state. Pure.
 * Supports bare place hashes (`#inside`, `#doorway`, `#hillside`, `#look-back`),
 * combined hashes (`#look-back&hour=18.5`), and explicit `place=`/`door=`/`seed=`.
 * @param {string} hash
 */
export function stateFromHash(hash) {
  const s = { ...DEFAULTS };
  const raw = (hash || "").replace(/^#/, "");
  if (!raw) return s;

  const parts = raw.split("&").filter(Boolean);
  const queryParts = [];
  for (const part of parts) {
    if (!part.includes("=") && PLACES.includes(part)) {
      s.place = part;
    } else {
      queryParts.push(part);
    }
  }
  const params = new URLSearchParams(queryParts.join("&"));
  const p = params.get("place");
  if (PLACES.includes(p)) s.place = p;
  if (params.has("hour")) s.hour = clampHour(Number(params.get("hour")));
  if (params.has("door")) {
    const d = (params.get("door") || "").toLowerCase();
    s.doorOpen = d !== "0" && d !== "false" && d !== "shut" && d !== "closed";
  }
  if (params.has("seed")) s.seed = clampSeed(Number(params.get("seed")));
  if (params.has("nofloat")) {
    const nf = (params.get("nofloat") || "").toLowerCase();
    s.noFloat = nf === "1" || nf === "true";
  }
  if (params.has("stream")) {
    const st = (params.get("stream") || "").toLowerCase();
    s.pauseStream = st === "0" || st === "pause" || st === "core";
  }
  return s;
}

/**
 * Formats walkable-world state back into a concise shareable URL hash. Pure.
 */
export function hashFromState(state) {
  const tokens = [];
  if (PLACES.includes(state.place) && state.place !== DEFAULTS.place) {
    tokens.push(state.place);
  }
  const params = new URLSearchParams();
  if (Math.abs(state.hour - DEFAULTS.hour) > 1e-3) params.set("hour", state.hour.toFixed(2));
  if (state.doorOpen === false) params.set("door", "shut");
  if (state.seed !== DEFAULTS.seed) params.set("seed", String(state.seed));
  if (state.noFloat) params.set("nofloat", "1");
  if (state.pauseStream) params.set("stream", "core");
  const q = params.toString();
  if (q) tokens.push(q);
  return tokens.length > 0 ? `#${tokens.join("&")}` : "";
}
