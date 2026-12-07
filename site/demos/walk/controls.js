// controls.js — the walk demo's controls: which keys walk and turn, the
// "Try it" place buttons, and the walk a place plays. Pure except
// `fillPlaces`, which builds the buttons.

import { hashFromState } from "./state.js";

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

/** Keys that walk, as `[forward, strafe]`. */
export const MOVE_KEYS = Object.freeze({
  KeyW: [1, 0], ArrowUp: [1, 0],
  KeyS: [-1, 0], ArrowDown: [-1, 0],
  KeyA: [0, -1],
  KeyD: [0, 1],
});

/** Keys that turn, degrees per second (positive turns left). */
export const TURN_KEYS = Object.freeze({ ArrowLeft: 90, ArrowRight: -90 });

/** The key that pushes whatever is under the crosshair. */
export const PUSH_KEY = "KeyE";

/** Whether the demo handles key `code` (so the page should not scroll). */
export function isWalkKey(code) {
  return Boolean(MOVE_KEYS[code] || TURN_KEYS[code]);
}

/**
 * The walk input and turn rate for the keys held.
 * @param {Iterable<string>} held key codes
 * @returns {{ forward: number, strafe: number, turn: number }}
 */
export function inputFor(held) {
  let forward = 0;
  let strafe = 0;
  let turn = 0;
  for (const code of held) {
    const m = MOVE_KEYS[code];
    if (m) { forward += m[0]; strafe += m[1]; }
    turn += TURN_KEYS[code] ?? 0;
  }
  return { forward: clamp(forward, -1, 1), strafe: clamp(strafe, -1, 1), turn };
}

/** No place's walk playing. */
export const NO_AUTO = Object.freeze({ forward: 0, steps: 0 });

/**
 * This frame's intent: the keys held, unless a place's walk is playing.
 * Pressing any key takes over from the walk (it is cancelled).
 * @param {Set<string>} held key codes
 * @param {{ forward: number, steps: number }} auto the walk playing
 */
export function frameIntent(held, auto) {
  const keys = inputFor(held);
  const playing = held.size ? NO_AUTO : auto;
  const forward = playing.steps > 0 ? playing.forward : keys.forward;
  return { forward, strafe: keys.strafe, turn: keys.turn, auto: playing };
}

/** `auto` after `ran` more fixed steps have run. */
export function afterSteps(auto, ran) {
  return { forward: auto.forward, steps: auto.steps - ran };
}

/** The hash a place's button writes: its pose and the walk it replays. */
export function placeHash(place) {
  return hashFromState({ at: place.at, walk: place.walk, steps: place.steps });
}

/**
 * Fills `container` with one button per place, calling `onPick(place)`
 * when one is clicked.
 * @param {Document} doc
 * @param {HTMLElement} container
 * @param {ReadonlyArray<{ label: string }>} places
 * @param {(place: object) => void} onPick
 */
export function fillPlaces(doc, container, places, onPick) {
  for (const place of places) {
    const b = doc.createElement("button");
    b.type = "button";
    b.textContent = place.label;
    b.addEventListener("click", () => onPick(place));
    container.append(b);
  }
}
