// controls.js — pointer orbit/zoom, preset buttons, press/pause toggles and readouts.

import { readoutText } from "./readouts.js";

/** Syncs button active states for preset, pause and actuator press. */
export function syncButtons(root, { preset, paused, pressing }) {
  for (const b of root.querySelectorAll("[data-preset]")) {
    b.setAttribute("aria-pressed", String(b.dataset.preset === preset));
  }
  const pause = root.querySelector("#pause");
  if (pause) pause.setAttribute("aria-pressed", String(Boolean(paused)));
  const press = root.querySelector("#press");
  if (press) press.setAttribute("aria-pressed", String(Boolean(pressing)));
}

/** Wires orbit drag, wheel zoom and side-panel buttons. */
export function bindControls(root, canvas, demo, { onPreset, onPause, onPress }) {
  let dragging = false;
  let lastX = 0;
  let lastY = 0;

  canvas.addEventListener("pointerdown", (e) => {
    dragging = true;
    lastX = e.clientX;
    lastY = e.clientY;
    canvas.setPointerCapture?.(e.pointerId);
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    const dx = e.clientX - lastX;
    const dy = e.clientY - lastY;
    lastX = e.clientX;
    lastY = e.clientY;
    demo.orbit(-dx * 0.008, dy * 0.008);
  });
  const end = () => { dragging = false; };
  canvas.addEventListener("pointerup", end);
  canvas.addEventListener("pointercancel", end);
  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    demo.zoom(e.deltaY > 0 ? 1.1 : 1 / 1.1);
  }, { passive: false });

  for (const b of root.querySelectorAll("[data-preset]")) {
    b.addEventListener("click", () => onPreset(b.dataset.preset));
  }
  const pause = root.querySelector("#pause");
  if (pause) pause.addEventListener("click", () => onPause());
  const press = root.querySelector("#press");
  if (press) press.addEventListener("click", () => onPress());
}

/** Updates all `[data-readout]` elements from raw numeric readouts. */
export function showReadouts(root, r) {
  const text = readoutText(r);
  for (const el of root.querySelectorAll("[data-readout]")) {
    el.textContent = text[el.dataset.readout] ?? "–";
  }
}
