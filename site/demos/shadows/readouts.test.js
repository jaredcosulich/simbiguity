import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { readoutText, writeReadouts } from "./readouts.js";

describe("readoutText", () => {
  // Under the bulb, its size is a radius in centimetres and the seat's
  // penumbra is shown: a 5 cm bulb spreads the edge over about 2.1 cm.
  it("describes the bulb room in centimetres", () => {
    assert.deepEqual(readoutText({ room: "bulb", size: 0.05, penumbraCm: 2.0796 }), {
      light: "A bare bulb",
      size: "5.0 cm radius",
      penumbra: "2.1 cm",
    });
  });

  // The sun is measured by the angle it covers; there is no chair under
  // it to measure, so the penumbra shows a dash.
  it("describes the sun in degrees with no penumbra", () => {
    assert.deepEqual(readoutText({ room: "window", size: 0.2664, penumbraCm: 0 }), {
      light: "The sun",
      size: "0.27° across its radius",
      penumbra: "–",
    });
  });

  // The lattice room has a bulb but no chair: bulb size, no penumbra.
  it("shows a dash for the lattice penumbra", () => {
    const t = readoutText({ room: "lattice", size: 0.02, penumbraCm: 0 });
    assert.equal(t.light, "A bare bulb");
    assert.equal(t.size, "2.0 cm radius");
    assert.equal(t.penumbra, "–");
  });
});

describe("writeReadouts", () => {
  // Each line lands in the element named r-<key>.
  it("writes each line into its element", () => {
    const els = {};
    const doc = { getElementById: (id) => (els[id] ??= { textContent: "" }) };
    writeReadouts(doc, { light: "The sun", size: "0.27°", penumbra: "–" });
    assert.equal(els["r-light"].textContent, "The sun");
    assert.equal(els["r-size"].textContent, "0.27°");
    assert.equal(els["r-penumbra"].textContent, "–");
  });
});
