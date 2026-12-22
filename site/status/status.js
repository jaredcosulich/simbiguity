// The engine status page: fetch report.json and render the build identity,
// capability cards with live demos, the crate table and every test.
// Each section is its own module; pure logic lives in report-view.js.

import { renderCapabilities } from "./capabilities-section.js";
import { renderCrates } from "./crates-section.js";
import { renderHeader } from "./header.js";
import { renderLoadError } from "./load-error.js";
import { loadReport } from "./load-report.js";
import { parseFilters, reportUrl } from "./report-view.js";
import { renderRealism } from "./realism-section.js";
import {
  loadScorecard,
  renderFlagshipScorecard,
  scorecardUrl,
  shouldFocusScorecard,
} from "./scorecard-section.js";
import { renderValidation } from "./validation-section.js";
import { renderTests } from "./tests-section.js";
import { loadBench, renderBench } from "./bench-section.js";
import {
  demoHealthUrl,
  loadDemoHealth,
  renderDemoHealth,
  shouldFocusDemoHealth,
} from "./demo-health-section.js";

const root = document.getElementById("status");

async function main() {
  const url = reportUrl(location.search);
  let report;
  try {
    report = await loadReport(url);
  } catch (err) {
    root.replaceChildren(renderLoadError(url, err));
    return;
  }
  const [bench, scorecard, demoHealth] = await Promise.all([
    loadBench("bench.json"),
    loadScorecard(scorecardUrl(location.search)),
    loadDemoHealth(demoHealthUrl(location.search)),
  ]);
  const focusScorecard = shouldFocusScorecard(location.search, location.hash);
  const focusDemoHealth = shouldFocusDemoHealth(location.search, location.hash);
  const scorecardBlock = [
    renderFlagshipScorecard(scorecard, { realism: report.realism, commit: report.commit }),
    renderRealism(report.realism),
  ];
  const demoHealthBlock = renderDemoHealth(demoHealth);
  const sections = focusDemoHealth
    ? [
        renderHeader(report),
        demoHealthBlock,
        scorecardBlock,
        renderCapabilities(report),
        renderValidation(report.validation, { repository: report.repository }),
        renderBench(bench),
        renderCrates(report),
        renderTests(report),
      ]
    : focusScorecard
      ? [
          renderHeader(report),
          scorecardBlock,
          demoHealthBlock,
          renderCapabilities(report),
          renderValidation(report.validation, { repository: report.repository }),
          renderBench(bench),
          renderCrates(report),
          renderTests(report),
        ]
      : [
          renderHeader(report),
          renderCapabilities(report),
          scorecardBlock,
          demoHealthBlock,
          renderValidation(report.validation, { repository: report.repository }),
          renderBench(bench),
          renderCrates(report),
          renderTests(report),
        ];
  root.replaceChildren(...sections.flat(Infinity));
  // When the page opens with a filter in the URL, jump to the table.
  if (parseFilters(location.hash).crate) {
    document.getElementById("tests")?.scrollIntoView();
  }
}

main();
