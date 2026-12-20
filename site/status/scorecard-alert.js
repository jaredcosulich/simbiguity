// Regression alert banner component for the Flagship Room Scorecard.

import { el } from "./dom.js";

/** Renders the regression alert banner when one or more scorecard axes regressed. */
export function renderScorecardAlert(regressions) {
  if (!Array.isArray(regressions) || regressions.length === 0) return null;
  return el(
    "div",
    { class: "scorecard-alert", role: "alert" },
    el("strong", {}, "Scorecard regression flagged:"),
    el("ul", {}, regressions.map((msg) => el("li", {}, msg))),
  );
}
