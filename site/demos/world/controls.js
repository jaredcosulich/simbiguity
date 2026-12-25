// controls.js — HUD readout formatting, control state sync, and DOM bindings
// for the "One walkable world" demo.

import { PLACES, clampHour } from "./state.js";

/** Formats fractional solar hour (`0..24`) as `HH:MM`. Pure. */
export function formatHour(hour) {
  const totalMin = Math.round(hour * 60);
  const hh = Math.floor(totalMin / 60) % 24;
  const mm = totalMin % 60;
  return `${String(hh).padStart(2, "0")}:${String(mm).padStart(2, "0")}`;
}

/** Formats world bridge readouts into display strings for the HUD. Pure. */
export function formatReadouts(r) {
  const stageMs = r.stageMs
    ? `core ${r.stageMs.core.toFixed(1)} · rings ${r.stageMs.rings.toFixed(1)} · rocks ${r.stageMs.rocks.toFixed(1)} · fields ${r.stageMs.fields.toFixed(1)} ms`
    : "–";
  return {
    location: r.inside ? "Inside cottage" : "Outside on hillside",
    cells: String(r.cellsDrawn),
    outside: r.outsideSeen ? "yes" : "no",
    nodes: String(r.nodesDrawn),
    clipmap: r.clipmapVertices.toLocaleString("en-US"),
    ev100: `${r.ev100.toFixed(2)} EV (${r.adaptationLuminance.toFixed(1)} cd/m²)`,
    stream: `${r.streamStage} (${Math.round(r.streamPct)}%)`,
    stages: stageMs,
    pos: `${r.eye.x.toFixed(1)} m, ${r.eye.z.toFixed(1)} m`,
  };
}

/** Writes formatted readout strings into the HUD `<dd>` elements. */
export function writeReadouts(doc, readouts, rendererLabel = null) {
  const text = formatReadouts(readouts);
  const map = {
    "r-location": text.location,
    "r-cells": text.cells,
    "r-outside": text.outside,
    "r-nodes": text.nodes,
    "r-clipmap": text.clipmap,
    "r-ev100": text.ev100,
    "r-stream": text.stream,
    "r-stages": text.stages,
    "r-pos": text.pos,
    ...(rendererLabel ? { "r-renderer": rendererLabel } : {}),
  };
  for (const [id, val] of Object.entries(map)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = val;
  }
}

/** Computes pressed/active states for the control panel buttons. Pure. */
export function pressedStates(state) {
  const places = {};
  for (const p of PLACES) places[p] = p === state.place;
  return {
    places,
    doorOpen: Boolean(state.doorOpen),
  };
}

/** Syncs sliders, readouts and pressed states in `doc` to `state`. */
export function syncControls(doc, state) {
  const pressed = pressedStates(state);
  const hourSlider = doc.getElementById("hour");
  const hourOut = doc.getElementById("hour-out");
  const doorBtn = doc.getElementById("door-toggle");

  if (hourSlider) hourSlider.value = String(state.hour);
  if (hourOut) hourOut.textContent = formatHour(state.hour);
  if (doorBtn) {
    doorBtn.setAttribute("aria-pressed", String(pressed.doorOpen));
    doorBtn.textContent = pressed.doorOpen ? "Front door: Open" : "Front door: Shut";
  }
  for (const b of doc.querySelectorAll("[data-place]")) {
    b.setAttribute("aria-pressed", String(pressed.places[b.dataset.place] === true));
  }
}

/** Wires control panel inputs in `doc` to callbacks. */
export function bindControls(doc, { onHour, onDoorToggle, onPlace }) {
  const hourSlider = doc.getElementById("hour");
  const doorBtn = doc.getElementById("door-toggle");
  if (hourSlider) {
    hourSlider.addEventListener("input", () => onHour(clampHour(Number(hourSlider.value))));
  }
  for (const b of doc.querySelectorAll("[data-preset-hour]")) {
    b.addEventListener("click", () => onHour(clampHour(Number(b.dataset.presetHour))));
  }
  if (doorBtn) {
    doorBtn.addEventListener("click", () => onDoorToggle());
  }
  for (const b of doc.querySelectorAll("[data-place]")) {
    b.addEventListener("click", () => onPlace(b.dataset.place));
  }
}
