// "Blue + yellow": a grid with a row of mixed paint above a row of mixed
// light, and the percentage of yellow under each column.

import { el } from "./dom.js";
import { percent } from "../format.js";

/** The stage's children for the bridge's mixing answer `r`. */
export function mixingView(r) {
  const grid = el("div", { class: "steps", style: { gridTemplateColumns: `3.5rem repeat(${r.steps.length}, 1fr)` } });
  grid.append(el("div", { class: "rowname" }, "Paint"));
  for (const s of r.steps) grid.append(el("div", { class: "cell", style: { background: s.hex }, title: `${percent(s.yellow)} % yellow` }));
  grid.append(el("div", { class: "rowname" }, "Light"));
  for (const s of r.steps) grid.append(el("div", { class: "cell", style: { background: s.additive } }));
  grid.append(el("div", {}));
  for (const s of r.steps) grid.append(el("div", { class: "rowname", style: { textAlign: "center" } }, `${percent(s.yellow)}`));
  return [grid, el("p", { class: "caption" }, `Per cent ${r.yellow} in ${r.blue}, by weight.`)];
}
