// state.js — the walk demo's page state, read from and written to the URL
// hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #at=-6,0,3.5,0,0   soles at x = −6, y = 0, z = 3.5, facing yaw 0°
//                      (toward −z), pitch 0° (default: the middle of the room)
//   #walk=1            hold "forward" from the start (−1..1)
//   #steps=240         run 240 fixed 1/60 s steps before the first frame, so
//                      a link shows exactly where that walk ends up
//   #wet=0.8           the ramp is 80 % wet (0 dry … 1 soaked)
//   #push=1            push whatever is under the crosshair before walking
//   #then=x,y,z,yaw,pitch  after the walk, let things settle for a second
//                      and step back to look from here

/** Where the walker starts: soles at the middle of the room's near half. */
export const START = Object.freeze({ x: 0, y: 0, z: 5, yaw: 0, pitch: 0 });

/** The controller's fixed step (WALK_STEP in walk.rs), seconds. */
export const STEP = 1 / 60;

/** Most steps a link may ask for (one minute). */
export const MAX_STEPS = 3600;

/** Steps run with no input before a `then` view (one second). */
export const SETTLE_STEPS = 60;

/**
 * Places to jump to, each with a walk that shows what happens there.
 * `at` is the pose; `walk` and `steps` replay a walk forward from it.
 */
export const PLACES = Object.freeze([
  { id: "stairs", label: "Climb the stairs", at: { x: -6, y: 0, z: 3.5, yaw: 0, pitch: -10 }, walk: 1, steps: 300 },
  { id: "ramp", label: "Walk up the ramp", at: { x: 6, y: 0, z: 4.5, yaw: 0, pitch: -10 }, walk: 1, steps: 240 },
  { id: "steep", label: "Try the 50° slope", at: { x: 0, y: 0, z: -2, yaw: 0, pitch: -15 }, walk: 1, steps: 180 },
  { id: "wall", label: "Slide along the wall", at: { x: 2.4, y: 0, z: 1.5, yaw: 0, pitch: 0 }, walk: 1, steps: 180 },
  { id: "ledge", label: "Walk off the ledge", at: { x: -3.6, y: 2, z: -3, yaw: -90, pitch: -30 }, walk: 1, steps: 75 },
  { id: "books", label: "Look at the bookshelf", at: { x: -2.3, y: 0, z: 4.6, yaw: 90, pitch: -18 }, walk: 0, steps: 0 },
  { id: "crates", label: "Walk into the crates", at: { x: 2.6, y: 0, z: 6.3, yaw: -90, pitch: -15 }, walk: 1, steps: 75 },
  { id: "slope", label: "Watch the ramp crate", at: { x: 4.2, y: 0, z: 2.2, yaw: -70, pitch: -18 }, walk: 0, steps: 0 },
]);

function finite(v, fallback) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

/**
 * @param {string} hash e.g. "#at=-6,0,3.5,0,0&walk=1&steps=240"
 * @returns {{ at: {x:number,y:number,z:number,yaw:number,pitch:number}, walk: number, steps: number }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const at = { ...START };
  if (p.has("at")) {
    const [x, y, z, yaw, pitch] = p.get("at").split(",");
    at.x = finite(x, START.x);
    at.y = finite(y, START.y);
    at.z = finite(z, START.z);
    at.yaw = finite(yaw, START.yaw);
    at.pitch = clamp(finite(pitch, START.pitch), -85, 85);
  }
  const walk = clamp(finite(p.get("walk"), 0), -1, 1);
  const steps = Math.round(clamp(finite(p.get("steps"), 0), 0, MAX_STEPS));
  const wet = clamp(finite(p.get("wet"), 0), 0, 1);
  const push = p.get("push") === "1";
  let then = null;
  if (p.has("then")) {
    const [x, y, z, yaw, pitch] = p.get("then").split(",");
    then = {
      x: finite(x, START.x),
      y: finite(y, START.y),
      z: finite(z, START.z),
      yaw: finite(yaw, START.yaw),
      pitch: clamp(finite(pitch, START.pitch), -85, 85),
    };
  }
  return { at, walk, steps, wet, push, then };
}

const round = (n) => Math.round(n * 100) / 100;

/** The hash for `state` (defaults left out). */
export function hashFromState({ at = START, walk = 0, steps = 0, wet = 0, push = false, then = null }) {
  const p = [];
  if (["x", "y", "z", "yaw", "pitch"].some((k) => at[k] !== START[k])) {
    p.push(`at=${[at.x, at.y, at.z, at.yaw, at.pitch].map(round).join(",")}`);
  }
  if (walk) p.push(`walk=${walk}`);
  if (steps) p.push(`steps=${steps}`);
  if (wet) p.push(`wet=${round(wet)}`);
  if (push) p.push("push=1");
  if (then) p.push(`then=${[then.x, then.y, then.z, then.yaw, then.pitch].map(round).join(",")}`);
  return p.length ? `#${p.join("&")}` : "";
}
