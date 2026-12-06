// Tests for the box-drop page's readout text. Pure functions, so plain node.

import assert from "node:assert/strict";
import { test } from "node:test";

import { bridgesLabel, readoutText } from "./readouts.js";

// readout_counts_sixty_steps_in_one_second: at 1/60 s per step, one second of
// simulated time is 60 fixed steps — the hand-computed answer 1 ÷ (1/60).
test("readout_counts_sixty_steps_in_one_second", () => {
  assert.deepEqual(readoutText(1, 1 / 60), { time: "1.00 s", steps: "60" });
});

// readout_rounds_away_float_drift: adding 1/60 sixty times gives
// 0.9999999999999999 in floating point, not 1. The step count must still
// read 60, which is why it is rounded rather than truncated.
test("readout_rounds_away_float_drift", () => {
  let t = 0;
  for (let i = 0; i < 60; i++) t += 1 / 60;
  assert.notEqual(t, 1);
  assert.equal(readoutText(t, 1 / 60).steps, "60");
});

// readout_starts_at_zero: before the first step nothing has happened yet.
test("readout_starts_at_zero", () => {
  assert.deepEqual(readoutText(0, 1 / 60), { time: "0.00 s", steps: "0" });
});

// readout_shows_time_to_two_decimals: 2.5 s at 1/120 s per step is 300 steps,
// and the time card shows hundredths of a second.
test("readout_shows_time_to_two_decimals", () => {
  assert.deepEqual(readoutText(2.5, 1 / 120), { time: "2.50 s", steps: "300" });
});

// bridges_label_names_each_engine_and_version: the card lists every loaded
// bridge with the version its .wasm reported, in the order given.
test("bridges_label_names_each_engine_and_version", () => {
  const engines = { physics: { bridge: { abiVersion: 1 } }, render: { bridge: { abiVersion: 3 } } };
  assert.equal(bridgesLabel(engines), "physics v1, render v3");
});

// bridges_label_is_empty_without_engines: no bridges, no text.
test("bridges_label_is_empty_without_engines", () => {
  assert.equal(bridgesLabel({}), "");
});
