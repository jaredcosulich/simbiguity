import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  PRESETS,
  VIEWS,
  buildHistogramDensity,
  corticalDistanceMm,
  defaultState,
  formatHash,
  greyPatchLevels,
  lighterPatchSide,
  parseHash,
  v1BoundaryV,
} from "./state.js";

describe("parseHash", () => {
  // Returns default cautious-vs-bold state when hash is empty or missing.
  it("returns default state on empty hash", () => {
    const s = parseHash("");
    assert.equal(s.view, "detection");
    assert.equal(s.preset, "cautious-vs-bold");
    assert.equal(s.dPrime, 2.0);
    assert.equal(s.criterionA, 0.7);
    assert.equal(s.criterionB, -0.7);
  });

  // Clamps out-of-range SDT and retinotopy parameters and ignores invalid enum values.
  it("clamps numeric parameters and ignores invalid enums", () => {
    const s = parseHash("#view=detection&dPrime=99&criterionA=-99&criterionB=99");
    assert.equal(s.dPrime, 4.0);
    assert.equal(s.criterionA, -2.0);
    assert.equal(s.criterionB, 2.0);

    const r = parseHash("#view=retinotopy&lesionMode=bogus&lesionHemi=right&eye=left&lesionU=120&lesionV=-80&lesionRadius=99");
    assert.equal(r.view, "retinotopy");
    assert.equal(r.lesionMode, "single");
    assert.equal(r.hemisphere, "right");
    assert.equal(r.monocularEye, "left");
    assert.equal(r.lesionU, 75);
    assert.equal(r.lesionV, -34);
    assert.equal(r.lesionRadius, 16);
  });

  // Resolves every preset id to its expected view and parameters.
  it("maps every preset id to its view and defaults", () => {
    for (const id of Object.keys(PRESETS)) {
      const s = parseHash(`#preset=${id}`);
      assert.equal(s.preset, id);
      assert.equal(s.view, PRESETS[id].view);
      assert.ok(VIEWS.includes(s.view));
    }
  });
});

describe("formatHash", () => {
  // Round-trips customised states across all four perception views losslessly.
  it("round-trips customised states across all four views", () => {
    const det = { ...defaultState("cautious-vs-bold"), dPrime: 2.5, criterionA: 1.1, criterionB: -0.4 };
    const detBack = parseHash(formatHash(det));
    assert.equal(detBack.dPrime, 2.5);
    assert.equal(detBack.criterionA, 1.1);
    assert.equal(detBack.criterionB, -0.4);

    const sc = { ...defaultState("staircase"), seed: 99, trials: 120 };
    const scBack = parseHash(formatHash(sc));
    assert.equal(scBack.seed, 99);
    assert.equal(scBack.trials, 120);

    const rt = { ...defaultState("reaction"), seed: 33 };
    const rtBack = parseHash(formatHash(rt));
    assert.equal(rtBack.seed, 33);

    const ret = {
      ...defaultState("occipital-pole"),
      lesionMode: "draw",
      hemisphere: "right",
      monocularEye: "right",
      lesionU: 25.5,
      lesionV: 8.5,
      lesionRadius: 6.5,
    };
    const retBack = parseHash(formatHash(ret));
    assert.equal(retBack.lesionMode, "draw");
    assert.equal(retBack.hemisphere, "right");
    assert.equal(retBack.monocularEye, "right");
    assert.equal(retBack.lesionU, 25.5);
    assert.equal(retBack.lesionV, 8.5);
    assert.equal(retBack.lesionRadius, 6.5);
  });
});

describe("geometryAndPsychophysicsHelpers", () => {
  // Computes Horton and Hoyt cortical distance near 46.06 mm at 10 degrees and V1 vertical-meridian boundary.
  it("computes cortical distance and v1 boundary accurately", () => {
    assert.ok(Math.abs(corticalDistanceMm(10) - 46.06) < 0.05);
    assert.equal(v1BoundaryV(0), 0);
    assert.equal(v1BoundaryV(-5), 0);
    assert.ok(v1BoundaryV(30) > 20 && v1BoundaryV(30) < 28);
  });

  // Picks deterministic patch sides and keeps lighter patch strictly brighter than darker patch.
  it("generates deterministic patch sides and valid luminance levels", () => {
    assert.equal(lighterPatchSide(1337, 0), lighterPatchSide(1337, 0));
    const leftLight = greyPatchLevels(128, 0.2, "left");
    assert.ok(leftLight.left > leftLight.right);
    const rightLight = greyPatchLevels(128, 0.2, "right");
    assert.ok(rightLight.right > rightLight.left);
    assert.equal(leftLight.left, rightLight.right);
  });

  // Builds a normalised density histogram whose area sums to 1 for in-range samples.
  it("builds normalised histogram density and handles empty input", () => {
    const empty = buildHistogramDensity([], 0, 1, 10);
    assert.equal(empty.bins.length, 10);
    const hist = buildHistogramDensity([0.1, 0.2, 0.3, 0.4, 0.5, 0.6], 0, 1, 5);
    const area = hist.bins.reduce((acc, b) => acc + b.density * hist.binWidth, 0);
    assert.ok(Math.abs(area - 1.0) < 1e-12);
  });
});
