import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { syncPanel } from "./panel.js";
import { CAPTIONS } from "./state.js";

/** A fake document with just the elements the panel writes. */
function fakeDoc() {
  const els = {};
  for (const id of ["r-textures", "r-seed", "r-hash-a", "r-hash-b", "row-hash-b", "caption", "material-row", "material", "pause"]) {
    els[id] = { textContent: "", hidden: false, value: "" };
  }
  const buttons = ["gallery", "normals", "seeds"].map((view) => {
    const b = { dataset: { view }, attrs: {} };
    b.setAttribute = (k, v) => { b.attrs[k] = v; };
    return b;
  });
  return {
    els,
    buttons,
    getElementById: (id) => els[id],
    querySelectorAll: () => buttons,
  };
}

const readouts = { textures: 6, hashes: ["00000000000000aa", "00000000000000bb"] };

describe("syncPanel", () => {
  // The seeds view shows both colour hashes and its own caption, presses
  // only its button and hides the material picker.
  it("shows both hashes in the seeds view", () => {
    const doc = fakeDoc();
    syncPanel(doc, { view: "seeds", material: "plaster", seed: 4, still: false }, readouts);
    assert.equal(doc.els["r-textures"].textContent, "6");
    assert.equal(doc.els["r-seed"].textContent, "4");
    assert.equal(doc.els["r-hash-b"].textContent, "00000000000000bb");
    assert.equal(doc.els["row-hash-b"].hidden, false);
    assert.equal(doc.els["material-row"].hidden, true);
    assert.equal(doc.els.caption.textContent, CAPTIONS.seeds);
    assert.deepEqual(doc.buttons.map((b) => b.attrs["aria-pressed"]), ["false", "false", "true"]);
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
});
