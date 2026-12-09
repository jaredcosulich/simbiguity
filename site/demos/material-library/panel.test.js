import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { populateSelect, syncPanel } from "./panel.js";
import { CAPTIONS, focusLabel } from "./state.js";

/** A fake document with just the elements the panel writes. */
function fakeDoc() {
  const els = {};
  for (const id of [
    "r-textures", "r-seed", "r-age", "r-env", "row-age", "row-env",
    "r-hash-a", "r-hash-b", "row-hash-b", "caption", "material-row", "material",
    "aging-controls", "age", "age-label", "env", "focus", "pause",
  ]) {
    els[id] = { textContent: "", hidden: false, value: "" };
  }
  const buttons = ["gallery", "aging", "parallax", "normals", "seeds"].map((view) => {
    const b = { dataset: { view }, attrs: {} };
    b.setAttribute = (k, v) => { b.attrs[k] = v; };
    return b;
  });
  return {
    els,
    buttons,
    createElement: (tag) => ({ tag, value: "", textContent: "" }),
    getElementById: (id) => els[id],
    querySelectorAll: () => buttons,
  };
}

const readouts = { textures: 6, hashes: ["00000000000000aa", "00000000000000bb"] };

describe("populateSelect", () => {
  // Appends one option per slug using the supplied label formatter.
  it("populates option elements for every slug", () => {
    const doc = fakeDoc();
    const options = [];
    const selectEl = { append: (o) => options.push(o) };
    populateSelect(doc, selectEl, ["all", "chair", "pan"], focusLabel);
    assert.deepEqual(options, [
      { tag: "option", value: "all", textContent: "Chair, lamp & pan" },
      { tag: "option", value: "chair", textContent: "Oak chair (arms)" },
      { tag: "option", value: "pan", textContent: "Cast-iron pan (dry vs damp)" },
    ]);
  });

  // An empty slug list appends nothing.
  it("leaves the select empty when given no slugs", () => {
    const doc = fakeDoc();
    const options = [];
    populateSelect(doc, { append: (o) => options.push(o) }, [], focusLabel);
    assert.deepEqual(options, []);
  });
});

describe("syncPanel", () => {
  // The seeds view shows both colour hashes and its own caption, presses
  // only its button and hides the material picker and aging controls.
  it("shows both hashes in the seeds view", () => {
    const doc = fakeDoc();
    syncPanel(doc, { view: "seeds", material: "plaster", seed: 4, still: false }, readouts);
    assert.equal(doc.els["r-textures"].textContent, "6");
    assert.equal(doc.els["r-seed"].textContent, "4");
    assert.equal(doc.els["r-hash-b"].textContent, "00000000000000bb");
    assert.equal(doc.els["row-hash-b"].hidden, false);
    assert.equal(doc.els["material-row"].hidden, true);
    assert.equal(doc.els["aging-controls"].hidden, true);
    assert.equal(doc.els["row-age"].hidden, true);
    assert.equal(doc.els.caption.textContent, CAPTIONS.seeds);
    assert.deepEqual(doc.buttons.map((b) => b.attrs["aria-pressed"]), ["false", "false", "false", "false", "true"]);
  });

  // The normals view shows the material picker set to the state's
  // material and hides the second hash; a held bulb offers to move again.
  it("shows the picker in the normals view", () => {
    const doc = fakeDoc();
    syncPanel(doc, { view: "normals", material: "brass", seed: 1, still: true }, readouts);
    assert.equal(doc.els["material-row"].hidden, false);
    assert.equal(doc.els.material.value, "brass");
    assert.equal(doc.els["row-hash-b"].hidden, true);
    assert.equal(doc.els.pause.textContent, "Move the bulb");
  });

  // The aging view reveals the age slider, environment and focus pickers,
  // and formats age 0 as New.
  it("shows aging controls and readouts in the aging view", () => {
    const doc = fakeDoc();
    syncPanel(
      doc,
      { view: "aging", material: "plaster", seed: 2, still: false, age: 0, env: "damp-cellar", focus: "pan" },
      readouts,
    );
    assert.equal(doc.els["aging-controls"].hidden, false);
    assert.equal(doc.els["row-age"].hidden, false);
    assert.equal(doc.els["row-env"].hidden, false);
    assert.equal(doc.els["r-age"].textContent, "New (0 yr)");
    assert.equal(doc.els["age-label"].textContent, "New");
    assert.equal(doc.els["r-env"].textContent, "Damp cellar");
    assert.equal(doc.els.age.value, "0");
    assert.equal(doc.els.env.value, "damp-cellar");
    assert.equal(doc.els.focus.value, "pan");
    assert.equal(doc.els.caption.textContent, CAPTIONS.aging);
  });
});
