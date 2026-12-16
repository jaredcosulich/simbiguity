import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DOG_PRESETS,
  FLY_PRESETS,
  HORSE_PRESETS,
  HUMAN_PRESETS,
  PANELS,
  SPEED_BOUNDS,
  SPEED_TICKS,
  SWIM_PRESETS,
  defaultStateForPanel,
  formatHash,
  parseHash,
} from "./state.js";

describe("gaits URL hash state", () => {
  // Returns expected defaults for each valid panel and falls back to horse for unknown panels.
  it("builds valid default states for every panel", () => {
    assert.deepEqual(PANELS, ["horse", "human", "dog", "diagrams", "swim", "fly"]);
    assert.equal(defaultStateForPanel("horse").speed, HORSE_PRESETS.trot.speed);
    assert.equal(defaultStateForPanel("human").speed, HUMAN_PRESETS.run.speed);
    assert.equal(defaultStateForPanel("dog").terrain, DOG_PRESETS["bumpy-trot"].terrain);
    assert.equal(defaultStateForPanel("diagrams").panel, "diagrams");
    assert.equal(defaultStateForPanel("swim").primary, SWIM_PRESETS["trout-vs-eel"].primary);
    assert.equal(defaultStateForPanel("fly").species, FLY_PRESETS["pigeon-sequence"].species);
    assert.equal(defaultStateForPanel("unknown").panel, "horse");
  });

  // Parses panel presets, clamps out-of-range speeds and time, and ignores invalid fields.
  it("parses presets clamps speeds and ignores invalid values", () => {
    const s1 = parseHash("#panel=horse&preset=gallop");
    assert.equal(s1.panel, "horse");
    assert.equal(s1.speed, HORSE_PRESETS.gallop.speed);

    const s2 = parseHash("#panel=human&speed=99&t=500&gait=invalid&terrain=lava");
    assert.equal(s2.panel, "human");
    assert.equal(s2.speed, SPEED_BOUNDS.human[1]);
    assert.equal(s2.t, 30);
    assert.equal(s2.gait, "auto");
    assert.equal(s2.terrain, "flat");

    const s3 = parseHash("#panel=dog&preset=flat-trot&speed=-1&seed=12.7");
    assert.equal(s3.terrain, "flat");
    assert.equal(s3.speed, 0.0);
    assert.equal(s3.seed, 13);

    const s4 = parseHash("#panel=horse&gait=pace&t=2.5&slowmo=1&follow=0&cam=rear");
    assert.equal(s4.gait, "pace");
    assert.equal(s4.t, 2.5);
    assert.equal(s4.slowmo, true);
    assert.equal(s4.follow, false);
    assert.equal(s4.cam, "rear");

    const s5 = parseHash("#panel=horse&preset=slowmo-gallop");
    assert.equal(s5.slowmo, true);
    assert.equal(s5.cam, "low");
    assert.ok(SPEED_TICKS.horse.length === 3);
    assert.ok(SPEED_TICKS.human.length === 2);
  });

  // Round-trips state through formatHash and parseHash cleanly.
  it("formats and round-trips hash strings for panels", () => {
    const horseHash = formatHash({
      panel: "horse",
      speed: 3.8,
      terrain: "flat",
      gait: "pace",
      slowmo: true,
      follow: false,
      cam: "rear",
      t: 3.0,
    });
    assert.equal(
      horseHash,
      "#panel=horse&speed=3.80&gait=pace&slowmo=1&follow=0&cam=rear&t=3.00",
    );
    const parsed = parseHash(horseHash);
    assert.equal(parsed.panel, "horse");
    assert.equal(parsed.speed, 3.8);
    assert.equal(parsed.gait, "pace");
    assert.equal(parsed.slowmo, true);
    assert.equal(parsed.follow, false);
    assert.equal(parsed.cam, "rear");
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

  // Parses and formats swimming and flapping flight panel presets and clamped controls.
  it("parses and formats swim and fly panel hashes", () => {
    const swimParsed = parseHash("#panel=swim&preset=trout-sprint&freq=25&amp=0.5&freq2=-2&t=4.0");
    assert.equal(swimParsed.panel, "swim");
    assert.equal(swimParsed.primary, "trout");
    assert.equal(swimParsed.freq, 14.0);
    assert.equal(swimParsed.amp, 0.28);
    assert.equal(swimParsed.freq2, 0.0);
    assert.equal(swimParsed.t, 4.0);

    const swimHash = formatHash({ panel: "swim", preset: "eel-wave", freq: 3.2, t: 3.5 });
    assert.equal(swimHash, "#panel=swim&preset=eel-wave&freq=3.2&t=3.50");

    const flyParsed = parseHash(
      "#panel=fly&preset=hummingbird-hover&species=gull&flyMode=takeoff&throttle=9&speed=50",
    );
    assert.equal(flyParsed.panel, "fly");
    assert.equal(flyParsed.species, "gull");
    assert.equal(flyParsed.flyMode, "takeoff");
    assert.equal(flyParsed.throttle, 1.5);
    assert.equal(flyParsed.speed, 22.0);

    const flyHash = formatHash({
      panel: "fly",
      preset: "pigeon-sequence",
      species: "pigeon",
      flyMode: "sequence",
      speed: 13.5,
      t: 7.0,
    });
    assert.equal(
      flyHash,
      "#panel=fly&preset=pigeon-sequence&species=pigeon&flyMode=sequence&speed=13.5&t=7.00",
    );
  });
});
