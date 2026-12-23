// "Realism": per-demo FLIP perceptual error against the path-traced reference
// and plausibility metrics, with side-by-side Live / Reference / FLIP heat-map
// views shared by the status page and landing page.

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { renderSectionIntro } from "./section-intro.js";

function isRealismEntry(entry) {
  return (
    entry !== null &&
    typeof entry === "object" &&
    typeof entry.slug === "string" &&
    Number.isFinite(entry.flip)
  );
}

/**
 * Fetch and validate the `realism` array from a status `report.json` payload.
 * Resolves to `[]` on network, HTTP, JSON, or shape errors so the caller
 * degrades cleanly.
 */
export async function loadRealism(url = "report.json", fetchFn = fetch) {
  try {
    const res = await fetchFn(url, { cache: "no-store" });
    if (!res || !res.ok) return [];
    const report = await res.json();
    const list = report && Array.isArray(report.realism) ? report.realism : [];
    return list.filter(isRealismEntry);
  } catch {
    return [];
  }
}

export function formatPercent(v) {
  return Number.isFinite(v) ? `${(v * 100).toFixed(1)}%` : "—";
}

export function formatFixed(v, digits = 3) {
  return Number.isFinite(v) ? v.toFixed(digits) : "—";
}

export function formatFlip(entry) {
  const score = formatFixed(entry.flip, 3);
  return Number.isFinite(entry.floorFlip)
    ? `${score} (≤ ${entry.floorFlip.toFixed(2)})`
    : score;
}

export function formatDetailEnergy(entry) {
  if (!Number.isFinite(entry.detailEnergy)) return "—";
  const score = entry.detailEnergy.toFixed(3);
  return Number.isFinite(entry.floorDetailEnergy)
    ? `${score} (≤ ${entry.floorDetailEnergy.toFixed(2)})`
    : score;
}

export function formatTemporalStability(entry) {
  if (!Number.isFinite(entry.temporalStability)) return "—";
  const score = entry.temporalStability.toFixed(4);
  return Number.isFinite(entry.floorTemporalStability)
    ? `${score} (≤ ${entry.floorTemporalStability.toFixed(3)})`
    : score;
}

export function formatCgFlags(entry) {
  const flags = Array.isArray(entry.cgFlags) ? entry.cgFlags : [];
  return flags.length ? flags.join(", ") : "clean";
}

function hasExtendedMetrics(realism) {
  return realism.some(
    (e) =>
      Number.isFinite(e.detailEnergy) ||
      Number.isFinite(e.temporalStability) ||
      Array.isArray(e.cgFlags),
  );
}

function renderRealismRow(entry, demoBase, showExtended) {
  const statusClass = entry.passed ? "passing" : "failing";
  const statusText = entry.passed ? "Pass" : "Fail";
  const luma = `${formatFixed(entry.luminanceMedian, 2)}${entry.luminanceInRange ? "" : " !"}`;
  const cells = [
    el(
      "td",
      {},
      el("a", { href: `${demoBase}${entry.slug}/` }, entry.title || entry.slug),
    ),
    el("td", { class: "num" }, formatFlip(entry)),
  ];
  if (showExtended) {
    cells.push(
      el("td", { class: "num" }, formatDetailEnergy(entry)),
      el("td", { class: "num" }, formatTemporalStability(entry)),
      el("td", {}, formatCgFlags(entry)),
    );
  }
  cells.push(
    el("td", { class: "num" }, formatPercent(entry.clipped)),
    el("td", { class: "num" }, formatPercent(entry.crushed)),
    el("td", { class: "num" }, formatPercent(entry.untextured)),
    el("td", { class: "num" }, String(entry.lightsWithoutShadow ?? 0)),
    el("td", { class: "num" }, String(entry.floatingObjects ?? 0)),
    el("td", { class: "num" }, luma),
    el("td", {}, renderPill(statusClass, statusText)),
  );
  return el(
    "tr",
    { class: entry.passed ? "" : "failed", "data-demo": entry.slug },
    cells,
  );
}

export function renderRealismTable(realism, { demoBase = "../demos/" } = {}) {
  const showExtended = hasExtendedMetrics(realism);
  const headers = [
    el("th", {}, "Demo"),
    el("th", { class: "num" }, "FLIP"),
  ];
  if (showExtended) {
    headers.push(
      el("th", { class: "num" }, "Detail"),
      el("th", { class: "num" }, "Stability"),
      el("th", {}, "CG checks"),
    );
  }
  headers.push(
    el("th", { class: "num" }, "Clipped"),
    el("th", { class: "num" }, "Crushed"),
    el("th", { class: "num" }, "Untextured"),
    el("th", { class: "num" }, "Unshadowed"),
    el("th", { class: "num" }, "Floating"),
    el("th", { class: "num" }, "Luma med"),
    el("th", {}, "Floor"),
  );
  return el(
    "table",
    { class: "realism-table" },
    el("thead", {}, el("tr", {}, headers)),
    el("tbody", {}, realism.map((entry) => renderRealismRow(entry, demoBase, showExtended))),
  );
}

