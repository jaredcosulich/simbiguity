// The flames page's DOM updates: copying readouts into place, marking the
// chosen scene and filling the pickers. Kept apart from demo.js (which only
// boots the page and runs the frame loop) so each can be tested against a
// fake document.

import { fillTable } from "../../js/table.js";
import { doorLabel, flameRows, fuelRows, litLabel } from "./readouts.js";

// Copies the bridge's readouts into the page's text, tables and buttons.
export function showReadouts(r, door, wickLabel) {
  document.getElementById("time").textContent = r.time;
  document.getElementById("lit").textContent = litLabel(r);
  document.getElementById("axes").textContent = r.axes;
  document.getElementById("second-axes").textContent = r.secondAxes;
  document.getElementById("colour").style.background = r.colour;
  fillTable(document.getElementById("flame"), flameRows(r));
  fillTable(document.getElementById("sources"), fuelRows(r));
  const label = doorLabel(r);
  door.hidden = label === null;
  if (label !== null) {
    door.textContent = label;
    door.setAttribute("aria-pressed", String(r.door === "open"));
  }
  wickLabel.hidden = r.wick === null;
}

// Marks the chosen scene's tab and shows only that scene's description.
export function showScene(name) {
  for (const b of document.querySelectorAll("[data-scene]")) {
    b.setAttribute("aria-selected", String(b.dataset.scene === name));
  }
  for (const p of document.querySelectorAll("[data-about]")) p.hidden = p.dataset.about !== name;
}

// Fills a <select> with { value, label } choices.
export function fillSelect(select, choices) {
  select.replaceChildren(
    ...choices.map(({ value, label }) => {
      const o = document.createElement("option");
      o.value = String(value);
      o.textContent = label;
      return o;
    }),
  );
}
