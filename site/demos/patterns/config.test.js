import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  COAT_PRESETS,
  GS_LANDMARKS,
  MAP_BOUNDS,
  PALETTES,
  TABS,
  mapPointToGrayScott,
  normalizeField,
  parseHash,
  resolveSceneConfig,
  samplePalette,
} from "./config.js";

describe("parseHash", () => {
  // Parses an empty hash into the default leopard tab with playing enabled.
  it("returns leopard defaults for an empty hash", () => {
    const out = parseHash("");
    assert.equal(out.tab, "leopard");
    assert.equal(out.coat, null);
    assert.equal(out.seed, 42);
    assert.equal(out.play, true);
    assert.equal(out.growth, 0);
  });

  // Parses tab, numeric overrides, and play=0 flag from a scenario hash.
  it("parses tab and numeric query parameters", () => {
    const out = parseHash("#preset=tail&d=18.5&growth=0.01&steps=200&seed=99&play=0");
    assert.equal(out.tab, "tail");
    assert.equal(out.coat, null);
    assert.equal(out.ratio, 18.5);
    assert.equal(out.growth, 0.01);
    assert.equal(out.steps, 200);
    assert.equal(out.seed, 99);
    assert.equal(out.play, false);
  });

  // Resolves a coat-only preset name into the leopard tab with coat populated.
  it("maps coat-only preset hashes onto the coat field", () => {
    const out = parseHash("#preset=zebra&f=0.042&k=0.060");
    assert.equal(out.tab, "leopard");
    assert.equal(out.coat, "zebra");
    assert.equal(out.feed, 0.042);
    assert.equal(out.kill, 0.06);
  });

  // Falls back to default leopard tab when given an unknown preset slug.
  it("falls back to leopard for unknown preset keys", () => {
    const out = parseHash("#preset=unknown-animal");
    assert.equal(out.tab, "leopard");
    assert.equal(out.coat, null);
  });
});

describe("samplePalette", () => {
  // Clamps out-of-range inputs to the first and last palette stops.
  it("clamps below zero and above one to palette endpoints", () => {
    assert.deepEqual(samplePalette("leopard", -0.5), PALETTES.leopard[0]);
    assert.deepEqual(samplePalette("leopard", 1.5), PALETTES.leopard[PALETTES.leopard.length - 1]);
  });

  // Interpolates smoothly between adjacent color stops at fractional positions.
  it("interpolates RGB channels between adjacent stops", () => {
    const mid = samplePalette("zebra", 1 / 6);
    const a = PALETTES.zebra[0];
    const b = PALETTES.zebra[1];
    assert.deepEqual(mid, [
      Math.round((a[0] + b[0]) / 2),
      Math.round((a[1] + b[1]) / 2),
      Math.round((a[2] + b[2]) / 2),
    ]);
  });

  // Falls back to the leopard palette when asked for an unknown palette name.
  it("falls back to leopard for unknown palette names", () => {
    assert.deepEqual(samplePalette("nonexistent", 0), PALETTES.leopard[0]);
  });
});

describe("normalizeField", () => {
  // Flags low-contrast fields as flat so microscopic noise is not stretched into fake spots.
  it("treats sub-threshold contrast fields as flat", () => {
    const uniform = new Float64Array([1.0, 1.0 + 1e-6, 1.0 - 1e-6]);
    const schnak = normalizeField(uniform, false);
    assert.equal(schnak.flat, true);
    assert.equal(schnak.flatLevel, 0.15);

    const gs = normalizeField(uniform, true);
    assert.equal(gs.flat, true);
    assert.equal(gs.flatLevel, 0.0);
  });

  // Computes exact min and inverse span for patterned fields with contrast above threshold.
  it("normalizes patterned fields across their full contrast range", () => {
    const field = new Float64Array([0.2, 0.7, 1.2]);
    const norm = normalizeField(field, false);
    assert.equal(norm.flat, false);
    assert.equal(norm.lo, 0.2);
    assert.ok(Math.abs(norm.invSpan - 1.0) < 1e-12);
  });
});

describe("resolveSceneConfig", () => {
  // Combines tab defaults with coat preset overrides and explicit numeric arguments.
  it("resolves tab defaults, coat overrides, and vanish pre-grow config", () => {
    const tailCfg = resolveSceneConfig({ tab: "tail", coat: null });
    assert.equal(tailCfg.preset, "tail");
    assert.equal(tailCfg.isGrayScott, false);
    assert.equal(tailCfg.targetRatio, TABS.tail.defaultRatio);

    const zebraCfg = resolveSceneConfig({ tab: "leopard", coat: "zebra" });
    assert.equal(zebraCfg.preset, "zebra");
    assert.equal(zebraCfg.isGrayScott, true);
    assert.equal(zebraCfg.targetFeed, COAT_PRESETS.zebra.feed);
    assert.equal(zebraCfg.title, "Zebra coat pattern");

    const vanishCfg = resolveSceneConfig({ tab: "vanish", coat: null });
    assert.equal(vanishCfg.preGrowRatio, 20.0);
    assert.equal(vanishCfg.targetRatio, 5.0);
  });
});

describe("mapPointToGrayScott", () => {
  // Maps the four plot corners to the exact Gray-Scott feed and kill boundaries.
  it("maps plot corners to configured feed and kill bounds", () => {
    const w = 420;
    const h = 222;
    const topLeft = mapPointToGrayScott(MAP_BOUNDS.padL, MAP_BOUNDS.padT, w, h);
    assert.ok(Math.abs(topLeft.kill - MAP_BOUNDS.kMin) < 1e-12);
    assert.ok(Math.abs(topLeft.feed - MAP_BOUNDS.fMax) < 1e-12);

    const botRight = mapPointToGrayScott(w - MAP_BOUNDS.padR, h - MAP_BOUNDS.padB, w, h);
    assert.ok(Math.abs(botRight.kill - MAP_BOUNDS.kMax) < 1e-12);
    assert.ok(Math.abs(botRight.feed - MAP_BOUNDS.fMin) < 1e-12);
    assert.ok(GS_LANDMARKS.length >= 5);
  });
});
