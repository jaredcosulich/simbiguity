import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { lampLabel, reactionRows, sourceRows } from "./readouts.js";

// A trimmed copy of what the bridge's `chemistry_readouts` writes for the letter.
const LETTER = {
  time: "4 min 10 s",
  lamp: "on",
  reactions: [
    {
      name: "ink",
      color: "#73451a",
      progress: "52.3 %",
      seen: "readable",
      halfLife: "2 min 44 s",
      basis: "fitted",
      source: "Labuza & Baisier",
    },
    {
      name: "paper",
      color: "#e68c26",
      progress: "1.2 %",
      seen: "no visible change",
      halfLife: "1 h 40 min",
      basis: "fitted",
      source: "Zou, Uesaka & Gurnagul",
    },
  ],
};

describe("table rows", () => {
  // The reactions table shows the curve colour, the name, how far it has
  // gone and what a person would see, in that order, one row per reaction.
  it("arranges the reactions rows", () => {
    assert.deepEqual(reactionRows(LETTER), [
      ["#73451a", "ink", "52.3 %", "readable"],
      ["#e68c26", "paper", "1.2 %", "no visible change"],
    ]);
  });

  // The sources table shows the half-life now, whether the numbers are
  // measured or fitted, and where they come from.
  it("arranges the sources rows", () => {
    assert.deepEqual(sourceRows(LETTER)[0], ["ink", "2 min 44 s", "fitted", "Labuza & Baisier"]);
    assert.equal(sourceRows(LETTER).length, 2);
  });
});

describe("lampLabel", () => {
  // The button says what is happening to the letter now; a scene with no
  // lamp (the painting, the dial) has no button at all.
  it("names the lamp state or hides the button", () => {
    assert.equal(lampLabel(LETTER), "Held to the lamp");
    assert.equal(lampLabel({ ...LETTER, lamp: "off" }), "Pulled away");
    assert.equal(lampLabel({ ...LETTER, lamp: null }), null);
  });
});
