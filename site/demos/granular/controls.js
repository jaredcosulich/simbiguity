// controls.js — pointer orbit/zoom, preset/material buttons, moisture slider and readouts.

import { readoutText } from "./readouts.js";

/** Syncs button active states and moisture slider label for the Granular UI. */
export function syncControls(root, { preset, material, moisture, paused }) {
  for (const b of root.querySelectorAll("[data-preset]")) {
    b.setAttribute("aria-pressed", String(b.dataset.preset === preset));
  }
  for (const b of root.querySelectorAll("[data-material]")) {
    b.setAttribute("aria-pressed", String(b.dataset.material === material));
  }
  const pause = root.querySelector("#pause");
  if (pause) pause.setAttribute("aria-pressed", String(Boolean(paused)));
  const slider = root.querySelector("#moisture");
  if (slider) slider.value = moisture.toFixed(2);
  const label = root.querySelector("#moisture-value");
  if (label) label.textContent = `${Math.round(moisture * 100)}%`;
}

/** Wires orbit drag, wheel zoom, presets, material buttons, moisture slider and controls. */
export function bindControls(root, canvas, demo, { onPreset, onMaterial, onMoisture, onReset, onPause }) {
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
  for (const b of root.querySelectorAll("[data-material]")) {
    b.addEventListener("click", () => onMaterial(b.dataset.material));
  }
  const slider = root.querySelector("#moisture");
  if (slider) {
    slider.addEventListener("input", () => onMoisture(Number(slider.value)));
  }
  const reset = root.querySelector("#reset");
  if (reset) reset.addEventListener("click", () => onReset());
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
