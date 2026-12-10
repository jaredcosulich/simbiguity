import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CAPTIONS, ENVIRONMENTS, FOCUSES, FOCUS_LABELS, MATERIALS, VIEWS,
  bridgeArgs, captionFor, focusLabel, formatAgeLabel, hashFromState, materialLabel, stateFromHash,
} from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default page: the gallery, plaster picked for the
  // comparison, seed 1, bulb moving from t = 0, and default aging settings.
  it("defaults an empty hash", () => {
    assert.deepEqual(stateFromHash(""), {
      view: "gallery", material: "plaster", seed: 1, t: 0, still: false,
      age: 25, env: "dry-room", focus: "all",
    });
  });

  // Every field reads from its key; `still` is a bare flag.
  it("reads every field", () => {
    assert.deepEqual(stateFromHash("#view=normals&material=floorboards&seed=7&t=2.5&still"), {
      view: "normals", material: "floorboards", seed: 7, t: 2.5, still: true,
      age: 25, env: "dry-room", focus: "all",
    });
    assert.deepEqual(stateFromHash("#view=aging&age=80&env=damp-cellar&focus=pan&seed=3&t=1&still"), {
      view: "aging", material: "plaster", seed: 3, t: 1, still: true,
      age: 80, env: "damp-cellar", focus: "pan",
    });
  });

  // Nonsense falls back field by field instead of breaking the page: an
  // unknown view or material, a negative or non-numeric seed or time, or out-of-range age.
  it("falls back field by field on bad library values", () => {
    const s = stateFromHash("#view=attic&material=gold&seed=-4&t=soon&env=mars&focus=sofa");
    assert.deepEqual(s, {
      view: "gallery", material: "plaster", seed: 1, t: 0, still: false,
      age: 25, env: "dry-room", focus: "all",
    });
    assert.equal(stateFromHash("#seed=99999999999").seed, 1, "seeds must fit in 32 bits");
    assert.equal(stateFromHash("#age=-5").age, 0, "age clamps at 0");
    assert.equal(stateFromHash("#age=250").age, 100, "age clamps at 100");
    assert.equal(stateFromHash("#age=old").age, 25, "non-numeric age falls back to default");
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the plain page has no hash at all.
  it("writes nothing for the defaults", () => {
    assert.equal(hashFromState({}), "");
    assert.equal(hashFromState(stateFromHash("")), "");
  });

  // The material is only written for the normals view, aging parameters only
  // for the aging view, and the time only when the bulb is held still.
  it("writes only what changes the picture", () => {
    assert.equal(hashFromState({ view: "seeds", material: "brass", seed: 3 }), "#view=seeds&seed=3");
    assert.equal(hashFromState({ view: "normals", material: "brass", t: 4 }), "#view=normals&material=brass");
    assert.equal(hashFromState({ view: "aging", age: 100, env: "damp-cellar", focus: "chair" }), "#view=aging&age=100&env=damp-cellar&focus=chair");
    assert.equal(hashFromState({ view: "parallax", age: 100, env: "outdoors" }), "#view=parallax");
    assert.equal(hashFromState({ t: 4, still: true }), "#t=4&still");
  });

  // Reading a written hash back gives the same state: every view is a
  // shareable, capturable link.
  it("round-trips a library state through the hash", () => {
    const s = {
      view: "normals", material: "tarnished-brass", seed: 12, t: 1.5, still: true,
      age: 25, env: "dry-room", focus: "all",
    };
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
    const aged = {
      view: "aging", material: "plaster", seed: 2, t: 0.5, still: true,
      age: 0, env: "outdoors", focus: "shelf",
    };
    assert.deepEqual(stateFromHash(hashFromState(aged)), aged);
  });
});

describe("bridgeArgs", () => {
  // The bridge numbers views and materials by position: normals is mode 1,
  // aging is mode 3 with age/env/focus indices, parallax is mode 4, and all
  // 14 procedural presets match simbiguity_texture::Preset order.
  it("numbers view material and aging options for the bridge", () => {
    assert.deepEqual(bridgeArgs({ view: "normals", material: "floorboards", seed: 5 }), { mode: 1, material: 2, seed: 5 });
    assert.deepEqual(bridgeArgs({ view: "seeds", material: "oak", seed: 1 }), { mode: 2, material: 0, seed: 1 });
    assert.deepEqual(
      bridgeArgs({ view: "aging", material: "plaster", seed: 4, age: 50, env: "damp-cellar", focus: "pan" }),
      { mode: 3, material: 3, seed: 4, age: 50, env: 1, focus: 3 },
    );
    assert.deepEqual(bridgeArgs({ view: "parallax", material: "marble", seed: 2 }), { mode: 4, material: 7, seed: 2 });
    assert.equal(MATERIALS.length, 14);
    assert.deepEqual(VIEWS, ["gallery", "normals", "seeds", "aging", "parallax"]);
    assert.deepEqual(ENVIRONMENTS, ["dry-room", "damp-cellar", "outdoors"]);
    assert.deepEqual(FOCUSES, ["all", "chair", "lamp", "pan", "shelf"]);
  });
});

describe("materialLabel", () => {
  // Slugs become labels: dashes to spaces, first letter capitalised.
  it("turns slugs into labels", () => {
    assert.equal(materialLabel("tarnished-brass"), "Tarnished brass");
    assert.equal(materialLabel("brushed-steel"), "Brushed steel");
    assert.equal(materialLabel("oak"), "Oak");
  });
});

describe("focusLabel", () => {
  // Known focus slugs resolve to descriptive labels; unknown slugs fall back to materialLabel.
  it("labels every aging focus and falls back for unknown slugs", () => {
    for (const f of FOCUSES) assert.equal(focusLabel(f), FOCUS_LABELS[f]);
    assert.equal(focusLabel("rusty-hinge"), "Rusty hinge");
    assert.equal(focusLabel("toString"), "ToString");
  });
});

describe("formatAgeLabel", () => {
  // Zero years reads as New (or verbose New (0 yr)), positive years read as N yr,
  // and negative or non-numeric values clamp safely to New.
  it("formats age values for slider and summary readouts", () => {
    assert.equal(formatAgeLabel(0), "New");
    assert.equal(formatAgeLabel(0, true), "New (0 yr)");
    assert.equal(formatAgeLabel(25), "25 yr");
    assert.equal(formatAgeLabel(100, true), "100 yr");
    assert.equal(formatAgeLabel(-4), "New");
    assert.equal(formatAgeLabel("not-a-number"), "New");
  });
});

describe("captionFor", () => {
  // Each view has its own caption; an unknown view gets the gallery's.
  it("captions every view", () => {
    for (const v of VIEWS) assert.equal(captionFor(v), CAPTIONS[v]);
    assert.equal(captionFor("attic"), CAPTIONS.gallery);
    assert.equal(captionFor("toString"), CAPTIONS.gallery);
  });
});
