// "Speed & realism by release": renders per-demo load, interaction p95, and
// realism FLIP sparklines across committed release history, highlighting
// regressions with a "Regressions only" filter toggle.

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { renderSectionIntro } from "./section-intro.js";
import {
  formatDelta,
  formatMetricValue,
  headersComparable,
  historyUrl,
  loadHistory,
  seriesByDemo,
  shouldFocusSpeedRealism,
} from "./perf-history.js";
import { sparkline } from "./sparkline.js";

export { historyUrl, loadHistory, shouldFocusSpeedRealism };

function releaseDisplayLabel(rel) {
  const id = rel.header?.release || rel.id;
  return id === "next" ? "now" : id;
}

function latestIndex(values) {
  for (let i = values.length - 1; i >= 0; i--) {
    if (typeof values[i] === "number" && Number.isFinite(values[i])) return i;
  }
  return -1;
}

function latestFlaggedIndex(flags) {
  for (let i = flags.length - 1; i >= 0; i--) {
    if (flags[i]) return i;
  }
  return -1;
}

function previousFiniteBefore(values, idx, gaps) {
  if (idx <= 0 || gaps[idx]) return null;
  for (let i = idx - 1; i >= 0; i--) {
    if (typeof values[i] === "number" && Number.isFinite(values[i])) return values[i];
    if (gaps[i]) return null;
  }
  return null;
}

function renderMetricCell(slug, axis, values, flags, gaps, unit) {
  const lastIdx = latestIndex(values);
  const latestVal = lastIdx >= 0 ? values[lastIdx] : null;
  const formatted = formatMetricValue(latestVal, unit);
  const flaggedIdx = latestFlaggedIndex(flags);

  if (lastIdx < 0) {
    return el(
      "td",
      { class: "spark-cell spark-missing", "data-axis": axis },
      el("span", { class: "spark-val" }, "—"),
    );
  }

  const svg = sparkline(values, flags, {
    width: 96,
    height: 20,
    gaps,
    ariaLabel: `${slug} ${axis} trend ending at ${formatted}`,
  });

  const parts = [
    el("span", { class: "spark-wrap" }, svg, el("span", { class: "spark-val" }, formatted)),
  ];

  if (flaggedIdx >= 0) {
    const prevVal = previousFiniteBefore(values, flaggedIdx, gaps);
    const curVal = values[flaggedIdx];
    const deltaText = formatDelta(prevVal, curVal, unit);
    if (deltaText) {
      parts.push(el("span", { class: "spark-delta" }, deltaText));
    }
  }

  return el(
    "td",
    {
      class: flaggedIdx >= 0 ? "spark-cell axis-regressed" : "spark-cell",
      "data-axis": axis,
    },
    parts,
  );
}

function renderDemoRow(entry, demoBase) {
  return el(
    "tr",
    {
      class: entry.regressed ? "regressed" : "",
      "data-demo": entry.slug,
    },
    el(
      "td",
      { class: "mono" },
      el("a", { href: `${demoBase}${entry.slug}/` }, entry.slug),
    ),
    renderMetricCell(entry.slug, "load", entry.load, entry.loadFlags, entry.adapterGaps, "load-ms"),
    renderMetricCell(entry.slug, "p95", entry.p95, entry.p95Flags, entry.adapterGaps, "ms"),
    renderMetricCell(entry.slug, "flip", entry.flip, entry.flipFlags, entry.adapterGaps, "flip"),
  );
}

function buildFootnote(releases) {
  const latest = releases[releases.length - 1].header;
  const backfilled = releases
    .filter((r) => r.header?.backfilled)
    .map(releaseDisplayLabel);

  const adapterChanges = [];
  for (let i = 1; i < releases.length; i++) {
    if (!headersComparable(releases[i - 1].header, releases[i].header)) {
      adapterChanges.push(
        `${releaseDisplayLabel(releases[i - 1])} (${releases[i - 1].header.adapter}) → ${releaseDisplayLabel(releases[i])} (${releases[i].header.adapter})`,
      );
    }
  }

  const parts = [
    `Adapter: ${latest.adapter} · Viewport: ${latest.viewport}`,
  ];
  if (latest.runs > 0) parts.push(`median of ${latest.runs} runs`);
  if (backfilled.length > 0) {
    parts.push(`Backfilled releases: ${backfilled.join(", ")}`);
  }
  if (adapterChanges.length > 0) {
    parts.push(
      `Adapter/viewport change (dashed gap marker, no cross-machine flags): ${adapterChanges.join("; ")}`,
    );
  }
  return el("p", { class: "speed-realism-footnote" }, parts.join(" · "));
}

/**
 * Renders the "Speed & realism by release" section from a loaded history
 * object `{ releases }`, returning an array of DOM nodes (or `[]` if empty).
 */
export function renderSpeedRealism(history, { demoBase = "../demos/" } = {}) {
  if (!history || !Array.isArray(history.releases) || history.releases.length === 0) {
    return [];
  }

  const releases = history.releases;
  const byDemo = seriesByDemo(releases);
  const demos = Object.values(byDemo);
  if (demos.length === 0) return [];

  const regressedCount = demos.filter((d) => d.regressed).length;
  const releaseChain = releases.map(releaseDisplayLabel).join(" → ");

  const intro = renderSectionIntro(
    "speed-realism",
    "Speed & realism by release",
    "Per-demo load time, interaction frame p95, and realism FLIP across releases. Red dots mark regressions past cross-build tolerance on the same GPU adapter and viewport; dashed vertical lines mark an adapter or viewport change.",
  );

  const checkbox = el("input", {
    type: "checkbox",
    id: "speed-realism-regressions-only",
  });
  const table = el(
    "table",
    { class: "speed-realism-table" },
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "Demo"),
        el("th", {}, "Load"),
        el("th", {}, "Interaction p95"),
        el("th", {}, "Realism FLIP"),
      ),
    ),
    el("tbody", {}, demos.map((d) => renderDemoRow(d, demoBase))),
  );

  checkbox.addEventListener("change", () => {
    table.classList.toggle("regressions-only", Boolean(checkbox.checked));
  });

  const pillStatus = regressedCount === 0 ? "passing" : "failing";
  const pillLabel =
    regressedCount === 0
      ? "0 regressions"
      : `${regressedCount} ${regressedCount === 1 ? "regression" : "regressions"}`;

  const bar = el(
    "div",
    { class: "speed-realism-bar" },
    el(
      "span",
      { class: "speed-realism-summary" },
      renderPill(pillStatus, pillLabel),
      " ",
      el("span", {}, `${releaseChain} · ${demos.length} demos`),
    ),
    el("label", { class: "speed-realism-toggle" }, checkbox, " Regressions only"),
  );

  const footnote = buildFootnote(releases);
  return [intro, bar, table, footnote];
}
