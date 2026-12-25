// "Checked against the real world": measured-vs-published validation rows
// spanning rendering ground truth (Cornell box, ColorChecker, EPFL measured
// gloss) and simulation engines (rivers, wildfire, quakes, glaciers, tides).

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { formatFixed } from "./realism-section.js";
import { renderSectionIntro } from "./section-intro.js";
import {
  datasetHref,
  formatError,
  formatMeasured,
  formatPublished,
  isValidationEntry,
  pillForValidation,
  provesTestHref,
  validationGroupKey,
} from "./validation-format.js";

export { formatError, formatMeasured, formatPublished, pillForValidation };

/**
 * Fetch and validate the `validation` array from a status `report.json` payload.
 * Resolves to `[]` on network, HTTP, JSON, or shape errors so the caller
 * degrades cleanly.
 */
export async function loadValidation(url = "report.json", fetchFn = fetch) {
  try {
    const res = await fetchFn(url, { cache: "no-store" });
    if (!res || !res.ok) return [];
    const report = await res.json();
    const list = report && Array.isArray(report.validation) ? report.validation : [];
    return list.filter(isValidationEntry);
  } catch {
    return [];
  }
}

function renderCurveDetails(entry) {
  const hasCurve = Array.isArray(entry.curve) && entry.curve.length > 0;
  if (!hasCurve && !entry.note) return null;
  const summaryText = hasCurve
    ? `Published vs simulated curve (${entry.curve.length} points)`
    : "Details";
  const children = [];
  if (entry.note) {
    children.push(el("p", { class: "validation-note" }, entry.note));
  }
  if (hasCurve) {
    children.push(
      el(
        "table",
        { class: "validation-curve" },
        el(
          "thead",
          {},
          el(
            "tr",
            {},
            el("th", { class: "num" }, "T"),
            el("th", { class: "num" }, "Published"),
            el("th", { class: "num" }, "Simulated"),
            el("th", { class: "num" }, "Rel. err"),
          ),
        ),
        el(
          "tbody",
          {},
          entry.curve.map((pt) => {
            const rel = pt.published !== 0
              ? `${(Math.abs(pt.simulated - pt.published) / Math.abs(pt.published) * 100).toFixed(1)}%`
              : "—";
            return el(
              "tr",
              {},
              el("td", { class: "num" }, formatFixed(pt.x, 2)),
              el("td", { class: "num" }, formatFixed(pt.published, 2)),
              el("td", { class: "num" }, formatFixed(pt.simulated, 2)),
              el("td", { class: "num" }, rel),
            );
          }),
        ),
      ),
    );
  }
  return el("details", { class: "validation-detail" }, el("summary", {}, summaryText), ...children);
}

function renderSource(entry) {
  const refs = Array.isArray(entry.references) ? entry.references : [];
  const primary = refs[0];
  const pubText = formatPublished(entry);
  if (!primary) return el("td", {}, pubText);
  const label = primary.year ? `${primary.title} (${primary.year})` : primary.title;
  const link = primary.url ? el("a", { href: primary.url }, label) : label;
  return el(
    "td",
    {},
    el("div", { class: "validation-pub" }, pubText),
    el("div", { class: "validation-ref" }, link),
  );
}

function renderValidationRow(entry, repository) {
  const pill = pillForValidation(entry);
  const href = datasetHref(entry.dataset, repository);
  const titleNode = href
    ? el("a", { href }, entry.title || entry.id)
    : (entry.title || entry.id);
  const kind = entry.kind === "fidelity" ? "fidelity" : "observation";
  const detail = renderCurveDetails(entry);
  const testHref = provesTestHref(entry);
  const testLink = testHref
    ? el(
        "div",
        { class: "validation-ref" },
        "Test: ",
        el("a", { href: testHref }, entry.proves),
      )
    : null;

  return el(
    "tr",
    {
      class: pill.failedRow ? "failed" : "",
      "data-validation": entry.id,
      "data-crate": entry.crate,
      "data-kind": kind,
      "data-level": entry.level || "target",
    },
    el(
      "td",
      {},
      el(
        "div",
        { class: "validation-title" },
        titleNode,
        " ",
        el("span", { class: `tag ${kind}` }, kind),
      ),
      entry.quantity ? el("div", { class: "validation-qty" }, entry.quantity) : null,
      testLink,
      detail,
    ),
    renderSource(entry),
    el("td", { class: "num" }, formatMeasured(entry)),
    el("td", { class: "num" }, formatError(entry)),
    el("td", {}, entry.level || "target"),
    el("td", {}, renderPill(pill.statusClass, pill.text)),
  );
}

export function renderValidationTable(entries, { repository = "" } = {}) {
  const groups = new Map();
  for (const entry of entries) {
    const key = validationGroupKey(entry);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(entry);
  }

  const bodies = [];
  for (const [groupLabel, list] of groups.entries()) {
    bodies.push(
      el(
        "tbody",
        { "data-crate": list[0]?.crate || groupLabel, "data-group": groupLabel },
        el(
          "tr",
          { class: "validation-group" },
          el("th", { colspan: "6" }, groupLabel),
        ),
        list.map((entry) => renderValidationRow(entry, repository)),
      ),
    );
  }

  return el(
    "table",
    { class: "validation-table" },
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "Measured"),
        el("th", {}, "Published (source & year)"),
        el("th", { class: "num" }, "Simbiguity"),
        el("th", { class: "num" }, "Error"),
        el("th", {}, "Level"),
        el("th", {}, "Status"),
      ),
    ),
    ...bodies,
  );
}

/** Reports whether the URL query/hash explicitly focuses the real-world validation section. */
export function shouldFocusValidation(search = "", hash = "") {
  const params = new URLSearchParams(String(search || ""));
  return params.get("view") === "validation" || hash === "#validation";
}

export function renderValidation(validation, options = {}) {
  if (!Array.isArray(validation) || !validation.length) return [];

  const intro = renderSectionIntro(
    "validation",
    "Checked against the real world",
    "Every check below compares simbiguity's deterministic output against published measurements or reference tables, with full provenance committed beside the crate.",
  );
  const compareNote = el(
    "p",
    { class: "count" },
    "Whole-scene camera comparisons live on ",
    el("a", { href: options.compareHref || "../compare/" }, "Photo versus render →"),
  );
  const table = renderValidationTable(validation, options);
  return [intro, compareNote, table];
}
