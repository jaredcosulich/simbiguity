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

function renderRealismRow(entry, demoBase) {
  const statusClass = entry.passed ? "passing" : "failing";
  const statusText = entry.passed ? "Pass" : "Fail";
  const luma = `${formatFixed(entry.luminanceMedian, 2)}${entry.luminanceInRange ? "" : " !"}`;
  return el(
    "tr",
    { class: entry.passed ? "" : "failed", "data-demo": entry.slug },
    el(
      "td",
      {},
      el("a", { href: `${demoBase}${entry.slug}/` }, entry.title || entry.slug),
    ),
    el("td", { class: "num" }, formatFlip(entry)),
    el("td", { class: "num" }, formatPercent(entry.clipped)),
    el("td", { class: "num" }, formatPercent(entry.crushed)),
    el("td", { class: "num" }, formatPercent(entry.untextured)),
    el("td", { class: "num" }, String(entry.lightsWithoutShadow ?? 0)),
    el("td", { class: "num" }, String(entry.floatingObjects ?? 0)),
    el("td", { class: "num" }, luma),
    el("td", {}, renderPill(statusClass, statusText)),
  );
}

export function renderRealismTable(realism, { demoBase = "../demos/" } = {}) {
  return el(
    "table",
    { class: "realism-table" },
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "Demo"),
        el("th", { class: "num" }, "FLIP"),
        el("th", { class: "num" }, "Clipped"),
        el("th", { class: "num" }, "Crushed"),
        el("th", { class: "num" }, "Untextured"),
        el("th", { class: "num" }, "Unshadowed"),
        el("th", { class: "num" }, "Floating"),
        el("th", { class: "num" }, "Luma med"),
        el("th", {}, "Floor"),
      ),
    ),
    el("tbody", {}, realism.map((entry) => renderRealismRow(entry, demoBase))),
  );
}

function renderComparison(entry, openByDefault, imageBase) {
  if (!entry.liveImage || !entry.referenceImage || !entry.heatmapImage) {
    return null;
  }
  const attrs = { class: "realism-detail", "data-demo": entry.slug };
  if (openByDefault) attrs.open = "";
  const title = entry.title || entry.slug;
  return el(
    "details",
    attrs,
    el(
      "summary",
      {},
      `${title} — FLIP ${formatFixed(entry.flip, 3)} (live vs path-traced reference & heat map)`,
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
    .map((entry, idx) => renderComparison(entry, entry.slug === "house" || idx === 0, imageBase))
    .filter(Boolean);
  if (!comparisons.length) return null;
  return el("div", { class: "realism-comparisons" }, comparisons);
}

export function renderRealism(realism, options = {}) {
  if (!Array.isArray(realism) || !realism.length) return [];

  const intro = renderSectionIntro(
    "realism",
    "Realism",
    "Every 3D demo compared against the native path-traced reference using FLIP (Andersson et al. 2020), plus automated plausibility checks.",
  );
  const table = renderRealismTable(realism, options);
  const comparisons = renderRealismComparisons(realism, options);

  return comparisons ? [intro, table, comparisons] : [intro, table];
}
