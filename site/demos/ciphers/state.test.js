import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { hashFromState, normalizePreset, stateFromHash } from "./state.js";

describe("normalizePreset", () => {
  // Accepts known preset names and rejects unknown, empty, or non-string values.
  it("accepts known presets and falls back to empty string for others", () => {
    assert.equal(normalizePreset("caesar"), "caesar");
    assert.equal(normalizePreset("break"), "break");
    assert.equal(normalizePreset("unknown"), "");
    assert.equal(normalizePreset(""), "");
    assert.equal(normalizePreset(null), "");
    assert.equal(normalizePreset(undefined), "");
    assert.equal(normalizePreset("toString"), "");
  });
});

describe("stateFromHash", () => {
  // Empty and bare-hash URLs open on the break preset so learners land on a passage to break.
  it("opens on the break preset when the hash is empty", () => {
    const expected = {
      mode: "break",
      key: "",
      testKey: "",
      text: "",
      lettersOnly: false,
      preset: "break",
    };
    assert.deepEqual(stateFromHash(""), expected);
    assert.deepEqual(stateFromHash("#"), expected);
    assert.deepEqual(stateFromHash(null), expected);
  });

  // Selecting the caesar preset sets decipher mode and pre-fills the shift-3 keyword D.
  it("resolves the caesar preset defaults including pre-filled key D", () => {
    assert.deepEqual(stateFromHash("#preset=caesar"), {
      mode: "decipher",
      key: "D",
      testKey: "",
      text: "",
      lettersOnly: false,
      preset: "caesar",
    });
  });

  // Selecting the break preset leaves the keyword blank while honoring an explicit testKey.
  it("resolves the break preset with an optional shared testKey", () => {
    assert.deepEqual(stateFromHash("#preset=break&testKey=FLAMB"), {
      mode: "break",
      key: "",
      testKey: "FLAMB",
      text: "",
      lettersOnly: false,
      preset: "break",
    });
  });

  // Unknown preset names fall back to no preset and encipher mode without throwing.
  it("falls back to no preset for unknown preset names", () => {
    assert.deepEqual(stateFromHash("#preset=bogus"), {
      mode: "encipher",
      key: "",
      testKey: "",
      text: "",
      lettersOnly: false,
      preset: "",
    });
  });

  // Explicit mode and empty custom text stay distinct from the bare landing hash.
  it("parses empty custom text under mode=encipher without activating a preset", () => {
    assert.deepEqual(stateFromHash("#mode=encipher"), {
      mode: "encipher",
      key: "",
      testKey: "",
      text: "",
      lettersOnly: false,
      preset: "",
    });
  });

  // Explicit key overrides preset defaults and invalid modes fall back cleanly.
  it("honors explicit key override and rejects invalid mode values", () => {
    const parsed = stateFromHash("#preset=caesar&key=LAMP&mode=invalid&lettersOnly=true&text=HELLO");
    assert.deepEqual(parsed, {
      mode: "decipher",
      key: "LAMP",
      testKey: "",
      text: "HELLO",
      lettersOnly: true,
      preset: "caesar",
    });
  });
});

describe("hashFromState", () => {
  // Round-trips every state field including testKey, lettersOnly, text, and preset.
  it("round-trips full state objects through stateFromHash", () => {
    const samples = [
      { mode: "break", key: "", testKey: "", text: "", lettersOnly: false, preset: "break" },
      { mode: "decipher", key: "D", testKey: "", text: "", lettersOnly: false, preset: "caesar" },
      { mode: "break", key: "", testKey: "FLAMB", text: "", lettersOnly: false, preset: "break" },
      { mode: "encipher", key: "LAMP", testKey: "TEST", text: "Hello, world!", lettersOnly: true, preset: "" },
      { mode: "encipher", key: "", testKey: "", text: "", lettersOnly: false, preset: "" },
    ];
    for (const sample of samples) {
      const hash = hashFromState(sample);
      assert.ok(hash.startsWith("#"), "hash must start with #");
      assert.deepEqual(stateFromHash(hash), sample);
    }
  });

  // Drops unknown presets when serializing and falls back to encipher mode.
  it("omits unknown presets and defaults invalid modes to encipher", () => {
    const hash = hashFromState({ mode: "bogus", preset: "missing", key: "", testKey: "", text: "", lettersOnly: false });
    assert.equal(hash, "#mode=encipher");
    assert.deepEqual(stateFromHash(hash), {
      mode: "encipher",
      key: "",
      testKey: "",
      text: "",
      lettersOnly: false,
      preset: "",
    });
  });
});
