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

/**
 * Calls `onAct(name)` when an action button is pressed and
 * `onPause()` when the pause switch is.
 */
export function bindControls(root, { onAct, onPause }) {
  for (const b of root.querySelectorAll("[data-act]")) {
    b.addEventListener("click", () => onAct(b.dataset.act));
  }
  const pause = root.querySelector("#pause");
  if (pause) pause.addEventListener("click", () => onPause());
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
