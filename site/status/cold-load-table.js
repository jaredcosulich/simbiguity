// Cold-load "Time to first picture" comparison table component for the status page.

import { el } from "./dom.js";

/** Returns `true` when `entry` is a cold-load time-to-first-picture row. */
export function isColdLoadEntry(entry) {
  if (entry === null || typeof entry !== "object") return false;
  return (
    entry.kind === "cold-load"
    && typeof entry.name === "string"
    && Number.isFinite(entry.beforeMs)
    && Number.isFinite(entry.afterMs)
  );
}

/** Formats a millisecond value to two decimals, or an em-dash when absent. */
function formatColdMs(value) {
  return typeof value === "number" && Number.isFinite(value) ? value.toFixed(2) : "—";
}

/** Formats the percentage change from `beforeMs` to `afterMs` (negative = faster). */
export function formatColdLoadDeltaPct(beforeMs, afterMs) {
  if (!Number.isFinite(beforeMs) || !Number.isFinite(afterMs) || beforeMs <= 0) return "—";
  const pct = ((beforeMs - afterMs) / beforeMs) * 100;
  return `${pct >= 0 ? "−" : "+"}${Math.abs(pct).toFixed(1)}%`;
}

/** Renders the cold-load "Time to first picture" before/after comparison table. */
export function renderColdLoadTable(coldLoad, withSpacing = false) {
  const latency = coldLoad.find((r) => Number.isFinite(r.latencyMs))?.latencyMs ?? 40;
  const attrs = withSpacing
    ? { class: "bench bench-load", style: "margin-top: 1rem" }
    : { class: "bench bench-load" };
  return [
    el(
      "p",
      { class: "section-lede" },
      `Time to first picture on cold load (${latency} ms latency, cache disabled): before vs after parallel startup.`,
    ),
    el(
      "table",
      attrs,
      el(
        "thead",
        {},
        el(
          "tr",
          {},
          el("th", {}, "Time to first picture"),
          el("th", { class: "num" }, "Before (ms)"),
          el("th", { class: "num" }, "After (ms)"),
          el("th", { class: "num" }, "Saved (ms)"),
          el("th", { class: "num" }, "Reduction"),
        ),
      ),
      el(
        "tbody",
        {},
        coldLoad.map((row) =>
          el(
            "tr",
            {},
            el("td", {}, row.name),
            el("td", { class: "num" }, formatColdMs(row.beforeMs)),
            el("td", { class: "num" }, formatColdMs(row.afterMs)),
            el("td", { class: "num" }, formatColdMs(row.beforeMs - row.afterMs)),
            el("td", { class: "num" }, formatColdLoadDeltaPct(row.beforeMs, row.afterMs)),
          ),
        ),
      ),
    ),
  ];
}
