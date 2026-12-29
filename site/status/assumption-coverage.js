// Overall model-card assumption edge coverage line above the capability cards.

import { el } from "./dom.js";
import { assumptionCoverageLine } from "./report-view.js";

export function renderAssumptionCoverage(report) {
  const coverage = assumptionCoverageLine(report);
  if (!coverage) return null;
  return el("p", { class: "assumption-coverage" }, coverage);
}
