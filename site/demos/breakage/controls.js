// controls.js — pointer orbit/zoom, preset/floor buttons, drop-height slider and readouts.

import { readoutText } from "./readouts.js";

/** Syncs button active states and slider label for the Breakage UI. */
export function syncControls(root, { preset, floor, height, paused }) {
  for (const b of root.querySelectorAll("[data-preset]")) {
    b.setAttribute("aria-pressed", String(b.dataset.preset === preset));
  }
  for (const b of root.querySelectorAll("[data-floor]")) {
    b.setAttribute("aria-pressed", String(b.dataset.floor === floor));
  }
  const pause = root.querySelector("#pause");
  if (pause) pause.setAttribute("aria-pressed", String(Boolean(paused)));
  const slider = root.querySelector("#height");
  if (slider) slider.value = height.toFixed(2);
  const label = root.querySelector("#height-value");
  if (label) label.textContent = `${height.toFixed(2)} m`;
}

/** Wires orbit drag, wheel zoom, presets, height slider, floor toggle and controls. */
export function bindControls(root, canvas, demo, { onPreset, onFloor, onHeight, onDrop, onPause }) {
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
  for (const b of root.querySelectorAll("[data-floor]")) {
    b.addEventListener("click", () => onFloor(b.dataset.floor));
  }
  const slider = root.querySelector("#height");
  if (slider) {
    slider.addEventListener("input", () => onHeight(Number(slider.value)));
  }
  const drop = root.querySelector("#drop");
  if (drop) drop.addEventListener("click", () => onDrop());
  const pause = root.querySelector("#pause");
  if (pause) pause.addEventListener("click", () => onPause());
}

/** Updates all `[data-readout]` elements from raw numeric readouts. */
export function showReadouts(root, r) {
  const text = readoutText(r);
  for (const el of root.querySelectorAll("[data-readout]")) {
    el.textContent = text[el.dataset.readout] ?? "–";
  }
}
