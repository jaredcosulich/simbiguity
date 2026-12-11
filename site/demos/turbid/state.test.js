import assert from "node:assert/strict";
import { test } from "node:test";

import { PANELS, PRESETS, applyPreset, defaultState, parseHash, serializeHash } from "./state.js";

// defaultState initializes the turbid demo on the slab banana-25 preset
test("defaultState_starts_on_slab_banana_25", () => {
  const s = defaultState();
  assert.equal(s.panel, "slab");
  assert.equal(s.preset, "banana-25");
  assert.equal(s.rhoMm, 25);
  assert.deepEqual(PANELS, ["slab", "head", "hand"]);
});

// applyPreset switches panel and preset parameters while ignoring unknown preset keys
test("applyPreset_updates_panel_and_parameters_and_ignores_unknown", () => {
  const base = defaultState();
  const head = applyPreset(base, "burst");
  assert.equal(head.panel, "head");
  assert.equal(head.brainDeltaHbo2, 6.0);
  assert.equal(head.brainDeltaHbr, -3.0);

  const unchanged = applyPreset(base, "nonexistent");
  assert.deepEqual(unchanged, base);
  assert.ok(PRESETS.materials);
});

// parseHash decodes panel, preset, shortcut flags, and clamps numeric parameters
test("parseHash_supports_panel_presets_shortcuts_and_clamping", () => {
  const s1 = parseHash("#panel=slab&rho=999&mua=0.0001&musp=10");
  assert.equal(s1.panel, "slab");
  assert.equal(s1.rhoMm, 42);
  assert.equal(s1.muA, 0.002);
  assert.equal(s1.muSPrime, 3.0);

  const s2 = parseHash("#panel=head");
  assert.equal(s2.panel, "head");
  assert.equal(s2.preset, "burst");

  const s3 = parseHash("#view=materials");
  assert.equal(s3.panel, "hand");
  assert.equal(s3.preset, "materials");

  const s4 = parseHash("#burst=1");
  assert.equal(s4.panel, "head");
  assert.equal(s4.preset, "burst");

  const s5 = parseHash("#panel=hand&thick=16&oxy=0.65&mel=0.1");
  assert.equal(s5.panel, "hand");
  assert.equal(s5.thicknessMm, 16);
  assert.equal(s5.oxygenation, 0.65);
  assert.equal(s5.melanin, 0.1);
});

// serializeHash round-trips state through parseHash across all three panels
test("serializeHash_round_trips_for_all_three_panels", () => {
  const slab = applyPreset(defaultState(), "banana-35");
  const slabRT = parseHash(serializeHash(slab));
  assert.equal(slabRT.panel, "slab");
  assert.equal(slabRT.rhoMm, 35);

  const head = applyPreset(defaultState(), "scalp-noise");
  const headRT = parseHash(serializeHash(head));
  assert.equal(headRT.panel, "head");
  assert.equal(headRT.brainDeltaHbo2, 6.0);
  assert.equal(headRT.scalpDeltaHbt, 10.0);

  const hand = applyPreset(defaultState(), "thick-hand");
  const handRT = parseHash(serializeHash(hand));
  assert.equal(handRT.panel, "hand");
  assert.equal(handRT.thicknessMm, 16);
});
