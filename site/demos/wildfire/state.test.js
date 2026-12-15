import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { copyForPreset } from "./copy.js";
import { hashFromState, stateFromHash } from "./state.js";

describe("wildfire demo state", () => {
  // stateFromHash falls back to the landscape preset with safe defaults for empty or unknown hashes
  it("defaults cleanly to landscape preset for empty or invalid hash", () => {
    const empty = stateFromHash("");
    assert.equal(empty.preset, "landscape");
    assert.equal(empty.windSpeed, 7.5);
    assert.equal(empty.windDir, 270);
    assert.equal(empty.moisture, 0.06);
    assert.equal(empty.fuel, 0);
    assert.equal(empty.t, 0);
    assert.equal(empty.play, true);
    assert.equal(empty.showWind, true);

    const bad = stateFromHash("#preset=volcano&windSpeed=nan&moisture=-5&windDir=-90");
    assert.equal(bad.preset, "landscape");
    assert.equal(bad.windSpeed, 7.5);
    assert.equal(bad.moisture, 0.01);
    assert.equal(bad.windDir, 270);
  });

  // stateFromHash parses every preset, clamps numeric inputs, and pauses when fixed time t is set
  it("parses and clamps all supported hash parameters", () => {
    const ellipse = stateFromHash("#preset=wind-ellipse&windSpeed=99&windDir=450&moisture=0.9&fuel=4&t=180&wind=0");
    assert.equal(ellipse.preset, "wind-ellipse");
    assert.equal(ellipse.windSpeed, 25);
    assert.equal(ellipse.windDir, 90);
    assert.equal(ellipse.moisture, 0.4);
    assert.equal(ellipse.fuel, 4);
    assert.equal(ellipse.t, 180);
    assert.equal(ellipse.play, false);
    assert.equal(ellipse.showWind, false);

    const playingWithT = stateFromHash("#preset=flat-grass&t=60&play=1");
    assert.equal(playingWithT.play, true);
  });

  // hashFromState round-trips non-default state fields cleanly back through stateFromHash
  it("round-trips serialized hash state cleanly", () => {
    const initial = {
      preset: "firebreak-breach",
      windSpeed: 12.5,
      windDir: 245,
      moisture: 0.075,
      fuel: 102,
      t: 220,
      play: false,
      showWind: false,
    };
    const hash = hashFromState(initial);
    const parsed = stateFromHash(hash);
    assert.deepEqual(parsed, initial);
  });

  // copyForPreset returns dedicated copy for every preset and falls back to landscape for unknown keys
  it("returns copy for known presets and falls back for unknown names", () => {
    for (const preset of [
      "landscape",
      "flat-grass",
      "wind-ellipse",
      "hillside",
      "firebreak-hold",
      "firebreak-breach",
    ]) {
      const c = copyForPreset(preset);
      assert.ok(c.title.length > 0);
      assert.ok(c.blurb.length > 0);
      assert.ok(c.caption.length > 0);
    }
    assert.equal(copyForPreset("missing").title, copyForPreset("landscape").title);
  });
});
