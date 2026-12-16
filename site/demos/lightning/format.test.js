import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { copyForScene } from "./copy.js";
import { readoutTextFor, targetLabelFor } from "./format.js";

describe("Lightning format and copy", () => {
  // copyForScene returns scene-specific copy and falls back to storm for unknown keys
  it("returns scene copy with defaults and falls back to storm", () => {
    for (const scene of ["storm", "rod", "eta", "lichtenberg"]) {
      const copy = copyForScene(scene);
      assert.ok(copy.title.length > 0);
      assert.ok(copy.blurb.length > 0);
      assert.ok(copy.caption.length > 0);
      assert.ok(Number.isFinite(copy.defaults.eta));
    }
    assert.equal(copyForScene("missing").title, copyForScene("storm").title);
  });

  // targetLabelFor maps contacted structure ids across every scene and handles in-flight growth
  it("resolves human-readable strike target labels for all scenes", () => {
    assert.equal(targetLabelFor("storm", 1, false), "Growing…");
    assert.equal(targetLabelFor("storm", 1, true), "Church spire (40.5 m)");
    assert.equal(targetLabelFor("storm", 5, true), "Hilltop oak tree");
    assert.equal(targetLabelFor("storm", -1, true), "Open village field");
    assert.equal(targetLabelFor("rod", 1, true), "Lightning rod");
    assert.equal(targetLabelFor("rod", 2, true), "House roof");
    assert.equal(targetLabelFor("rod", -1, true), "Open ground");
    assert.equal(targetLabelFor("eta", -1, true), "Ground plane");
    assert.equal(targetLabelFor("lichtenberg", -1, true), "Outer copper ring");
  });

  // readoutTextFor formats metres for outdoor scenes and centimetres for Lichtenberg wood
  it("formats storm, rod, and lichtenberg readouts cleanly", () => {
    const base = {
      eta: 2.0,
      segmentCount: 140,
      mainChannelSegments: 52,
      strikeX: 88.5,
      strikeY: 40.5,
      contacted: true,
      struckStructureId: 1,
      fractalDimension: 1.72,
      fractalR2: 0.99,
      thunderDelayS: 3.0,
      thunderDurationS: 0.45,
      houseProtected: true,
      totalStrikes: 20,
      primaryTargetHits: 13,
      rodHeight: 26,
      sphereRadius: 45,
    };

    const storm = readoutTextFor("storm", base, 8.4);
    assert.equal(storm.target, "Church spire (40.5 m)");
    assert.equal(storm.point, "(88.5 m, 40.5 m)");
    assert.equal(storm.thunder, "3.00 s");
    assert.equal(storm.capture, "13/20 (65%)");
    assert.equal(storm.protectedLabel, "Protected");
    assert.equal(storm.ms, "8.4 ms");

    const wood = readoutTextFor(
      "lichtenberg",
      { ...base, strikeX: 0.29, strikeY: 0.56, houseProtected: false, totalStrikes: 0 },
      null,
    );
    assert.equal(wood.point, "(29.0 cm, 56.0 cm)");
    assert.equal(wood.protectedLabel, "Exposed");
    assert.equal(wood.capture, "–");
    assert.equal(wood.ms, "–");
  });
});
