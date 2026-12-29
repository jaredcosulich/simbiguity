import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { GITANJALI_27, PRESETS, resolveActiveText, resolvePresetText } from "./passages.js";

function makeStubWasm() {
  const calls = [];
  return {
    calls,
    encipher_shift(text, shift) {
      calls.push({ kind: "shift", text, shift });
      return `SHIFT(${shift}):${text.slice(0, 12)}`;
    },
    encipher_keyword(text, key) {
      calls.push({ kind: "keyword", text, key });
      return `KEY(${key}):${text.slice(0, 12)}`;
    },
  };
}

describe("resolvePresetText and resolveActiveText", () => {
  // Verifies resolvePresetText and resolveActiveText prefer custom text, dispatch known presets to the matching bridge method, and return empty string for missing inputs.
  it("prefers custom text resolves known presets and handles unknown presets", () => {
    const wasm = makeStubWasm();
    assert.equal(resolvePresetText(null, "break"), "");
    assert.equal(resolvePresetText(wasm, ""), "");
    assert.equal(resolvePresetText(wasm, "unknown"), "");
    assert.equal(wasm.calls.length, 0);

    const caesarText = resolvePresetText(wasm, "caesar");
    assert.equal(caesarText, `SHIFT(${PRESETS.caesar.shift}):${GITANJALI_27.slice(0, 12)}`);
    assert.deepEqual(wasm.calls[0], {
      kind: "shift",
      text: GITANJALI_27,
      shift: PRESETS.caesar.shift,
    });

    const breakText = resolvePresetText(wasm, "break");
    assert.equal(breakText, `KEY(${PRESETS.break.key}):${GITANJALI_27.slice(0, 12)}`);
    assert.deepEqual(wasm.calls[1], {
      kind: "keyword",
      text: GITANJALI_27,
      key: PRESETS.break.key,
    });

    assert.equal(resolveActiveText(wasm, { text: "", preset: "caesar" }), caesarText);
    assert.equal(resolveActiveText(wasm, { text: "CUSTOM", preset: "caesar" }), "CUSTOM");
    assert.equal(resolveActiveText(wasm, { text: "", preset: "" }), "");
  });
});
