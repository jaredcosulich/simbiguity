// state.js — the shadows demo's page state, read from and written to the
// URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #room=window   which room: bulb (default), window or lattice
//   #size=0        light size 0 (pinpoint) .. 3 (large); default 2
//   #nofloat       behave like a browser without float render targets

import { ROOMS } from "../../js/shadows-bridge.js";

/** How each light-size step reads on its button. */
export const SIZE_LABELS = Object.freeze(["Pinpoint", "Small", "Medium", "Large"]);

const DEFAULTS = Object.freeze({ room: "bulb", size: 2, noFloat: false });

/**
 * @param {string} hash e.g. "#room=window&size=0"
 * @returns {{ room: string, size: number, noFloat: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const room = p.get("room");
  const size = Number(p.get("size"));
  return {
    room: ROOMS.includes(room) ? room : DEFAULTS.room,
    size: p.has("size") && Number.isInteger(size) && size >= 0 && size < SIZE_LABELS.length ? size : DEFAULTS.size,
    noFloat: p.has("nofloat"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  if (s.room !== DEFAULTS.room) p.push(`room=${s.room}`);
  if (s.size !== DEFAULTS.size) p.push(`size=${s.size}`);
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}
