// catalog-view.js — full cited swatch catalog tab composing summary stats, cards, and bibliography.

import { materialCategory, uniqueSourceKeys } from "../state.js";
import { el } from "./dom.js";
import { materialCard } from "./material-card.js";
import { bibliography } from "./bibliography.js";

/** Renders the full catalog view: KPI bar, filtered swatch cards, and cited sources. */
export function catalogView(data, state) {
  const { entries, sourcesById, sourceMap, sourcesList } = data;
  const visible = state.filter === "all"
    ? entries
    : entries.filter((e) => materialCategory(e) === state.filter);

  const countEl = document.getElementById("catalog-count");
  if (countEl) countEl.textContent = `Showing ${visible.length} of ${entries.length} materials`;

  const metalCount = entries.filter((e) => e.metal).length;
  const summary = el("div", { class: "summary-bar" },
    el("div", { class: "summary-stat" }, el("div", { class: "k" }, "Catalog materials"), el("div", { class: "v" }, String(entries.length))),
    el("div", { class: "summary-stat" }, el("div", { class: "k" }, "Cited sources"), el("div", { class: "v" }, String(sourcesList.length))),
    el("div", { class: "summary-stat" }, el("div", { class: "k" }, "Metals / dielectrics"), el("div", { class: "v" }, `${metalCount} / ${entries.length - metalCount}`)),
    el("div", { class: "summary-stat" }, el("div", { class: "k" }, "Domains per entry"), el("div", { class: "v" }, "Look · Mech · Heat · Sound")),
  );

  const grid = el("div", { class: "catalog-grid" });
  const usedSources = new Set();

  for (const entry of visible) {
    const citeRec = sourcesById.get(entry.id) || {};
    for (const k of uniqueSourceKeys(citeRec)) usedSources.add(k);
    grid.append(materialCard(entry, citeRec, sourceMap));
  }

  return [summary, grid, bibliography(sourcesList, usedSources)];
}
