import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  POOL_SPAN,
  VALID_PRESETS,
  applyPresetState,
  clampNumber,
  createInitialState,
  lensApertureForRadius,
  parseHash,
  pointerToPoolCoords,
  serializeHash,
} from "./state.js";

describe("createInitialState", () => {
  // Verifies the caustics demo initializes to gentle ripples at 1.0 m depth and 75 deg sun
  test("initializes to gentle ripples defaults", () => {
    const s = createInitialState();
    assert.equal(s.preset, "ripples");
    assert.equal(s.depth, 1.0);
    assert.equal(s.sunAltDeg, 75);
    assert.equal(s.lensRadius, 0.25);
    assert.equal(s.playing, true);
    assert.deepEqual(VALID_PRESETS, ["still", "ripples", "drop", "lens"]);
  });
});

describe("clampNumber", () => {
  // Verifies clampNumber bounds finite values and falls back on NaN or Infinity
  test("clamps values to bounds and handles non-finite inputs", () => {
    assert.equal(clampNumber(0.1, 0.25, 2.5, 1.0), 0.25);
    assert.equal(clampNumber(9.0, 0.25, 2.5, 1.0), 2.5);
    assert.equal(clampNumber(1.2, 0.25, 2.5, 1.0), 1.2);
    assert.equal(clampNumber(Number.NaN, 0.25, 2.5, 1.0), 1.0);
    assert.equal(clampNumber(Number.POSITIVE_INFINITY, 0.25, 2.5, 1.0), 1.0);
  });
});

describe("parseHash", () => {
  // Verifies parseHash returns default values on empty or unknown preset hashes
  test("falls back to ripples defaults on empty or invalid hash", () => {
    const empty = parseHash("");
    assert.equal(empty.preset, "ripples");
    assert.equal(empty.depth, 1.0);
    assert.equal(empty.sun, 75);
    assert.equal(empty.radius, 0.25);
    assert.equal(empty.steps, null);
    assert.equal(empty.play, null);

    const invalid = parseHash("#preset=unknown&depth=abc&steps=-5");
    assert.equal(invalid.preset, "ripples");
    assert.equal(invalid.depth, 1.0);
    assert.equal(invalid.steps, null);
  });

  // Verifies parseHash clamps depth, sun altitude, lens radius, and decodes steps and play flags
  test("parses and clamps all supported hash query fields", () => {
    const lens = parseHash("#preset=lens&depth=0.05&radius=0.90&play=0");
    assert.equal(lens.preset, "lens");
    assert.equal(lens.depth, 0.25);
    assert.equal(lens.sun, 90);
    assert.equal(lens.radius, 0.45);
    assert.equal(lens.play, false);

    const drop = parseHash("#preset=drop&depth=3.5&sun=10&steps=34&play=1");
    assert.equal(drop.preset, "drop");
    assert.equal(drop.depth, 2.5);
    assert.equal(drop.sun, 20);
    assert.equal(drop.steps, 34);
    assert.equal(drop.play, true);

    const creek = parseHash("#basin=creek&dispersion=4.5&mode=orbit&pitch=0.01&dist=99&az=45");
    assert.equal(creek.basin, "creek");
    assert.equal(creek.dispersion, 3.0);
    assert.equal(creek.mode, "orbit");
    assert.equal(creek.pitch, 0.14);
    assert.equal(creek.dist, 7.5);
    assert.equal(creek.az, 45);
  });
});

