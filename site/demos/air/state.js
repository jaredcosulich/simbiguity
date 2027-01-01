// state.js — the "light in the air" demo's page state, read from and
// written to the URL hash so every view is a shareable, capturable link.
// Pure: no DOM.
//
//   #room=study    which room: sunbeam (default), study or hallway
//   #air=off       clear air, to compare (default on)
//   #t=4           hold the dust motes still at 4 s (for a repeatable picture)
//   #nofloat       behave like a browser without float render targets

import { AIR_ROOMS } from "../../js/engines/render.js";

const DEFAULTS = Object.freeze({ room: "sunbeam", air: true, t: null, noFloat: false });

/**
 * @param {string} hash e.g. "#room=hallway&air=off"
 * @returns {{ room: string, air: boolean, t: number | null, noFloat: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const room = p.get("room");
  const t = Number(p.get("t"));
  return {
    room: AIR_ROOMS.includes(room) ? room : DEFAULTS.room,
    air: p.get("air") !== "off",
    t: p.has("t") && Number.isFinite(t) && t >= 0 ? t : DEFAULTS.t,
    noFloat: p.has("nofloat"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  if (s.room !== DEFAULTS.room) p.push(`room=${s.room}`);
  if (!s.air) p.push("air=off");
  if (s.t !== null) p.push(`t=${s.t}`);
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}
