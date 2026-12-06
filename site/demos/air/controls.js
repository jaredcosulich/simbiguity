// controls.js — the "light in the air" demo's control panel: the room
// buttons and the air on/off buttons. The markup is in index.html; this
// module syncs and binds it.

/**
 * Which buttons read as pressed for `state`, keyed by the button's
 * `data-room` / `data-air` value. Pure.
 * @param {{ room: string, air: boolean }} state
 * @param {readonly string[]} rooms
 * @returns {{ room: Record<string, boolean>, air: Record<string, boolean> }}
 */
export function pressedStates(state, rooms) {
  const room = {};
  for (const r of rooms) room[r] = r === state.room;
  return { room, air: { on: state.air, off: !state.air } };
}

/** Makes every button in `doc` show `pressed` (from `pressedStates`). */
export function syncControls(doc, pressed) {
  for (const b of doc.querySelectorAll("[data-room]")) b.setAttribute("aria-pressed", String(pressed.room[b.dataset.room] === true));
  for (const b of doc.querySelectorAll("[data-air]")) b.setAttribute("aria-pressed", String(pressed.air[b.dataset.air] === true));
}

/** Calls `go(change)` with the state change each button asks for. */
export function bindControls(doc, go) {
  for (const b of doc.querySelectorAll("[data-room]")) b.addEventListener("click", () => go({ room: b.dataset.room }));
  for (const b of doc.querySelectorAll("[data-air]")) b.addEventListener("click", () => go({ air: b.dataset.air === "on" }));
}
