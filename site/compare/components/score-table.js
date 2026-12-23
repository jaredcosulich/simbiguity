// score-table.js — Scorecard table displaying exposure gap, colour difference,
// contrast/colourfulness diagnostics, and glance-level FLIP against floors.

import { el } from "../dom.js";
import { formatStops } from "../format.js";

/** Renders the metric scorecard table for a scored photo/render pair. */
export function renderScoreTable(score, evalResult) {
  const { floors, gapOver, deltaEOver, flipOver } = evalResult;
  const cast =
    Array.isArray(score?.castAb) && score.castAb.length === 2
      ? `a* ${score.castAb[0] >= 0 ? "+" : ""}${score.castAb[0].toFixed(1)}, b* ${score.castAb[1] >= 0 ? "+" : ""}${score.castAb[1].toFixed(1)}`
      : "—";
  const contrast = Number.isFinite(score?.contrastRatio)
    ? `${score.contrastRatio.toFixed(2)}×`
    : "—";
  const colourfulness = Number.isFinite(score?.colourfulnessRatio)
    ? `${score.colourfulnessRatio.toFixed(2)}×`
    : "—";
  const emd = Number.isFinite(score?.histEmd) ? `${score.histEmd.toFixed(2)} stops` : "—";

  const statusPill = (over) =>
    over
      ? el("span", { class: "pill amber" }, "Over floor")
      : el("span", { class: "pill passing" }, "Within floor");

  return el(
    "table",
    { class: "score-table" },
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "Metric"),
        el("th", { class: "num" }, "Measured"),
        el("th", { class: "num" }, "Advisory floor"),
        el("th", {}, "Status"),
      ),
    ),
    el(
      "tbody",
      {},
      el(
        "tr",
        { class: gapOver ? "over-row" : "" },
        el(
          "td",
          {},
          "Exposure gap",
          el("span", { class: "score-note" }, "Before matching, linear subject median"),
        ),
        el("td", { class: "num" }, formatStops(score?.exposureGapStops)),
        el("td", { class: "num" }, `≤ ${floors.gap.toFixed(1)} stops`),
        el("td", {}, statusPill(gapOver)),
      ),
      el(
        "tr",
        { class: deltaEOver ? "over-row" : "" },
        el(
          "td",
          {},
          "Colour difference (ΔE₀₀)",
          el("span", { class: "score-note" }, `After exposure match · cast ${cast}`),
        ),
        el(
          "td",
          { class: "num" },
          Number.isFinite(score?.deltaEMean) ? score.deltaEMean.toFixed(1) : "—",
        ),
        el("td", { class: "num" }, `≤ ${floors.deltaE.toFixed(0)}`),
        el("td", {}, statusPill(deltaEOver)),
      ),
      el(
        "tr",
        {},
        el(
          "td",
          {},
          "Contrast & colourfulness",
          el("span", { class: "score-note" }, `Log-lum EMD ${emd}`),
        ),
        el("td", { class: "num" }, `${contrast} / ${colourfulness}`),
        el("td", { class: "num" }, "report"),
        el("td", {}, el("span", { class: "score-note" }, "diagnostic")),
      ),
      el(
        "tr",
        { class: flipOver ? "over-row" : "" },
        el(
          "td",
          {},
          "FLIP (10 ppd glance)",
          el("span", { class: "score-note" }, "Rough: framing and moment differ"),
        ),
        el(
          "td",
          { class: "num" },
          Number.isFinite(score?.flipGlance) ? score.flipGlance.toFixed(2) : "—",
        ),
        el("td", { class: "num" }, `≤ ${floors.flip.toFixed(2)}`),
        el("td", {}, statusPill(flipOver)),
      ),
    ),
  );
}
