// Single axis card component for the Flagship Room Scorecard.

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { statusMeta } from "./scorecard-data.js";

/** Renders one axis card (Load, Usability, Realism, or Picture) inside the flagship scorecard grid. */
export function renderScorecardAxisCard({ title, status, headline, rows, note }) {
  const pill = statusMeta(status);
  const items = rows.map(([k, v]) => [el("dt", {}, k), el("dd", {}, v)]).flat();
  const children = [
    el("header", {}, el("h3", {}, title), renderPill(pill.cls, pill.label)),
    el("p", { class: "scorecard-headline" }, headline),
    el("dl", { class: "scorecard-metrics" }, items),
  ];
  if (note) children.push(el("p", { class: "scorecard-note" }, note));
  return el(
    "article",
    { class: `scorecard-card ${status === "regression" ? "failing" : ""}`.trim(), "data-axis": title.toLowerCase() },
    children,
  );
}
