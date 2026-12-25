// Per-demo health table composing `renderDemoHealthRow`, ordered failing-first.

import { el } from "./dom.js";
import { renderDemoHealthRow } from "./demo-health-row.js";

const STATUS_RANK = Object.freeze({ fail: 0, advisory: 1, pass: 2 });

/** Renders the sorted per-demo health `<table>` for the engine status page. */
export function renderDemoHealthTable(demos) {
  const sortedDemos = [...(Array.isArray(demos) ? demos : [])].sort(
    (a, b) => (STATUS_RANK[a.status] ?? 2) - (STATUS_RANK[b.status] ?? 2),
  );

  return el(
    "table",
    { class: "demo-health-table" },
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "Demo & interaction"),
        el("th", {}, "Ready"),
        el("th", { class: "num" }, "Load"),
        el("th", { class: "num" }, "Interaction p95"),
        el("th", {}, "Picture"),
        el("th", {}, "Readouts"),
      ),
    ),
    el("tbody", {}, sortedDemos.map(renderDemoHealthRow)),
  );
}
