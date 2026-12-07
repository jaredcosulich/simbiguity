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
export function stateFromHash(hash) {
  const p = new URLSearchParams((hash || "").replace(/^#/, ""));
  const flag = (k, d) => (p.has(k) ? p.get(k) !== "0" : d);
  return {
    taa: flag("taa", true), interpolate: flag("interp", true), drift: flag("drift", true),
    heavy: flag("heavy", false), paused: flag("paused", false),
  };
}

/** The hash for a state, listing only what differs from the defaults. */
export function hashFromState(s) {
  const parts = [];
  if (!s.taa) parts.push("taa=0");
  if (!s.interpolate) parts.push("interp=0");
  if (!s.drift) parts.push("drift=0");
  if (s.heavy) parts.push("heavy=1");
  if (s.paused) parts.push("paused=1");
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
