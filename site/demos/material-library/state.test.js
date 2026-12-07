import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CAPTIONS, MATERIALS, VIEWS, bridgeArgs, captionFor, hashFromState, materialLabel, stateFromHash,
} from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default page: the gallery, plaster picked for the
  // comparison, seed 1, bulb moving from t = 0.
  it("defaults an empty hash", () => {
    assert.deepEqual(stateFromHash(""), { view: "gallery", material: "plaster", seed: 1, t: 0, still: false });
  });

  // Every field reads from its key; `still` is a bare flag.
  it("reads every field", () => {
    assert.deepEqual(stateFromHash("#view=normals&material=floorboards&seed=7&t=2.5&still"), {
      view: "normals", material: "floorboards", seed: 7, t: 2.5, still: true,
    });
  });

  // Nonsense falls back field by field instead of breaking the page: an
  // unknown view or material, a negative or non-numeric seed or time.
  it("falls back field by field on bad library values", () => {
    const s = stateFromHash("#view=attic&material=gold&seed=-4&t=soon");
    assert.deepEqual(s, { view: "gallery", material: "plaster", seed: 1, t: 0, still: false });
    assert.equal(stateFromHash("#seed=99999999999").seed, 1, "seeds must fit in 32 bits");
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the plain page has no hash at all.
  it("writes nothing for the defaults", () => {
    assert.equal(hashFromState({}), "");
    assert.equal(hashFromState(stateFromHash("")), "");
  });

  // The material is only written for the normals view (the other views
  // ignore it), and the time only when the bulb is held still.
  it("writes only what changes the picture", () => {
    assert.equal(hashFromState({ view: "seeds", material: "brass", seed: 3 }), "#view=seeds&seed=3");
    assert.equal(hashFromState({ view: "normals", material: "brass", t: 4 }), "#view=normals&material=brass");
    assert.equal(hashFromState({ t: 4, still: true }), "#t=4&still");
  });

  // Reading a written hash back gives the same state: every view is a
  // shareable, capturable link.
  it("round-trips a library state through the hash", () => {
    const s = { view: "normals", material: "tarnished-brass", seed: 12, t: 1.5, still: true };
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});

describe("bridgeArgs", () => {
  // The bridge numbers views and materials by position: normals is mode 1,
  // floorboards is preset 2 (simbiguity_texture::Preset order).
  it("numbers view and material for the bridge", () => {
    assert.deepEqual(bridgeArgs({ view: "normals", material: "floorboards", seed: 5 }), { mode: 1, material: 2, seed: 5 });
    assert.deepEqual(bridgeArgs({ view: "seeds", material: "oak", seed: 1 }), { mode: 2, material: 0, seed: 1 });
    assert.equal(MATERIALS.length, 7);
    assert.deepEqual(VIEWS, ["gallery", "normals", "seeds"]);
  });
});

describe("materialLabel", () => {
  // Slugs become labels: dashes to spaces, first letter capitalised.
  it("turns slugs into labels", () => {
    assert.equal(materialLabel("tarnished-brass"), "Tarnished brass");
    assert.equal(materialLabel("oak"), "Oak");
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
