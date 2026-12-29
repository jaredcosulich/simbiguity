// "Watch it break" demo link and `breaks` test path rendered alongside an assumption.

import { el } from "./dom.js";
import { watchUrl } from "./report-view.js";

export function renderAssumptionEdge(assumption) {
  const hasWatch = Boolean(assumption?.watch);
  const hasBreaks = Boolean(assumption?.breaks);
  if (!hasWatch && !hasBreaks) return null;
  return el(
    "span",
    { class: "assumption-edge" },
    hasWatch ? el("a", { class: "watch-break", href: watchUrl(assumption.watch) }, "Watch it break") : null,
    hasWatch && hasBreaks ? " · " : null,
    hasBreaks ? el("code", { class: "breaks-test" }, assumption.breaks) : null,
  );
}
