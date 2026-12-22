// state.js — the indirect light demo's page state, read from and written to
// the URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #shot=floor        where the camera stands: foyer (default) or floor
//   #light=off         the chandelier switched off (default on)
//   #t=0.25            hold time 0.25 s after the switch (a repeatable
//                      picture mid-fade); without it time runs live
//   #probes=off        no probes: surfaces get an even ambient glow instead
//   #ao=off            no ambient occlusion
//   #reflections=off   no screen-space reflections
//   #nofloat           behave like a browser without float render targets

import { SHOTS } from "../../js/indirect-bridge.js";

/** The effects, in the order the page lists them. */
export const EFFECTS = Object.freeze(["probes", "ao", "reflections"]);

const DEFAULTS = Object.freeze({
  shot: "foyer",
  light: true,
  t: null,
  effects: Object.freeze({ probes: true, ao: true, reflections: true }),
  noFloat: false,
});

/**
 * @param {string} hash e.g. "#shot=floor&light=off&t=0.25"
 * @returns {{ shot: string, light: boolean, t: number | null, effects: Record<string, boolean>, noFloat: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const shot = p.get("shot");
  const t = Number(p.get("t"));
  const effects = {};
  for (const e of EFFECTS) effects[e] = p.get(e) !== "off";
  return {
    shot: SHOTS.includes(shot) ? shot : DEFAULTS.shot,
    light: p.get("light") !== "off",
    t: p.has("t") && p.get("t") !== "" && Number.isFinite(t) && t >= 0 ? t : DEFAULTS.t,
    effects,
    noFloat: p.has("nofloat"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state, effects: { ...DEFAULTS.effects, ...state.effects } };
  const p = [];
  if (s.shot !== DEFAULTS.shot) p.push(`shot=${s.shot}`);
  if (!s.light) p.push("light=off");
  if (s.t !== null) p.push(`t=${s.t}`);
  for (const e of EFFECTS) if (!s.effects[e]) p.push(`${e}=off`);
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}

/** Parses an optional `#lampX=<metres>` movable-lamp offset (`-1.5..1.5`, default `0`). */
export function lampXFromHash(hash, search = "") {
  const merged = new URLSearchParams((search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams((hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const raw = merged.get("lampX");
  if (raw == null || raw === "") return 0;
  const n = Number(raw);
  return Number.isFinite(n) ? Math.max(-1.5, Math.min(1.5, n)) : 0;
}

/** Appends a non-zero `lampX` parameter onto an encoded hash string. */
export function appendLampXToHash(hash, lampX) {
  if (!Number.isFinite(lampX) || Math.abs(lampX) < 1e-3) return hash;
  const part = `lampX=${lampX.toFixed(2)}`;
  return hash ? `${hash}&${part}` : `#${part}`;
}

/** Parses an optional `#scale=<0.5..1.0>` internal render-scale override (`null` when unset). */
export function renderScaleFromHash(hash, search = "") {
  const merged = new URLSearchParams((search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams((hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const raw = merged.get("scale");
  if (raw == null || raw === "" || raw === "auto") return null;
  const n = Number(raw);
  return Number.isFinite(n) ? Math.max(0.5, Math.min(1, n)) : null;
}

function parseReplayPair(raw) {
  if (!raw || typeof raw !== "string") return null;
  const parts = raw.split(",").map((s) => Number(s.trim()));
  if (parts.length !== 2 || !Number.isFinite(parts[0]) || !Number.isFinite(parts[1])) return null;
  const ms = Math.max(1, Math.min(500, parts[0]));
  const frames = Math.max(0, Math.min(120, Math.round(parts[1])));
  return frames > 0 ? { ms, frames } : null;
}

/**
 * Parses optional deterministic quality-governor replay parameters
 * (`#govWalk=<ms>,<frames>&govCalm=<ms>,<frames>&govStill=<ms>,<frames>`) used by
 * scenarios to reproduce orbiting/motion overload, calm climb-back, and still recovery.
 */
export function governorReplayFromHash(hash, search = "") {
  const merged = new URLSearchParams((search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams((hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const walk = parseReplayPair(merged.get("govWalk"));
  const calm = parseReplayPair(merged.get("govCalm"));
  const still = parseReplayPair(merged.get("govStill"));
  if (!walk && !calm && !still) return null;
  return calm ? { walk, calm, still } : { walk, still };
}
