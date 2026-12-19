// state.js — the house demo's page state, read from and written to the URL
// hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #at=9,-2,-90,0   stand at x = 9, z = −2, facing yaw −90° (toward +x),
//                    pitch 0° (default: room 1's west side, looking down the row)
//   #map             show the map (debug) view from above
//   #closed=1,5      doors 1 and 5 closed (all open by default)
//   #bob             head-bob on (off by default, for motion comfort)

import { formatLuminance } from "../../js/exposure-format.js";

/** Where the player starts: room 1, looking down the front row of doorways. */
export const START = Object.freeze({ x: 1, z: -2, yaw: -90, pitch: 0 });

/** Head-bob height when it is on, metres. */
export const BOB_METRES = 0.03;

/** The door the page's "close the door ahead" button closes: rooms 2 → 3. */
export const FEATURE_DOOR = 1;

/** Default deterministic room-dressing seed. */
export const DEFAULT_SEED = 101;

function finite(v, fallback) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

/**
 * @param {string} hash e.g. "#at=9,-2,-90,0&map&closed=1"
 * @returns {{ at: {x:number,z:number,yaw:number,pitch:number}, map: boolean, closed: number[], bob: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const at = { ...START };
  if (p.has("at")) {
    const [x, z, yaw, pitch] = p.get("at").split(",");
    at.x = finite(x, START.x);
    at.z = finite(z, START.z);
    at.yaw = finite(yaw, START.yaw);
    at.pitch = Math.max(-85, Math.min(85, finite(pitch, START.pitch)));
  }
  const closed = (p.get("closed") ?? "")
    .split(",")
    .filter((s) => s !== "")
    .map(Number)
    .filter((n) => Number.isInteger(n) && n >= 0 && n < 64);
  const seedRaw = Number(p.get("seed"));
  const seed = Number.isInteger(seedRaw) && seedRaw >= 1 && seedRaw <= 0xffffffff ? seedRaw : DEFAULT_SEED;
  return {
    at,
    map: p.has("map"),
    closed: [...new Set(closed)].sort((a, b) => a - b),
    bob: p.has("bob"),
    af: p.has("af"),
    seed,
  };
}

const round = (n) => Math.round(n * 100) / 100;

/** The hash for `state` (defaults left out). */
export function hashFromState({
  at = START,
  map = false,
  closed = [],
  bob = false,
  af = false,
  seed = DEFAULT_SEED,
}) {
  const p = [];
  if (at.x !== START.x || at.z !== START.z || at.yaw !== START.yaw || at.pitch !== START.pitch) {
    p.push(`at=${[at.x, at.z, at.yaw, at.pitch].map(round).join(",")}`);
  }
  if (map) p.push("map");
  if (closed.length) p.push(`closed=${closed.join(",")}`);
  if (bob) p.push("bob");
  if (af) p.push("af");
  if (seed !== DEFAULT_SEED) p.push(`seed=${seed}`);
  return p.length ? `#${p.join("&")}` : "";
}

/** Keys that walk, as `[forward, strafe]` directions. */
export const MOVE_KEYS = Object.freeze({
  KeyW: [1, 0], ArrowUp: [1, 0],
  KeyS: [-1, 0], ArrowDown: [-1, 0],
  KeyA: [0, -1],
  KeyD: [0, 1],
});

/** Keys that turn, as degrees per second of yaw (positive = left). */
export const TURN_KEYS = Object.freeze({ ArrowLeft: 90, ArrowRight: -90 });

/** Walking speed, metres per second (a stroll). */
export const WALK_SPEED = 1.6;

/**
 * The walk for the keys held over `dt` seconds: `[forward, strafe, yawDeg]`.
 * Diagonals are not faster than straight. Pure.
 * @param {Iterable<string>} held KeyboardEvent.code values
 */
export function moveFor(held, dt) {
  let f = 0;
  let s = 0;
  let turn = 0;
  for (const k of held) {
    if (MOVE_KEYS[k]) {
      f += MOVE_KEYS[k][0];
      s += MOVE_KEYS[k][1];
    }
    if (TURN_KEYS[k]) turn += TURN_KEYS[k];
  }
  const len = Math.hypot(f, s);
  const step = len > 0 ? (WALK_SPEED * dt) / len : 0;
  return [f * step, s * step, turn * dt];
}

/**
 * `closed` with door `door` toggled: added (keeping the list sorted) if it
 * was open, removed if it was closed. Pure: returns a new array.
 * @param {number[]} closed sorted door indices
 * @param {number} door
 */
export function toggleDoor(closed, door) {
  return closed.includes(door)
    ? closed.filter((d) => d !== door)
    : [...closed, door].sort((a, b) => a - b);
}

/** The door button's label for the doors `closed`. */
export function doorButtonLabel(closed) {
  return closed.includes(FEATURE_DOOR) ? "Open the door to room 3" : "Close the door to room 3";
}

/** How many frame times the page averages over (about one second). */
export const FRAME_SAMPLES = 60;

/**
 * `samples` with `ms` appended, keeping only the latest `cap`. Pure.
 * @param {number[]} samples
 * @param {number} ms
 */
export function pushSample(samples, ms, cap = FRAME_SAMPLES) {
  const next = [...samples, ms];
  return next.length > cap ? next.slice(next.length - cap) : next;
}

/**
 * The average frame time as the page shows it. Browsers round
 * `performance.now()` to 0.1 ms, so one frame often reads 0; the average
 * over a walk is meaningful, and anything under that resolution says so.
 * @param {number[]} samples milliseconds
 */
export function frameTimeText(samples) {
  const avg = samples.reduce((a, b) => a + b, 0) / Math.max(1, samples.length);
  return avg < 0.1 ? "under 0.1 ms" : `${avg.toFixed(2)} ms`;
}

/**
 * The readouts panel's text, keyed by element id. Pure.
 * @param {ReturnType<typeof import("../../js/house-bridge.js").houseReadoutsFromArray>} r
 * @param {number[]} samples frame times, milliseconds
 */
export function readoutTexts(r, samples) {
  return {
    "r-rooms": `${r.roomsDrawn} of ${r.rooms}`,
    "r-objects": `${r.objectsDrawn} of ${r.objects}`,
    "r-portals": String(r.portals),
    "r-lights": `${r.lightsInFrame} of ${r.lights}`,
    "r-room": r.room ? `room ${r.room}` : "outside",
    "r-here": String(r.lightsHere),
    "r-lod": `${r.reducedDetail} of ${r.lodObjects}`,
    "r-ms": frameTimeText(samples),
    "r-ev": Number.isFinite(r.ev100) ? `EV ${r.ev100.toFixed(1)}` : "–",
    "r-adapt": formatLuminance(r.adaptationLuminance),
  };
}

/**
 * Formats the autofocus distance readout (`"3.4 m (f/1.8)"` or `"–"` when
 * unavailable). Pure.
 * @param {number} focusM
 * @param {boolean} shallowAf
 * @returns {string}
 */
export function focusReadoutText(focusM, shallowAf) {
  return Number.isFinite(focusM) ? `${focusM.toFixed(1)} m (${shallowAf ? "f/1.8" : "f/8"})` : "–";
}
