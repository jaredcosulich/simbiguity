import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  formatDuration,
  frameStepSeconds,
  hashFromState,
  LIQUID_SLUGS,
  MAX_FRAME_DT_S,
  SCENE_INFO,
  SCENE_SLUGS,
  stateFromHash,
  warmUpSimulation,
} from "./state.js";

describe("stateFromHash", () => {
  // An empty hash opens the default cotton cloth scene with tea at 30x speed.
  it("reads an empty hash as the default cloth scene", () => {
    assert.deepEqual(stateFromHash(""), {
      scene: "cloth",
      liquid: "tea",
      t: 0,
      speed: 30,
      still: false,
    });
  });

  // Explicit scene, liquid, time and speed values are parsed and a positive time implies still.
  it("parses explicit scene liquid time and speed", () => {
    assert.deepEqual(stateFromHash("#scene=paper&liquid=coffee&t=90&speed=15"), {
      scene: "paper",
      liquid: "coffee",
      t: 90,
      speed: 15,
      still: true,
    });
  });

  // Unknown scene or liquid slugs and negative or NaN numbers fall back to scene defaults.
  it("falls back safely on unknown slugs and invalid numbers", () => {
    const s = stateFromHash("#scene=mud&liquid=lava&t=-5&speed=fast");
    assert.equal(s.scene, "cloth");
    assert.equal(s.liquid, SCENE_INFO.cloth.defaultLiquid);
    assert.equal(s.t, 0);
    assert.equal(s.speed, SCENE_INFO.cloth.defaultSpeed);
    assert.equal(s.still, false);
  });

  // Very large seed times are capped at two hours so a URL cannot freeze the browser.
  it("caps seed time at 7200 seconds", () => {
    const s = stateFromHash("#scene=plaster&t=999999");
    assert.equal(s.t, 7200);
    assert.equal(s.still, true);
  });

  // Setting still=1 freezes the simulation at t=0 without needing a positive warmup time.
  it("honours still flag when time is zero", () => {
    const s = stateFromHash("#scene=glass&still=1");
    assert.equal(s.scene, "glass");
    assert.equal(s.t, 0);
    assert.equal(s.still, true);
  });
});

describe("hashFromState", () => {
  // Round-tripping any valid scene with custom liquid and warmup time preserves state.
  it("round trips scene liquid and warmup time", () => {
    const hash = hashFromState({ scene: "paper", liquid: "coffee", t: 90, speed: 10, still: true });
    assert.equal(hash, "#scene=paper&liquid=coffee&t=90");
    assert.deepEqual(stateFromHash(hash), {
      scene: "paper",
      liquid: "coffee",
      t: 90,
      speed: 10,
      still: true,
    });
  });

  // Default liquid is omitted from the hash and still=1 is emitted only when t is zero.
  it("omits default liquid and emits still only at zero time", () => {
    assert.equal(
      hashFromState({ scene: "glass", liquid: "tea", t: 0, speed: 10, still: true }),
      "#scene=glass&still=1",
    );
    assert.equal(
      hashFromState({ scene: "cloth", liquid: "tea", t: 0, speed: 30, still: false }),
      "#scene=cloth",
    );
  });
});

describe("formatDuration", () => {
  // Invalid or negative durations display as zero seconds.
  it("formats negative or non finite values as 0 s", () => {
    assert.equal(formatDuration(-10), "0 s");
    assert.equal(formatDuration(Number.NaN), "0 s");
    assert.equal(formatDuration(Number.POSITIVE_INFINITY), "0 s");
  });

  // Sub-two-minute durations stay in seconds with one decimal place.
  it("formats short durations in seconds", () => {
    assert.equal(formatDuration(0), "0.0 s");
    assert.equal(formatDuration(90.25), "90.3 s");
  });

  // Multi-minute durations switch to minutes and multi-hour durations switch to hours.
  it("formats minutes and hours cleanly", () => {
    assert.equal(formatDuration(650), "10.8 min");
    assert.equal(formatDuration(7200), "2.00 h");
  });
});

describe("warmUpSimulation", () => {
  // Long warmup durations are split into 120-second chunks plus the remainder.
  it("steps in deterministic 120 second chunks", () => {
    const chunks = [];
    const sim = { advance: (dt) => chunks.push(dt) };
    warmUpSimulation(sim, 290);
    assert.deepEqual(chunks, [120, 120, 50]);
  });

  // Zero, negative or non-finite warmup times perform no simulation steps.
  it("skips non positive warmup durations", () => {
    const chunks = [];
    const sim = { advance: (dt) => chunks.push(dt) };
    warmUpSimulation(sim, 0);
    warmUpSimulation(sim, -30);
    warmUpSimulation(sim, Number.NaN);
    assert.deepEqual(chunks, []);
  });
});

describe("frameStepSeconds", () => {
  // Scales wall-clock frame delta by speed so simulated seconds per wall second stay constant.
  it("scales normal frame deltas by scene speed", () => {
    assert.ok(Math.abs(frameStepSeconds(1 / 60, 30) - 0.5) < 1e-12);
    assert.ok(Math.abs(frameStepSeconds(0.05, 10) - 0.5) < 1e-12);
  });

  // Clamps large frame gaps at MAX_FRAME_DT_S so backgrounded tabs do not jump ahead.
  it("clamps large frame deltas at MAX_FRAME_DT_S", () => {
    assert.equal(frameStepSeconds(5.0, 60), MAX_FRAME_DT_S * 60);
    assert.equal(frameStepSeconds(0.5, 10), MAX_FRAME_DT_S * 10);
  });

  // Non-positive or non-finite deltas or speeds return zero simulated time.
  it("returns zero for non positive or non finite inputs", () => {
    assert.equal(frameStepSeconds(0, 30), 0);
    assert.equal(frameStepSeconds(-0.02, 30), 0);
    assert.equal(frameStepSeconds(Number.NaN, 30), 0);
    assert.equal(frameStepSeconds(0.016, 0), 0);
    assert.equal(frameStepSeconds(0.016, -10), 0);
    assert.equal(frameStepSeconds(0.016, Number.POSITIVE_INFINITY), 0);
  });
});

describe("SCENE_INFO", () => {
  // Every scene slug has metadata with a valid default liquid and positive speed.
  it("defines complete metadata for every scene slug", () => {
    for (const slug of SCENE_SLUGS) {
      const info = SCENE_INFO[slug];
      assert.ok(info.title.length > 0);
      assert.ok(info.blurb.length > 0);
      assert.ok(info.caption.length > 0);
      assert.ok(LIQUID_SLUGS.includes(info.defaultLiquid));
      assert.ok(info.defaultSpeed > 0);
    }
  });
});
