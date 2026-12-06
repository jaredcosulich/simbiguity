import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { renderFileName, renderReadouts } from "./readouts-panel.js";

/** A stand-in document whose elements are found by id. */
function fakeDoc() {
  const els = {};
  return { els, getElementById: (id) => (els[id] ??= { textContent: "" }) };
}

describe("renderReadouts", () => {
  // A loaded model's readouts fill every slot, formatted for reading.
  it("fills every readout slot", () => {
    const doc = fakeDoc();
    renderReadouts(doc, { parts: 3, vertices: 1234, triangles: 800, size: [0.45, 0.9, 0.5] });
    assert.equal(doc.els["r-parts"].textContent, "3");
    assert.equal(doc.els["r-vertices"].textContent, "1,234");
    assert.equal(doc.els["r-triangles"].textContent, "800");
    assert.equal(doc.els["r-size"].textContent, "0.45 × 0.90 × 0.50 m");
  });

  // With no model (a damaged file) every slot shows a dash rather than the
  // previous model's numbers.
  it("shows dashes when no model loaded", () => {
    const doc = fakeDoc();
    renderReadouts(doc, { parts: 1, vertices: 3, triangles: 1, size: [1, 1, 1] });
    renderReadouts(doc, null);
    for (const k of ["parts", "vertices", "triangles", "size"]) assert.equal(doc.els[`r-${k}`].textContent, "–");
  });
});

describe("renderFileName", () => {
  // The file slot names the .sbmesh being read.
  it("names the sbmesh file", () => {
    const doc = fakeDoc();
    renderFileName(doc, "skinned");
    assert.equal(doc.els["r-file"].textContent, "skinned.sbmesh");
  });
});
