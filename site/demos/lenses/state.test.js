import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  CONE_ANGLE_MAX_DEG,
  CONE_ANGLE_MIN_DEG,
  DEFAULTS,
  EYE_DIST_MAX_M,
  EYE_DIST_MIN_M,
  EYE_POINT_MAX_M,
  EYE_POINT_MIN_M,
  FOCAL_MAX_M,
  FOCAL_MIN_M,
  OBJECT_MAX_M,
  OBJECT_MIN_M,
  RADIUS_MAX_M,
  RADIUS_MIN_M,
  hashFromState,
  stateFromHash,
} from "./state.js";

describe("stateFromHash", () => {
  // Reads an empty or bare hash as the default magnifying glass bench.
  it("reads empty hash as default magnifier state", () => {
    assert.deepEqual(stateFromHash(""), DEFAULTS);
    assert.deepEqual(stateFromHash("#"), DEFAULTS);
  });

  // Parses all magnifier, spectacles, and anamorphic hash presets accurately.
  it("parses magnifier spectacles and anamorphic hash presets", () => {
    const past = stateFromHash("#bench=magnifier&u=0.085&f=0.05");
    assert.equal(past.bench, "magnifier");
    assert.equal(past.objectDistanceM, 0.085);
    assert.equal(past.focalLengthM, 0.05);

    const reading = stateFromHash("#bench=spectacles&near=1.0&glasses=on");
    assert.equal(reading.bench, "spectacles");
    assert.equal(reading.spectaclesMode, "reading");
    assert.equal(reading.eyePointM, 1.0);
    assert.equal(reading.worn, true);

    const dist = stateFromHash("#bench=spectacles&far=0.5");
    assert.equal(dist.spectaclesMode, "distance");
    assert.equal(dist.eyePointM, 0.5);
    assert.equal(dist.worn, false);

    const distMode = stateFromHash("#bench=spectacles&mode=distance");
    assert.equal(distMode.spectaclesMode, "distance");
    assert.equal(distMode.eyePointM, 0.5);

    const anam = stateFromHash("#bench=anamorphic&r=0.06&ez=0.55");
    assert.equal(anam.bench, "anamorphic");
    assert.equal(anam.anamorphicMirror, "cylinder");
    assert.equal(anam.radiusM, 0.06);
    assert.equal(anam.eyeDistanceM, 0.55);

    const cone = stateFromHash("#bench=anamorphic&mirror=cone&angle=34&ez=0.5");
    assert.equal(cone.bench, "anamorphic");
    assert.equal(cone.anamorphicMirror, "cone");
    assert.equal(cone.coneHalfAngleDeg, 34);
    assert.equal(cone.eyeDistanceM, 0.5);

    const drop1 = stateFromHash("#bench=raindrop");
    assert.equal(drop1.bench, "raindrop");
    assert.equal(drop1.raindropReflections, 1);

    const drop2 = stateFromHash("#bench=raindrop&k=2");
    assert.equal(drop2.bench, "raindrop");
    assert.equal(drop2.raindropReflections, 2);

    const dropBad = stateFromHash("#bench=raindrop&k=9");
    assert.equal(dropBad.raindropReflections, 1);
  });

  // Clamps out-of-range numeric values and ignores unknown bench or garbage inputs.
  it("clamps out-of-range parameters and ignores invalid inputs", () => {
    assert.equal(stateFromHash("#u=99").objectDistanceM, OBJECT_MAX_M);
    assert.equal(stateFromHash("#u=0.001").objectDistanceM, OBJECT_MIN_M);
    assert.equal(stateFromHash("#f=99").focalLengthM, FOCAL_MAX_M);
    assert.equal(stateFromHash("#f=0.001").focalLengthM, FOCAL_MIN_M);
    assert.equal(stateFromHash("#bench=spectacles&near=99").eyePointM, EYE_POINT_MAX_M);
    assert.equal(stateFromHash("#bench=spectacles&far=0.01").eyePointM, EYE_POINT_MIN_M);
    assert.equal(stateFromHash("#bench=anamorphic&r=9").radiusM, RADIUS_MAX_M);
    assert.equal(stateFromHash("#bench=anamorphic&r=0.001").radiusM, RADIUS_MIN_M);
    assert.equal(stateFromHash("#bench=anamorphic&ez=9").eyeDistanceM, EYE_DIST_MAX_M);
    assert.equal(stateFromHash("#bench=anamorphic&ez=0.01").eyeDistanceM, EYE_DIST_MIN_M);
    assert.equal(stateFromHash("#bench=anamorphic&mirror=cone&angle=90").coneHalfAngleDeg, CONE_ANGLE_MAX_DEG);
    assert.equal(stateFromHash("#bench=anamorphic&mirror=cone&angle=5").coneHalfAngleDeg, CONE_ANGLE_MIN_DEG);
    assert.equal(stateFromHash("#bench=anamorphic&mirror=pyramid&angle=nope").anamorphicMirror, "cylinder");
    assert.equal(stateFromHash("#bench=anamorphic&mirror=pyramid&angle=nope").coneHalfAngleDeg, DEFAULTS.coneHalfAngleDeg);
    assert.equal(stateFromHash("#bench=laser&u=nope&f=-1&glasses=no").bench, "magnifier");
    assert.equal(stateFromHash("#u=nope").objectDistanceM, DEFAULTS.objectDistanceM);
    assert.equal(stateFromHash("#glasses=no").worn, false);
    assert.equal(stateFromHash("#edge=on&form=curved-first").edgeRays, true);
    assert.equal(stateFromHash("#edge=on&form=curved-first").lensForm, "curved-first");
    assert.equal(stateFromHash("#edge=1&form=best-form").lensForm, "best-form");
    assert.equal(stateFromHash("#edge=no&form=unknown").edgeRays, false);
    assert.equal(stateFromHash("#edge=no&form=unknown").lensForm, "flat-first");
  });
});

describe("hashFromState", () => {
  // Omits defaults for the default magnifier bench so plain URLs stay clean.
  it("returns empty string for default state", () => {
    assert.equal(hashFromState(DEFAULTS), "");
    assert.equal(hashFromState({}), "");
  });

  // Round-trips magnifier, reading spectacles, distance spectacles, and anamorphic states.
  it("round-trips every bench configuration through hash string", () => {
    const cases = [
      { ...DEFAULTS, objectDistanceM: 0.085, focalLengthM: 0.08 },
      { ...DEFAULTS, focalLengthM: 0.1, edgeRays: true, lensForm: "curved-first" },
      { ...DEFAULTS, focalLengthM: 0.1, edgeRays: true, lensForm: "best-form" },
      { ...DEFAULTS, bench: "spectacles", spectaclesMode: "reading", eyePointM: 1.0, worn: true },
      { ...DEFAULTS, bench: "spectacles", spectaclesMode: "distance", eyePointM: 0.5, worn: false },
      { ...DEFAULTS, bench: "anamorphic", radiusM: 0.06, eyeDistanceM: 0.52 },
      { ...DEFAULTS, bench: "anamorphic", anamorphicMirror: "cone", coneHalfAngleDeg: 34, eyeDistanceM: 0.5 },
      { ...DEFAULTS, bench: "raindrop", raindropReflections: 1 },
      { ...DEFAULTS, bench: "raindrop", raindropReflections: 2 },
    ];
    for (const s of cases) {
      const h = hashFromState(s);
      assert.ok(h.startsWith("#"), `expected hash starting with #, got ${h}`);
      assert.deepEqual(stateFromHash(h), s);
    }
  });
});
