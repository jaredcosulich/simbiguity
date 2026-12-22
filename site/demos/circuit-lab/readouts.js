// Pure readout formatting and experiment alias helpers for Circuit Lab.

const EXPERIMENT_ALIASES = Object.freeze({
  rc_lowpass: "rc",
  rc_square: "square_rc",
});

/** Maps legacy URL hash experiment aliases to current `EXPERIMENTS` keys. */
export function resolveExperimentName(name) {
  if (typeof name !== "string") return name;
  return EXPERIMENT_ALIASES[name] || name;
}

/**
 * Formats a readout map (or string) into human-readable labelled lines.
 * Numbers are rounded cleanly; booleans render as Yes/No; empty strings are omitted.
 */
export function formatReadouts(readouts) {
  if (readouts == null) return "";
  if (typeof readouts === "string") return readouts;
  if (typeof readouts !== "object") return String(readouts);
  const lines = [];
  for (const [label, value] of Object.entries(readouts)) {
    if (value === null || value === undefined || value === "") continue;
    let formatted;
    if (typeof value === "number") {
      if (!Number.isFinite(value)) formatted = String(value);
      else if (value === 0) formatted = "0.000";
      else if (Math.abs(value) < 0.001) formatted = value.toExponential(2);
      else formatted = value.toFixed(3);
    } else if (typeof value === "boolean") {
      formatted = value ? "Yes" : "No";
    } else {
      formatted = String(value);
    }
    lines.push(`${label}: ${formatted}`);
  }
  return lines.join("\n");
}
