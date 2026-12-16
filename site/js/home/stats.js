// Pure stat extraction and DOM rendering for the live report summary strip.

import { el } from "../../status/dom.js";

/**
 * Extract headline landing-page numbers from `status/report.json`.
 * Returns `{ engines, tests, externalDependencies }` or `null` when the
 * report is missing or lacks both crate and test totals.
 */
export function summariseReport(report) {
  if (!report || typeof report !== "object") return null;

  const crates = Array.isArray(report.crates) ? report.crates : null;
  const totals = report.totals && typeof report.totals === "object" ? report.totals : null;

  const engines = crates && crates.length > 0
    ? crates.length
    : (totals && Number.isFinite(totals.crates) && totals.crates > 0 ? totals.crates : null);

  let tests = null;
  if (totals && Number.isFinite(totals.tests) && totals.tests > 0) {
    tests = totals.tests;
  } else if (totals && Number.isFinite(totals.passed) && totals.passed > 0) {
    tests = totals.passed;
  } else if (Array.isArray(report.tests) && report.tests.length > 0) {
    tests = report.tests.length;
  }

  if (engines === null && tests === null) return null;

  const externalDependencies = totals && Number.isFinite(totals.externalDependencies)
    ? totals.externalDependencies
    : 0;

  return { engines, tests, externalDependencies };
}

function formatNumber(n) {
  return typeof n === "number" ? n.toLocaleString("en-US") : "—";
}

/** Render the live stat strip DOM from a `summariseReport` object. */
export function renderStatStrip(summary) {
  if (!summary) return null;
  const items = [];
  if (summary.engines !== null) {
    items.push(
      el(
        "div",
        { class: "stat-item" },
        el("strong", { class: "stat-value" }, formatNumber(summary.engines)),
        el("span", { class: "stat-label" }, "focused Rust crates"),
      ),
    );
  }
  if (summary.tests !== null) {
    items.push(
      el(
        "div",
        { class: "stat-item" },
        el("strong", { class: "stat-value" }, formatNumber(summary.tests)),
        el("span", { class: "stat-label" }, "passing tests in the latest build"),
      ),
    );
  }
  items.push(
    el(
      "div",
      { class: "stat-item" },
      el(
        "strong",
        { class: summary.externalDependencies === 0 ? "stat-value accent" : "stat-value" },
        formatNumber(summary.externalDependencies),
      ),
      el("span", { class: "stat-label" }, "external dependencies in the engines"),
    ),
  );
  return el("div", { class: "stat-strip", role: "list" }, items);
}
