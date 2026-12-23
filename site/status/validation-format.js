// Pure validation row predicates, status-pill mapping, metric formatters,
// link builders, and group-key classifiers for the status page's
// "Checked against the real world" section.

import { formatFixed } from "./realism-section.js";

/** Reports whether `entry` has the required validation row fields. */
export function isValidationEntry(entry) {
  return (
    entry !== null &&
    typeof entry === "object" &&
    typeof entry.id === "string" &&
    typeof entry.crate === "string" &&
    Number.isFinite(entry.measured)
  );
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

/** Formats a unit suffix, omitting dimensionless/ratio placeholders. */
export function unitSuffix(unit) {
  return unit && unit !== "dimensionless" && unit !== "ratio" ? ` ${unit}` : "";
}

/** Formats the measured value column for one validation row. */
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
  if (entry.metric === "log_rmse") {
    return `${formatFixed(entry.measured, 3)} log-RMSE`;
  }
  const digits = Math.abs(entry.measured) < 0.1 ? 4 : 3;
  return `${formatFixed(entry.measured, digits)}${unitSuffix(entry.unit)}`;
}

/** Formats the published target column for one validation row. */
export function formatPublished(entry) {
  if (Number.isFinite(entry.published)) {
    if (entry.metric === "ratio") return `×${formatFixed(entry.published, 2)}`;
    if (entry.metric === "deltaE") return `${formatFixed(entry.published, 2)} ΔE₀₀`;
    if (entry.metric === "log_rmse") return `${formatFixed(entry.published, 2)} log-RMSE`;
    return `${formatFixed(entry.published, 2)}${unitSuffix(entry.unit)}`;
  }
  return entry.curve && entry.curve.length ? "curve" : "table";
}

/** Formats the error and tolerance bound column for one validation row. */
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
  if (entry.metric === "log_rmse") {
    const bound = Number.isFinite(tol) ? ` (≤ ${formatFixed(tol, 2)})` : "";
    return `${formatFixed(err, 3)}${bound}`;
  }
  const digits = Math.abs(err) < 0.1 ? 4 : 3;
  const bound = Number.isFinite(tol) ? ` (≤ ${formatFixed(tol, 2)})` : "";
  return `${formatFixed(err, digits)}${bound}`;
}

/** Builds a link to the committed dataset file in the repository or local tree. */
export function datasetHref(dataset, repository) {
  if (!dataset) return null;
  if (repository) {
    return `${repository.replace(/\/$/, "")}/blob/main/${dataset}`;
  }
  return `../../${dataset}`;
}

/** Builds an in-page filter link to the `proves` test on the status page. */
export function provesTestHref(entry) {
  if (!entry || !entry.proves) return null;
  const params = new URLSearchParams();
  if (entry.crate) params.set("crate", entry.crate);
  params.set("q", entry.proves);
  return `#${params.toString()}`;
}

/** Returns the table group heading for one validation entry. */
export function validationGroupKey(entry) {
  if (entry && typeof entry.id === "string" && entry.id.startsWith("measured-brdf-")) {
    return "Measured gloss (EPFL RGL)";
  }
  return (entry && entry.crate) || "other";
}
