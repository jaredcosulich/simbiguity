// controls.js — DOM readout/button sync and walking/look input binding for
// the walkable house demo. Keeps `demo.js` focused on frame lifecycle.

import {
  doorButtonLabel, FEATURE_DOOR, focusReadoutText, moveFor, MOVE_KEYS, readoutTexts, TURN_KEYS,
} from "./state.js";

/** Degrees of turn per CSS pixel dragged. */
export const LOOK_DEG_PER_PX = 0.25;

/**
 * Updates every readout line, crosshair visibility, and toggle button pressed
 * state in `doc` from the current house view, page `state`, timing `frameMs`,
 * and render `scale`.
 */
export function syncHouseUi(doc, view, state, frameMs, scale) {
  for (const [id, text] of Object.entries(readoutTexts(view.readouts(), frameMs))) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
  const scaleEl = doc.getElementById("r-scale");
  if (scaleEl) scaleEl.textContent = `${Math.round(scale * 100)} %`;
  const focusEl = doc.getElementById("r-focus");
  if (focusEl) focusEl.textContent = focusReadoutText(view.focusM(), state.af);
  const crosshairEl = doc.getElementById("crosshair");
  if (crosshairEl) crosshairEl.hidden = state.map || !state.af;
  const afBtn = doc.getElementById("af");
  if (afBtn) afBtn.setAttribute("aria-pressed", String(state.af));
  const doorBtn = doc.getElementById("door");
  if (doorBtn) {
    doorBtn.textContent = doorButtonLabel(state.closed);
    doorBtn.setAttribute("aria-pressed", String(state.closed.includes(FEATURE_DOOR)));
  }
  for (const b of doc.querySelectorAll("[data-view]")) {
    b.setAttribute("aria-pressed", String((b.dataset.view === "map") === state.map));
  }
  const bobBtn = doc.getElementById("bob");
  if (bobBtn) bobBtn.setAttribute("aria-pressed", String(state.bob));
}

/**
 * Binds WASD/arrow walking keys and pointer-drag look controls onto `canvas`.
 */
export function bindWalkLookInput(canvas, view, { draw, remember, requestFrame = requestAnimationFrame }) {
  const held = new Set();
  let last = 0;
  function tick(now) {
    if (!held.size) {
      last = 0;
      remember();
      return;
    }
    const intervalMs = last ? now - last : null;
    const dt = last ? Math.min(0.1, intervalMs / 1000) : 1 / 60;
    last = now;
    const [f, s, turn] = moveFor(held, dt);
    if (turn) view.look(turn, 0);
    if (f || s) view.walk(f, s);
    draw(intervalMs);
    requestFrame(tick);
  }
  canvas.tabIndex = 0;
  canvas.addEventListener("keydown", (e) => {
    if (!MOVE_KEYS[e.code] && !TURN_KEYS[e.code]) return;
    e.preventDefault();
    const was = held.size;
    held.add(e.code);
    if (!was) requestFrame(tick);
  });
  canvas.addEventListener("keyup", (e) => { held.delete(e.code); });
  canvas.addEventListener("blur", () => { held.clear(); });

  let drag = null;
  canvas.addEventListener("pointerdown", (e) => {
    canvas.focus();
    drag = { x: e.clientX, y: e.clientY };
    canvas.setPointerCapture(e.pointerId);
  });
  canvas.addEventListener("pointerup", () => { drag = null; remember(); });
  canvas.addEventListener("pointermove", (e) => {
    if (!drag) return;
    view.look(-(e.clientX - drag.x) * LOOK_DEG_PER_PX, -(e.clientY - drag.y) * LOOK_DEG_PER_PX);
    drag = { x: e.clientX, y: e.clientY };
    draw();
  });
}

/**
 * Wires the house panel's door, view-mode, head-bob, autofocus, and reset buttons.
 */
export function bindHouseControls(doc, { onDoor, onView, onBob, onAf, onReset }) {
  doc.getElementById("door")?.addEventListener("click", onDoor);
  for (const b of doc.querySelectorAll("[data-view]")) {
    b.addEventListener("click", () => onView(b.dataset.view === "map"));
  }
  doc.getElementById("bob")?.addEventListener("click", onBob);
  doc.getElementById("af")?.addEventListener("click", onAf);
  doc.getElementById("reset")?.addEventListener("click", onReset);
}
