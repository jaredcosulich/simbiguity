// controls.js — the Hands page's inputs: the pointer on the canvas (take
// hold, move, let go), the wheel (push / pull), keys (Q / E tilt, Shift
// precision), the preset buttons (`data-preset`), the pause switch
// (`#pause`) and the readouts (`data-readout`). Every decision is made
// in Rust; this only forwards events and fills the panel.

import { readoutText } from "./readouts.js";

/** How far one wheel notch pushes or pulls the held point, metres. */
export const WHEEL_STEP = 0.01;
/** How far one press of Q or E turns the hand, radians (5°). */
export const TILT_STEP = Math.PI / 36;

/** The key's effect: a tilt in radians, a precision switch, or nothing. */
export function keyAction(key, down) {
  if (key === "Shift") return { precision: down };
  if (!down) return null;
  if (key === "q" || key === "Q") return { tilt: TILT_STEP };
  if (key === "e" || key === "E") return { tilt: -TILT_STEP };
  return null;
}

/**
 * How far one wheel event pushes the held point, metres: one fixed step
 * per notch whatever the device reports (scrolling down pushes away),
 * nothing for a sideways scroll.
 */
export function wheelPush(deltaY) {
  return Math.sign(deltaY) * WHEEL_STEP;
}

/** Shows whether time is paused on the pause switch. */
export function syncPause(root, paused) {
  const b = root.querySelector("#pause");
  if (b) b.setAttribute("aria-pressed", String(Boolean(paused)));
}

/** Shows whether sound is on on the sound switch. */
export function syncSound(root, enabled) {
  const b = root.querySelector("#sound");
  if (b) b.setAttribute("aria-pressed", String(Boolean(enabled)));
}

/**
 * Forwards the canvas pointer, wheel and keys to `room`, and the panel's
 * buttons to `onPreset(name)` / `onPause()` / `onSound()`. `pixel(event)`
 * turns an event into canvas pixels `[x, y, width, height]`.
 */
export function bindControls(root, canvas, room, pixel, { onPreset, onPause, onSound }) {
  canvas.addEventListener("pointerdown", (e) => {
    canvas.setPointerCapture?.(e.pointerId);
    room.down(...pixel(e));
  });
  canvas.addEventListener("pointermove", (e) => room.move(...pixel(e)));
  const up = () => room.up();
  canvas.addEventListener("pointerup", up);
  canvas.addEventListener("pointercancel", up);
  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    room.push(wheelPush(e.deltaY));
  }, { passive: false });
  const key = (down) => (e) => {
    const a = keyAction(e.key, down);
    if (!a) return;
    if ("tilt" in a) room.tilt(a.tilt);
    if ("precision" in a) room.precision(a.precision);
  };
  root.addEventListener("keydown", key(true));
  root.addEventListener("keyup", key(false));
  for (const b of root.querySelectorAll("[data-preset]")) {
    b.addEventListener("click", () => onPreset(b.dataset.preset));
  }
  const pause = root.querySelector("#pause");
  if (pause) pause.addEventListener("click", () => onPause());
  const sound = root.querySelector("#sound");
  if (sound && onSound) sound.addEventListener("click", () => onSound());
}

/** Writes readouts `r` into the panel. */
export function showReadouts(root, r) {
  const text = readoutText(r);
  for (const el of root.querySelectorAll("[data-readout]")) {
    el.textContent = text[el.dataset.readout] ?? "–";
  }
}
