// "Flagship room scorecard": composes the three-axis flagship room scorecard
// (load time, walking smoothness, and realism FLIP joined for the same commit)
// alongside the realism board on the engine status page.

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { renderScorecardAlert } from "./scorecard-alert.js";
import { renderScorecardAxisCard } from "./scorecard-axis-card.js";
import {
  buildLoadCardModel,
  buildRealismCardModel,
  buildScorecardMetaParts,
  buildUsabilityCardModel,
  isScorecardData,
  joinScorecardRealism,
  loadScorecard,
  scorecardUrl,
  shouldFocusScorecard,
  statusMeta,
} from "./scorecard-data.js";
import { renderSectionIntro } from "./section-intro.js";

export {
  isScorecardData,
  joinScorecardRealism,
  loadScorecard,
  scorecardUrl,
  shouldFocusScorecard,
};

/** Renders the Flagship Room Scorecard section for the engine status page. */
export function renderFlagshipScorecard(scorecard, { realism = null, commit = null } = {}) {
  const joined = joinScorecardRealism(scorecard, realism, commit);
  if (!joined) return [];

  const { load, usability, realism: real } = joined.axes;
  const verdict = statusMeta(joined.verdict);
  const intro = renderSectionIntro(
    "flagship-scorecard",
    "Flagship room scorecard",
    "Load time, walking smoothness and still-frame realism measured together on the same build. Budgets stay advisory; regressions past tolerance fail the scorecard.",
  );
  const metaBar = el(
    "p",
    { class: "scorecard-meta" },
    renderPill(verdict.cls, `Scorecard: ${verdict.label}`),
    " ",
    el("span", {}, buildScorecardMetaParts(joined).join(" · ")),
  );

  const nodes = [intro, metaBar];
  const alert = renderScorecardAlert(joined.regressions);
  if (alert) nodes.push(alert);

  const grid = el(
    "div",
    { class: "scorecard-grid" },
    renderScorecardAxisCard(buildLoadCardModel(load, usability)),
    renderScorecardAxisCard(buildUsabilityCardModel(usability)),
    renderScorecardAxisCard(buildRealismCardModel(real)),
  );
  nodes.push(grid);
  return nodes;
}
