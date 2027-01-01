// Tests for the box-drop page's readout text. Pure functions, so plain node.

import assert from "node:assert/strict";
import { test } from "node:test";

import { bridgesLabel, contactFrictionLabel, materialLabel, readoutText } from "./readouts.js";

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

// bridges_label_lists_physics_render_and_materials: the box-drop page loads
// all three bridges together and renders each reported ABI version in order.
test("bridges_label_lists_physics_render_and_materials", () => {
  const engines = {
    physics: { bridge: { abiVersion: 1 } },
    render: { bridge: { abiVersion: 1 } },
    materials: { bridge: { abiVersion: 1 } },
  };
  assert.equal(bridgesLabel(engines), "physics v1, render v1, materials v1");
});

// material_label_formats_name_density_and_roughness: shows rounded kg/m3
// density and two-decimal base roughness for a solid catalog material.
test("material_label_formats_name_density_and_roughness", () => {
  assert.equal(
    materialLabel({ name: "Oak", look: { roughness: 0.55 }, mechanics: { density: 700.4 } }),
    "Oak · 700 kg/m³ · rough 0.55",
  );
});

// material_label_omits_roughness_when_look_is_absent: fluids or lookless
// catalog entries still format their name and density without failing.
test("material_label_omits_roughness_when_look_is_absent", () => {
  assert.equal(
    materialLabel({ name: "Air", look: null, mechanics: { density: 1.225 } }),
    "Air · 1 kg/m³",
  );
});

// contact_friction_label_formats_static_and_kinetic_coefficients: displays
// the material pair with static and kinetic friction to two decimal places.
test("contact_friction_label_formats_static_and_kinetic_coefficients", () => {
  assert.equal(
    contactFrictionLabel({ name: "Oak" }, { name: "Concrete" }, { static: 0.61, kinetic: 0.46 }),
    "Oak on Concrete · μs 0.61 / μk 0.46",
  );
});

// contact_friction_label_shows_dash_when_friction_is_missing: pairs without
// dry contact friction show a dash instead of NaN or undefined.
test("contact_friction_label_shows_dash_when_friction_is_missing", () => {
  assert.equal(
    contactFrictionLabel({ name: "Oak" }, { name: "Air" }, { static: null, kinetic: null }),
    "Oak on Air · –",
  );
});