describe("serializeHash", () => {
  // Verifies serializeHash round-trips ripples, creek basin, dispersion, and lens states through parseHash
  test("serializes state and includes radius, basin, and dispersion when non-default", () => {
    const ripplesHash = serializeHash({ preset: "ripples", depth: 1.25, sunAltDeg: 62, lensRadius: 0.25 });
    assert.equal(ripplesHash.includes("radius="), false);
    const parsedRipples = parseHash(ripplesHash);
    assert.equal(parsedRipples.preset, "ripples");
    assert.equal(parsedRipples.depth, 1.25);
    assert.equal(parsedRipples.sun, 62);

    const creekHash = serializeHash({
      basin: "creek",
      preset: "ripples",
      depth: 0.75,
      sunAltDeg: 28,
      dispersion: 2.2,
      lensRadius: 0.25,
    });
    assert.equal(creekHash.includes("basin=creek"), true);
    assert.equal(creekHash.includes("dispersion=2.2"), true);
    const parsedCreek = parseHash(creekHash);
    assert.equal(parsedCreek.basin, "creek");
    assert.equal(parsedCreek.dispersion, 2.2);

    const lensHash = serializeHash({ preset: "lens", depth: 1.0, sunAltDeg: 90, lensRadius: 0.30 });
    assert.equal(lensHash.includes("radius=0.30"), true);
    const parsedLens = parseHash(lensHash);
    assert.equal(parsedLens.preset, "lens");
    assert.equal(parsedLens.radius, 0.30);
  });

  // Verifies physical camera lens=<focal35mm>,<ev100> and cam= keys round-trip through parseHash and serializeHash
  test("lens_hash_round_trips", () => {
    const parsed = parseHash("#preset=lens&depth=1.00&sun=90&radius=0.25&lens=26,5.9&still=1");
    assert.deepEqual(parsed.lens, { focal35mm: 26, ev100: 5.9 });
    assert.equal(parsed.play, false);
    const serialized = serializeHash({
      preset: parsed.preset,
      depth: parsed.depth,
      sunAltDeg: parsed.sun,
      lensRadius: parsed.radius,
      lens: parsed.lens,
    });
    const roundTripped = parseHash(serialized);
    assert.equal(roundTripped.lens.focal35mm - parsed.lens.focal35mm, 0);
    assert.equal(roundTripped.lens.ev100 - parsed.lens.ev100, 0);
    assert.equal(serialized.includes("lens=26,5.9"), true);
    assert.equal(parseHash("#lens=0,14").lens, undefined);
  });
});

describe("lensApertureForRadius", () => {
  // Verifies lens aperture stays proportional to radius and never exceeds pool span fraction
  test("scales proportionally and caps at pool span limit", () => {
    assert.ok(Math.abs(lensApertureForRadius(0.25, POOL_SPAN) - 0.095) < 1e-12);
    assert.ok(Math.abs(lensApertureForRadius(5.0, 1.0) - 0.32) < 1e-12);
  });
});

describe("pointerToPoolCoords", () => {
  // Verifies pointer coordinates map into pool metres and clamp away from absorbing edges
  test("maps client coordinates into pool metres with 5 percent edge margins", () => {
    const rect = { left: 10, top: 20, width: 100, height: 200 };
    const mid = pointerToPoolCoords(60, 120, rect, 2.0);
    assert.ok(Math.abs(mid.x - 1.0) < 1e-12);
    assert.ok(Math.abs(mid.y - 1.0) < 1e-12);

    const clampedLow = pointerToPoolCoords(-50, -50, rect, 2.0);
    assert.ok(Math.abs(clampedLow.x - 0.1) < 1e-12);
    assert.ok(Math.abs(clampedLow.y - 0.1) < 1e-12);

    const fallback = pointerToPoolCoords(0, 0, { left: 0, top: 0, width: 0, height: 0 }, 2.0);
    assert.deepEqual(fallback, { x: 1.0, y: 1.0 });
  });
});

describe("applyPresetState", () => {
  // Verifies preset transitions set playing state correctly for static and dynamic presets
  test("updates preset and playing flag for static, dynamic, and fixed-step modes", () => {
    const base = createInitialState();
    assert.equal(applyPresetState(base, "still").playing, false);
    assert.equal(applyPresetState(base, "lens").playing, false);
    assert.equal(applyPresetState(base, "drop").playing, true);
    assert.equal(applyPresetState(base, "drop", { fixedSteps: 34 }).playing, false);
    assert.equal(applyPresetState(base, "drop", { fixedSteps: 34, explicitPlay: true }).playing, true);
    assert.deepEqual(applyPresetState(base, "unknown"), base);
  });
});
