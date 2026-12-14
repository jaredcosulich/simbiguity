import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DOG_PRESETS,
  HORSE_PRESETS,
  HUMAN_PRESETS,
  PANELS,
  defaultStateForPanel,
  formatHash,
  parseHash,
} from "./state.js";

describe("gaits URL hash state", () => {
  // Returns expected defaults for each valid panel and falls back to horse for unknown panels.
  it("builds valid default states for every panel", () => {
    assert.deepEqual(PANELS, ["horse", "human", "dog", "diagrams"]);
    assert.equal(defaultStateForPanel("horse").speed, HORSE_PRESETS.trot.speed);
    assert.equal(defaultStateForPanel("human").speed, HUMAN_PRESETS.run.speed);
    assert.equal(defaultStateForPanel("dog").terrain, DOG_PRESETS["bumpy-trot"].terrain);
    assert.equal(defaultStateForPanel("diagrams").panel, "diagrams");
    assert.equal(defaultStateForPanel("unknown").panel, "horse");
  });

  // Parses panel presets, clamps out-of-range speeds and time, and ignores invalid fields.
  it("parses presets clamps speeds and ignores invalid values", () => {
    const s1 = parseHash("#panel=horse&preset=gallop");
    assert.equal(s1.panel, "horse");
    assert.equal(s1.speed, HORSE_PRESETS.gallop.speed);

    const s2 = parseHash("#panel=human&speed=99&t=500&gait=invalid&terrain=lava");
    assert.equal(s2.panel, "human");
    assert.equal(s2.speed, 7.0);
    assert.equal(s2.t, 30);
    assert.equal(s2.gait, "auto");
    assert.equal(s2.terrain, "flat");

    const s3 = parseHash("#panel=dog&preset=flat-trot&speed=0.1&seed=12.7");
    assert.equal(s3.terrain, "flat");
    assert.equal(s3.speed, 0.5);
    assert.equal(s3.seed, 13);

    const s4 = parseHash("#panel=horse&gait=pace&t=2.5");
    assert.equal(s4.gait, "pace");
    assert.equal(s4.t, 2.5);
  });

  // Round-trips state through formatHash and parseHash cleanly.
  it("formats and round-trips hash strings for panels", () => {
    const horseHash = formatHash({
      panel: "horse",
      speed: 3.8,
      terrain: "flat",
      gait: "pace",
      t: 3.0,
    });
    assert.equal(horseHash, "#panel=horse&speed=3.80&gait=pace&t=3.00");
    const parsed = parseHash(horseHash);
    assert.equal(parsed.panel, "horse");
    assert.equal(parsed.speed, 3.8);
    assert.equal(parsed.gait, "pace");
    assert.equal(parsed.t, 3.0);

    const dogHash = formatHash({
      panel: "dog",
      speed: 2.2,
      terrain: "bumpy",
      gait: "auto",
      t: null,
    });
    assert.equal(dogHash, "#panel=dog&speed=2.20&terrain=bumpy");

    const diagHash = formatHash({ panel: "diagrams", t: null });
    assert.equal(diagHash, "#panel=diagrams");
  });
});
