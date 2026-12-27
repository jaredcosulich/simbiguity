// The engine status page: fetch report.json and render the build identity,
// capability cards with live demos, the crate table and every test.
// Each section is its own module; pure logic lives in report-view.js.

import { renderCapabilities } from "./capabilities-section.js";
import { renderCrates } from "./crates-section.js";
import { renderHeader } from "./header.js";
import { renderLoadError } from "./load-error.js";
import { loadReport } from "./load-report.js";
import { parseFilters, reportUrl } from "./report-view.js";
import {
  renderRealism,
  selectStatusSections,
  shouldFocusRealism,
} from "./realism-section.js";
import {
  loadScorecard,
  renderFlagshipScorecard,
  scorecardUrl,
  shouldFocusScorecard,
} from "./scorecard-section.js";
import {
  latencyUrl,
  loadInputLatency,
  renderInputLatency,
  shouldFocusLatency,
} from "./latency-section.js";
import { renderValidation, shouldFocusValidation } from "./validation-section.js";
import { renderTests } from "./tests-section.js";
import { loadBench, renderBench, shouldFocusBenchmarks } from "./bench-section.js";
import {
  demoHealthUrl,
  loadDemoHealth,
  renderDemoHealth,
  shouldFocusDemoHealth,
} from "./demo-health-section.js";
import {
  historyUrl,
  loadHistory,
  renderSpeedRealism,
  shouldFocusSpeedRealism,
} from "./speed-realism-section.js";
import {
  loadWasmTour,
  renderWasmTour,
  shouldFocusWasmTour,
  wasmTourUrl,
} from "./wasm-tour-section.js";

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
  const [bench, scorecard, perfHistory, inputLatency, demoHealth, wasmTour] = await Promise.all([
    loadBench("bench.json"),
    loadScorecard(scorecardUrl(location.search)),
    loadHistory(historyUrl(location.search)),
    loadInputLatency(latencyUrl(location.search)),
    loadDemoHealth(demoHealthUrl(location.search)),
    loadWasmTour(wasmTourUrl(location.search)),
  ]);
  const sections = selectStatusSections(
    {
      header: renderHeader(report),
      capabilities: renderCapabilities(report),
      scorecard: renderFlagshipScorecard(scorecard, {
        realism: report.realism,
        commit: report.commit,
      }),
      speedRealism: renderSpeedRealism(perfHistory),
      inputLatency: renderInputLatency(inputLatency),
      realism: renderRealism(report.realism),
      demoHealth: renderDemoHealth(demoHealth),
      validation: renderValidation(report.validation, { repository: report.repository }),
      bench: renderBench(bench),
      wasmTour: renderWasmTour(wasmTour),
      crates: renderCrates(report),
      tests: renderTests(report),
    },
    {
      focusBenchmarks: shouldFocusBenchmarks(location.search, location.hash),
      focusRealism: shouldFocusRealism(location.search, location.hash),
      focusDemoHealth: shouldFocusDemoHealth(location.search, location.hash),
      focusScorecard: shouldFocusScorecard(location.search, location.hash),
      focusSpeedRealism: shouldFocusSpeedRealism(location.search, location.hash),
      focusLatency: shouldFocusLatency(location.search, location.hash),
      focusValidation: shouldFocusValidation(location.search, location.hash),
      focusWasmTour: shouldFocusWasmTour(location.search, location.hash),
    },
  );
  root.replaceChildren(...sections.flat(Infinity));
  // When the page opens with a filter or section hash in the URL, jump to it.
  if (parseFilters(location.hash).crate) {
    document.getElementById("tests")?.scrollIntoView();
  } else if (location.hash === "#benchmarks") {
    document.getElementById("benchmarks")?.scrollIntoView();
  } else if (location.hash === "#wasm-tour") {
    document.getElementById("wasm-tour")?.scrollIntoView();
  } else if (location.hash === "#speed-realism") {
    document.getElementById("speed-realism")?.scrollIntoView();
  } else if (location.hash === "#capabilities") {
    document.getElementById("capabilities")?.scrollIntoView();
  }
}

main();
