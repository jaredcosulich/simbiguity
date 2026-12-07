// "Hot bodies": a strip of black-body colours with familiar glowing things
// marked beneath it.

import { el } from "./dom.js";
import { markOffset } from "../format.js";

/** The stage's children for the bridge's blackbody answer `r`. */
export function blackbodyView(r) {
  const strip = el("div", { class: "strip" });
  for (const s of r.strip) strip.append(el("div", { style: { background: s.hex } }));
  const marks = el("div", { class: "marks" });
  r.marks.forEach((m, i) => marks.append(el("span", { style: markOffset(m.at, i) }, `${m.name} ${m.kelvin} K`)));
  return [strip, marks, el("p", { class: "caption" }, `${r.from} K to ${r.to} K, each colour at full brightness.`)];
}
