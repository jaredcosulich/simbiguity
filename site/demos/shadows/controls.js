// controls.js — the shadows demo's control panel: the room buttons and the
// light-size buttons. The panel's markup is in index.html; this module
// syncs and binds it.

/**
 * Which buttons read as pressed for `state`, keyed by the button's
 * `data-room` / `data-size` value. Pure.
 * @param {{ room: string, size: number }} state
 * @param {readonly string[]} rooms
 * @param {number} sizes how many size steps there are
 * @returns {{ room: Record<string, boolean>, size: Record<string, boolean> }}
 */
export function pressedStates(state, rooms, sizes) {
  const room = {};
  for (const r of rooms) room[r] = r === state.room;
  const size = {};
  for (let s = 0; s < sizes; s++) size[s] = s === state.size;
  return { room, size };
}

/** Makes every button in `doc` show `pressed` (from `pressedStates`). */
export function syncControls(doc, pressed) {
  for (const b of doc.querySelectorAll("[data-room]")) b.setAttribute("aria-pressed", String(pressed.room[b.dataset.room] === true));
  for (const b of doc.querySelectorAll("[data-size]")) b.setAttribute("aria-pressed", String(pressed.size[b.dataset.size] === true));
}

/** Calls `go(change)` with the state change each button asks for. */
export function bindControls(doc, go) {
  for (const b of doc.querySelectorAll("[data-room]")) b.addEventListener("click", () => go({ room: b.dataset.room }));
  for (const b of doc.querySelectorAll("[data-size]")) b.addEventListener("click", () => go({ size: Number(b.dataset.size) }));
}
