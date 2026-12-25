import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatReadouts, resolveExperimentName } from "./readouts.js";
import { formatLabReadouts } from "./lab.js";

describe("formatReadouts", () => {
  // Formats circuit-lab readout maps into labelled values with zero occurrences of [object Object].
  it("circuit_lab_readouts_are_formatted", () => {
    const sample = {
      "Current (A)": 0.02,
      "Vf (V)": 1.8004,
      "Peak Out (V)": 9.29,
      "Blown": false,
      "Tiny (A)": 0.000042,
      "Zero (V)": 0,
      "Issue": "",
    };
    const formatted = formatLabReadouts(sample);
    const badOccurrences = (formatted.match(/\[object Object\]/g) || []).length;
    assert.equal(badOccurrences, 0);
    assert.equal(formatted, formatReadouts(sample));
    assert.equal(
      formatted,
      [
        "Current (A): 0.020",
        "Vf (V): 1.800",
        "Peak Out (V): 9.290",
        "Blown: No",
        "Tiny (A): 4.20e-5",
        "Zero (V): 0.000",
      ].join("\n"),
    );
  });

  // Handles null, undefined, plain strings, primitives, booleans, and non-finite numbers cleanly.
  it("handles null strings booleans and non-finite numbers", () => {
    assert.equal(formatReadouts(null), "");
    assert.equal(formatReadouts(undefined), "");
    assert.equal(formatReadouts("already formatted"), "already formatted");
    assert.equal(formatReadouts(42), "42");
    assert.equal(formatReadouts({ Active: true, Overflow: Number.POSITIVE_INFINITY, Missing: null }), "Active: Yes\nOverflow: Infinity");
  });
});

describe("resolveExperimentName", () => {
  // Maps legacy rc_lowpass and rc_square aliases onto current experiment keys.
  it("maps legacy RC experiment aliases to current keys", () => {
    assert.equal(resolveExperimentName("rc_lowpass"), "rc");
    assert.equal(resolveExperimentName("rc_square"), "square_rc");
  });

  // Leaves canonical experiment keys and non-strings unchanged.
  it("preserves canonical keys and non-string values", () => {
    assert.equal(resolveExperimentName("led"), "led");
    assert.equal(resolveExperimentName("rlc"), "rlc");
    assert.equal(resolveExperimentName("ladder"), "ladder");
    assert.equal(resolveExperimentName(null), null);
  });
});
