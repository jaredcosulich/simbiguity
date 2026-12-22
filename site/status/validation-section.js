// "Checked against the real world": measured-vs-published validation rows
// spanning rendering ground truth (Cornell box, ColorChecker) and simulation
// engines (rivers, wildfire, quakes, glaciers, tides).

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { formatFixed } from "./realism-section.js";
import { renderSectionIntro } from "./section-intro.js";

function isValidationEntry(entry) {
  return (
    entry !== null &&
    typeof entry === "object" &&
    typeof entry.id === "string" &&
    typeof entry.crate === "string" &&
    Number.isFinite(entry.measured)
  );
}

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

/**
 * Derive the status pill class and label for one validation row.
 *
 * - Failed or out-of-tolerance required/target checks show red "Fail".
 * - Advisory observation checks show amber "Advisory" with their number rather
 *   than hiding or marking them as hard failures.
 * - Ignored tests show grey "Ignored".
 * - Passing checks show green "Pass" (required) or "Target" (target).
 */
export function pillForValidation(entry) {
  if (entry.status === "ignored") {
    return { statusClass: "ignored", text: "Ignored", failedRow: false };
  }
  const failed = entry.status === "failed" || entry.withinTolerance === false;
  if (entry.level === "advisory") {
    return { statusClass: "untested", text: "Advisory", failedRow: false };
  }
  if (failed) {
    return { statusClass: "failing", text: "Fail", failedRow: true };
  }
  if (entry.level === "target") {
    return { statusClass: "passing", text: "Target", failedRow: false };
  }
  return { statusClass: "passing", text: "Pass", failedRow: false };
}

function unitSuffix(unit) {
  return unit && unit !== "dimensionless" && unit !== "ratio" ? ` ${unit}` : "";
}

export function formatMeasured(entry) {
  if (!Number.isFinite(entry.measured)) return "—";
  if (entry.metric === "ratio") {
    return `×${formatFixed(entry.measured, 3)}`;
  }
  if (entry.metric === "rel_error") {
    return `${(entry.measured * 100).toFixed(1)}%`;
  }
  if (entry.metric === "deltaE") {
    return `${formatFixed(entry.measured, 2)} ΔE₀₀`;
  }
  const digits = Math.abs(entry.measured) < 0.1 ? 4 : 3;
  return `${formatFixed(entry.measured, digits)}${unitSuffix(entry.unit)}`;
}

export function formatPublished(entry) {
  if (Number.isFinite(entry.published)) {
    if (entry.metric === "ratio") return `×${formatFixed(entry.published, 2)}`;
    if (entry.metric === "deltaE") return `${formatFixed(entry.published, 2)} ΔE₀₀`;
    return `${formatFixed(entry.published, 2)}${unitSuffix(entry.unit)}`;
  }
  return entry.curve && entry.curve.length ? "curve" : "table";
}

export function formatError(entry) {
  const err = Number.isFinite(entry.error) ? entry.error : entry.measured;
  if (!Number.isFinite(err)) return "—";
  const tol = entry.tolerance;
  if (entry.metric === "ratio") {
    const band = Number.isFinite(tol)
      ? (tol >= 1 ? ` (${formatFixed(1 / tol, 2)}–${formatFixed(tol, 2)}×)` : ` (±${(tol * 100).toFixed(0)}%)`)
      : "";
    return `×${formatFixed(entry.measured, 2)}${band}`;
  }
  if (entry.metric === "rel_error") {
    const bound = Number.isFinite(tol) ? ` (≤ ${(tol * 100).toFixed(0)}%)` : "";
    return `${(err * 100).toFixed(1)}%${bound}`;
  }
  if (entry.metric === "deltaE") {
    const bound = Number.isFinite(tol) ? ` (≤ ${formatFixed(tol, 2)})` : "";
    return `${formatFixed(err, 2)}${bound}`;
  }
  const digits = Math.abs(err) < 0.1 ? 4 : 3;
  const bound = Number.isFinite(tol) ? ` (≤ ${formatFixed(tol, 2)})` : "";
  return `${formatFixed(err, digits)}${bound}`;
}

function datasetHref(dataset, repository) {
  if (!dataset) return null;
  if (repository) {
    return `${repository.replace(/\/$/, "")}/blob/main/${dataset}`;
  }
  return `../../${dataset}`;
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
    const key = entry.crate || "other";
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(entry);
  }

  const bodies = [];
  for (const [krate, list] of groups.entries()) {
    bodies.push(
      el(
        "tbody",
        { "data-crate": krate },
        el(
          "tr",
          { class: "validation-group" },
          el("th", { colspan: "6" }, krate),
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
  const table = renderValidationTable(validation, options);
  return [intro, table];
}
