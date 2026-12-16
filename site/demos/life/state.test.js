import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DAISYWORLD_PRESETS,
  defaultSceneState,
  GARDEN_PRESETS,
  hashFromState,
  SCENE_META,
  SCENE_SLUGS,
  SPATIAL_PRESETS,
  stateFromHash,
} from "./state.js";

describe("defaultSceneState", () => {
  // Valid scene slugs produce their expected crossMode and balanced defaults.
  it("builds defaults for each known scene slug", () => {
    const cycles = defaultSceneState("cycles");
    assert.equal(cycles.scene, "cycles");
    assert.equal(cycles.prey, 6.0);
    assert.equal(cycles.predators, 1.8);
    assert.equal(cycles.crossMode, 0);

    const mendel = defaultSceneState("mendel");
    assert.equal(mendel.scene, "mendel");
    assert.equal(mendel.crossMode, 3);
    assert.equal(mendel.count, 20);

    const daisy = defaultSceneState("daisyworld");
    assert.equal(daisy.scene, "daisyworld");
    assert.equal(daisy.daisyPreset, "brightening");
    assert.equal(daisy.luminosity, DAISYWORLD_PRESETS.brightening.luminosity);
    assert.equal(daisy.lifeless, false);
    const spatial = defaultSceneState("spatial");
    assert.equal(spatial.scene, "spatial");
    assert.equal(spatial.spatialPreset, "invasion");
    assert.equal(spatial.diffusion, SPATIAL_PRESETS.invasion.diffusion);
    assert.equal(spatial.spatialTool, "rabbits");
  });

  // Unknown or missing scene names fall back safely to the cycles scene.
  it("falls back to cycles for unknown or empty scenes", () => {
    assert.equal(defaultSceneState("unknown").scene, "cycles");
    assert.equal(defaultSceneState("").scene, "cycles");
    assert.equal(defaultSceneState(null).scene, "cycles");
    assert.equal(SCENE_SLUGS.length, 6);
    assert.ok(SCENE_META.garden.title.includes("Predator Garden"));
    assert.ok(SCENE_META.daisyworld.title.includes("Daisyworld"));
    assert.ok(SCENE_META.spatial.title.includes("landscape"));
  });
});

describe("stateFromHash", () => {
  // Hash query parameters override defaults and apply named garden presets.
  it("parses garden presets and numeric overrides from hash", () => {
    const collapsed = stateFromHash("#scene=garden&preset=collapse");
    assert.equal(collapsed.scene, "garden");
    assert.equal(collapsed.preset, "collapse");
    assert.equal(collapsed.aphids, GARDEN_PRESETS.collapse.aphids);
    assert.equal(collapsed.ladybirds, GARDEN_PRESETS.collapse.ladybirds);
    assert.equal(collapsed.birds, GARDEN_PRESETS.collapse.birds);

    const custom = stateFromHash("#scene=cycles&prey=8.5&predators=2.25");
    assert.equal(custom.prey, 8.5);
    assert.equal(custom.predators, 2.25);
  });

  // Out-of-range and non-numeric hash values clamp to safe bounds or fall back.
  it("clamps out of range values and ignores invalid numbers", () => {
    const clamped = stateFromHash("#scene=mendel&n=999999&mode=99&pa=-5&pb=8&seed=0");
    assert.equal(clamped.count, 10000);
    assert.equal(clamped.crossMode, 3);
    assert.equal(clamped.parentA, 0);
    assert.equal(clamped.parentB, 4);
    assert.equal(clamped.seed, 1);

    const invalid = stateFromHash("#scene=garden&aphids=abc&preset=missing");
    assert.equal(invalid.preset, "balanced");
    assert.equal(invalid.aphids, GARDEN_PRESETS.balanced.aphids);
  });

  // Daisyworld presets, custom luminosity values, and lifeless flags parse and clamp properly.
  it("parses daisyworld presets luminosity bounds and lifeless flag", () => {
    const lifeless = stateFromHash("#scene=daisyworld&preset=lifeless");
    assert.equal(lifeless.scene, "daisyworld");
    assert.equal(lifeless.daisyPreset, "lifeless");
    assert.equal(lifeless.lifeless, true);
    assert.equal(lifeless.luminosity, 1.0);

    const collapse = stateFromHash("#scene=daisyworld&preset=collapse");
    assert.equal(collapse.daisyPreset, "collapse");
    assert.equal(collapse.luminosity, DAISYWORLD_PRESETS.collapse.luminosity);
    assert.equal(collapse.lifeless, false);

    const clamped = stateFromHash("#scene=daisyworld&lum=9.9&lifeless=1");
    assert.equal(clamped.luminosity, 2.0);
    assert.equal(clamped.lifeless, true);

    const low = stateFromHash("#scene=daisyworld&lum=0.1&lifeless=false");
    assert.equal(low.luminosity, 0.5);
    assert.equal(low.lifeless, false);
  });

  // Spatial presets, diffusion and advection bounds, stochastic toggle, and brush tool parse cleanly.
  it("parses spatial landscape presets sliders stochastic flag and brush tool", () => {
    const mig = stateFromHash("#scene=spatial&preset=migration&stochastic=1&tool=refuge");
    assert.equal(mig.scene, "spatial");
    assert.equal(mig.spatialPreset, "migration");
    assert.equal(mig.advection, SPATIAL_PRESETS.migration.advection);
    assert.equal(mig.stochastic, true);
    assert.equal(mig.spatialTool, "refuge");

    const clamped = stateFromHash("#scene=spatial&d=9.9&adv=-4&tool=invalid");
    assert.equal(clamped.diffusion, 0.6);
    assert.equal(clamped.advection, 0.0);
    assert.equal(clamped.spatialTool, SPATIAL_PRESETS.invasion.tool);
  });
});

describe("hashFromState", () => {
  // Serializing demo state emits compact hashes and omits default parameters.
  it("serializes scene preset count and mendel mode concisely", () => {
    assert.equal(hashFromState(defaultSceneState("cycles")), "#scene=cycles");
    assert.equal(hashFromState(defaultSceneState("garden")), "#scene=garden");
    assert.equal(hashFromState(defaultSceneState("daisyworld")), "#scene=daisyworld");
    assert.equal(
      hashFromState({ ...defaultSceneState("daisyworld"), daisyPreset: "collapse" }),
      "#scene=daisyworld&preset=collapse",
    );
    assert.equal(
      hashFromState({
        ...defaultSceneState("daisyworld"),
        daisyPreset: "custom",
        luminosity: 1.25,
        lifeless: true,
      }),
      "#scene=daisyworld&lum=1.25&lifeless=1",
    );
    assert.equal(
      hashFromState({ ...defaultSceneState("garden"), preset: "collapse" }),
      "#scene=garden&preset=collapse",
    );
    assert.equal(
      hashFromState({ ...defaultSceneState("vines"), count: 1000 }),
      "#scene=vines&n=1000",
    );
    assert.equal(
      hashFromState({ ...defaultSceneState("mendel"), crossMode: 2, count: 1000 }),
      "#scene=mendel&n=1000&mode=2",
    );
    assert.equal(hashFromState(defaultSceneState("spatial")), "#scene=spatial");
    assert.equal(
      hashFromState({
        ...defaultSceneState("spatial"),
        spatialPreset: "refuge",
        stochastic: true,
      }),
      "#scene=spatial&preset=refuge&stochastic=1",
    );
    assert.equal(hashFromState({ scene: "bogus" }), "#scene=cycles");
  });
});
