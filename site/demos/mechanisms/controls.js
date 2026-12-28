// controls.js — the Mechanisms page's panel: the action buttons
// (`data-act`), the pause switch (`#pause`) and the readouts
// (`data-readout`). The markup is in index.html; this module binds and
// fills it. Every decision is made in Rust.

import { lockLabel, pawlLabel, readoutText } from "./readouts.js";

/** Shows whether time is paused on the pause switch. */
export function syncPause(root, paused) {
  const b = root.querySelector("#pause");
  if (b) b.setAttribute("aria-pressed", String(Boolean(paused)));
}

/** Shows whether clockwork sound is enabled on the sound switch. */
export function syncSound(root, enabled) {
  const b = root.querySelector("#sound");
  if (b) b.setAttribute("aria-pressed", String(Boolean(enabled)));
}

/**
 * Calls `onAct(name)` when an action button is pressed, `onPause()` when
 * the pause switch is, and `onSound()` when the sound switch is.
 */
export function bindControls(root, { onAct, onPause, onSound }) {
  for (const b of root.querySelectorAll("[data-act]")) {
    b.addEventListener("click", () => onAct(b.dataset.act));
  }
  const pause = root.querySelector("#pause");
  if (pause) pause.addEventListener("click", () => onPause());
  const sound = root.querySelector("#sound");
  if (sound && onSound) sound.addEventListener("click", () => onSound());
}

/** Writes readouts `r` into the panel, and relabels the lock button. */
export function showReadouts(root, r) {
  const text = readoutText(r);
  for (const el of root.querySelectorAll("[data-readout]")) {
    el.textContent = text[el.dataset.readout] ?? "–";
  }
  const lock = root.querySelector('[data-act="lock"]');
  if (lock) lock.textContent = lockLabel(r.locked);
  const pawl = root.querySelector('[data-act="release-pawl"]');
  if (pawl && r.ratchetPawl !== undefined) pawl.textContent = pawlLabel(r.ratchetPawl);
}
