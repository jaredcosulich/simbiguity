import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { MODELS, failedReason, failureLog, hashFromState, logLines, readoutText, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default view: the chair.
  it("defaults to the chair", () => {
    assert.deepEqual(stateFromHash(""), { model: "chair" });
    assert.deepEqual(stateFromHash(undefined), { model: "chair" });
  });

  // Every model the page offers can be read back from a shared link.
  it("reads every offered model", () => {
    for (const model of MODELS) assert.deepEqual(stateFromHash(`#model=${model}`), { model });
  });

  // An unknown name falls back to the chair, so a typo never loads a missing file.
  it("falls back on unknown models", () => {
    assert.deepEqual(stateFromHash("#model=../../secret"), { model: "chair" });
    assert.deepEqual(stateFromHash("#model="), { model: "chair" });
  });
});

describe("hashFromState", () => {
  // The default (chair) is left out, so the plain page URL has no hash at all.
  it("omits the default chair", () => {
    assert.equal(hashFromState({ model: "chair" }), "");
  });

  // Any other model round-trips through the hash, including the UV-less triplanar crate.
  it("round-trips the other models", () => {
    assert.ok(MODELS.includes("triplanar"));
    for (const model of ["triplanar", "skinned", "corrupt"]) {
      assert.deepEqual(stateFromHash(hashFromState({ model })), { model });
    }
  });

  // The real Blender export model is listed in MODELS and round-trips through the URL hash.
  it("round-trips the real Blender export model", () => {
    assert.ok(MODELS.includes("blender_attenuation"));
    assert.equal(hashFromState({ model: "blender_attenuation" }), "#model=blender_attenuation");
    assert.deepEqual(stateFromHash("#model=blender_attenuation"), { model: "blender_attenuation" });
  });
});

describe("logLines", () => {
  // Lines starting "warning: " are flagged and lose the prefix; others are plain.
  it("splits warnings from plain lines", () => {
    assert.deepEqual(logLines("3 parts\nwarning: attribute JOINTS_0 ignored\n"), [
      { warning: false, text: "3 parts" },
      { warning: true, text: "attribute JOINTS_0 ignored" },
    ]);
  });

  // Blank lines and surrounding spaces (including Windows line endings) are dropped.
  it("drops blank lines and trims", () => {
    assert.deepEqual(logLines("  a  \r\n\r\n\nb"), [
      { warning: false, text: "a" },
      { warning: false, text: "b" },
    ]);
  });

  // A missing log file reaches here as "" and gives an empty list.
  it("is empty for an empty log", () => {
    assert.deepEqual(logLines(""), []);
  });
});

describe("failedReason", () => {
  // The decoder's sentence is quoted with exactly one full stop at the end.
  it("quotes the reader with one full stop", () => {
    assert.equal(failedReason("part 0 is cut short"), "The reader says: part 0 is cut short.");
    assert.equal(failedReason("not an .sbmesh file."), "The reader says: not an .sbmesh file.");
  });

  // Stray whitespace around the message does not show up in the sentence.
  it("trims the message", () => {
    assert.equal(failedReason("  bad magic \n"), "The reader says: bad magic.");
  });
});

describe("failureLog", () => {
  // The importer's lines come first, then a warning with the refused byte count.
  it("appends the refused byte count", () => {
    assert.deepEqual(failureLog("cut to 4000 bytes", 4000), [
      { warning: false, text: "cut to 4000 bytes" },
      { warning: true, text: "4,000 bytes; the reader refused them" },
    ]);
  });

  // With no log file at all, the byte-count warning still appears on its own.
  it("works without an import log", () => {
    assert.deepEqual(failureLog("", 0), [{ warning: true, text: "0 bytes; the reader refused them" }]);
  });
});

describe("readoutText", () => {
  // Counts get thousands separators and the size reads w × h × d in metres
  // to the centimetre.
  it("formats counts and size", () => {
    assert.deepEqual(readoutText({ parts: 3, vertices: 12345, triangles: 6789, size: [0.456, 0.9, 1] }), {
      parts: "3",
      vertices: "12,345",
      triangles: "6,789",
      size: "0.46 × 0.90 × 1.00 m",
    });
  });
});
