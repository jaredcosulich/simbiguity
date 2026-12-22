// "Real-GPU Demo Health": composes the per-demo health sweep summary cards,
// regression alert banner, and full per-demo table on the engine status page,
// reusing the scorecard UI primitives.

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { renderScorecardAlert } from "./scorecard-alert.js";
import { renderScorecardAxisCard } from "./scorecard-axis-card.js";
import { renderSectionIntro } from "./section-intro.js";
import { renderDemoHealthTable } from "./demo-health-table.js";
import {
  buildDemoHealthCards,
  buildDemoHealthMetaParts,
  demoHealthStatusMeta,
  demoHealthUrl,
  isDemoHealthData,
  loadDemoHealth,
  shouldFocusDemoHealth,
} from "./demo-health-data.js";

export {
  demoHealthUrl,
  isDemoHealthData,
  loadDemoHealth,
  shouldFocusDemoHealth,
};

/** Renders the Real-GPU Demo Health section for the engine status page. */
export function renderDemoHealth(data) {
  if (!isDemoHealthData(data)) return [];

  const verdict = demoHealthStatusMeta(data.verdict);
  const intro = renderSectionIntro(
    "demo-health",
    "Real-GPU demo health",
    "Every demo in the manifest checked on a real hardware GPU: ready signal, load time, non-blank/non-black picture, clean readouts, and frame p95 during its 3 s main interaction.",
  );
  const metaBar = el(
    "p",
    { class: "scorecard-meta" },
    renderPill(verdict.cls, `Demo health: ${verdict.label}`),
    " ",
    el("span", {}, buildDemoHealthMetaParts(data).join(" · ")),
  );

  const nodes = [intro, metaBar];
  const alert = renderScorecardAlert(data.regressions);
  if (alert) nodes.push(alert);

  const cards = buildDemoHealthCards(data).map(renderScorecardAxisCard);
  nodes.push(el("div", { class: "scorecard-grid" }, cards));
  nodes.push(renderDemoHealthTable(data.demos));

  return nodes;
}