function renderComparison(entry, openByDefault, imageBase) {
  if (!entry.liveImage || !entry.referenceImage || !entry.heatmapImage) {
    return null;
  }
  const attrs = { class: "realism-detail", "data-demo": entry.slug };
  if (openByDefault) attrs.open = "";
  const title = entry.title || entry.slug;
  const detailSuffix = Number.isFinite(entry.detailEnergy)
    ? `, detail ${formatFixed(entry.detailEnergy, 3)}`
    : "";
  const resSuffix =
    Number.isFinite(entry.referenceWidth) && Number.isFinite(entry.referenceHeight)
      ? ` @ ${entry.referenceWidth}×${entry.referenceHeight}`
      : "";
  return el(
    "details",
    attrs,
    el(
      "summary",
      {},
      `${title} — FLIP ${formatFixed(entry.flip, 3)}${detailSuffix}${resSuffix} (live vs path-traced reference & heat map)`,
    ),
    el(
      "div",
      { class: "realism-compare" },
      el(
        "figure",
        {},
        el("img", { src: `${imageBase}${entry.liveImage}`, alt: `${title} live render` }),
        el("figcaption", {}, "Live renderer"),
      ),
      el(
        "figure",
        {},
        el("img", { src: `${imageBase}${entry.referenceImage}`, alt: `${title} path-traced reference` }),
        el("figcaption", {}, "Path-traced reference"),
      ),
      el(
        "figure",
        {},
        el("img", { src: `${imageBase}${entry.heatmapImage}`, alt: `${title} FLIP heat map` }),
        el("figcaption", {}, "FLIP heat map (brighter = larger error)"),
      ),
    ),
  );
}

export function renderRealismComparisons(realism, { imageBase = "" } = {}) {
  const comparisons = realism
    .map((entry, idx) =>
      renderComparison(
        entry,
        entry.slug === "house" || entry.slug === "forest" || idx === 0,
        imageBase,
      ),
    )
    .filter(Boolean);
  if (!comparisons.length) return null;
  return el("div", { class: "realism-comparisons" }, comparisons);
}

/** Reports whether the URL query/hash explicitly focuses the Realism Board section. */
export function shouldFocusRealism(search = "", hash = "") {
  const params = new URLSearchParams(String(search || ""));
  return params.get("view") === "realism" || hash === "#realism";
}

export function summarizeRealismBoard(realism) {
  const total = realism.length;
  const passing = realism.filter((e) => e.passed).length;
  const failing = total - passing;
  const worstFlip = realism.reduce(
    (max, e) => (Number.isFinite(e.flip) && e.flip > max ? e.flip : max),
    0,
  );
  return { total, passing, failing, worstFlip };
}

export function renderRealismSummary(realism) {
  const { total, passing, failing, worstFlip } = summarizeRealismBoard(realism);
  const pillStatus = failing === 0 ? "passing" : "failing";
  const pillLabel =
    failing === 0 ? `${passing} / ${total} floors passing` : `${failing} of ${total} floors failing`;
  return el(
    "p",
    { class: "realism-summary count" },
    renderPill(pillStatus, pillLabel),
    ` · ${total} 3D demos scored · worst FLIP ${formatFixed(worstFlip, 3)}`,
  );
}

/** Orders rendered status-page section blocks according to URL focus mode. */
export function selectStatusSections(
  {
    header,
    capabilities,
    scorecard,
    inputLatency,
    realism,
    demoHealth,
    validation,
    bench,
    wasmTour,
    crates,
    tests,
  },
  {
    focusBenchmarks = false,
    focusValidation = false,
    focusRealism = false,
    focusDemoHealth = false,
    focusScorecard = false,
    focusLatency = false,
    focusWasmTour = false,
  } = {},
) {
  const ordered = focusWasmTour
    ? [
        header,
        wasmTour,
        bench,
        scorecard,
        inputLatency,
        realism,
        demoHealth,
        capabilities,
        validation,
        crates,
        tests,
      ]
    : focusBenchmarks
      ? [
          header,
          bench,
          wasmTour,
          scorecard,
          inputLatency,
          realism,
          demoHealth,
          capabilities,
          validation,
          crates,
          tests,
        ]
      : focusValidation
        ? [
            header,
            validation,
            realism,
            scorecard,
            inputLatency,
            demoHealth,
            capabilities,
            bench,
            wasmTour,
            crates,
            tests,
          ]
        : focusRealism
          ? [
              header,
              realism,
              scorecard,
              inputLatency,
              demoHealth,
              capabilities,
              validation,
              bench,
              wasmTour,
              crates,
              tests,
            ]
          : focusDemoHealth
            ? [
                header,
                demoHealth,
                scorecard,
                inputLatency,
                realism,
                capabilities,
                validation,
                bench,
                wasmTour,
                crates,
                tests,
              ]
            : focusLatency
              ? [
                  header,
                  inputLatency,
                  scorecard,
                  realism,
                  demoHealth,
                  capabilities,
                  validation,
                  bench,
                  wasmTour,
                  crates,
                  tests,
                ]
              : focusScorecard
                ? [
                    header,
                    scorecard,
                    inputLatency,
                    realism,
                    demoHealth,
                    capabilities,
                    validation,
                    bench,
                    wasmTour,
                    crates,
                    tests,
                  ]
                : [
                    header,
                    capabilities,
                    scorecard,
                    inputLatency,
                    realism,
                    demoHealth,
                    validation,
                    bench,
                    wasmTour,
                    crates,
                    tests,
                  ];
  return ordered.filter((section) => section !== undefined);
}

export function renderRealism(realism, options = {}) {
  if (!Array.isArray(realism) || !realism.length) return [];

  const intro = renderSectionIntro(
    "realism",
    "Realism",
    "Every 3D demo derived from demo.toml scored against the path-traced reference using FLIP (Andersson et al. 2020), high-frequency detail energy, temporal stability, and automated CG plausibility checks.",
  );
  const summary = renderRealismSummary(realism);
  const table = renderRealismTable(realism, options);
  const comparisons = renderRealismComparisons(realism, options);

  return comparisons ? [intro, summary, table, comparisons] : [intro, summary, table];
}
