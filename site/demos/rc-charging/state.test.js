import test from "node:test";
import assert from "node:assert";
import { stateFromHash, hashFromState, presetFromTokens } from "./state.js";

// #torch opens the "torch running down" preset, with or without #trap, and
// round-trips back to the same hash.
test("stateFromHash and hashFromState round-trip the torch preset", () => {
    assert.deepStrictEqual(stateFromHash("#torch"), { preset: "torch", integrator: 0, closed: true });
    assert.deepStrictEqual(stateFromHash("#torch&trap"), { preset: "torch", integrator: 1, closed: true });
    assert.strictEqual(hashFromState({ preset: "torch", integrator: 0 }), "#torch");
});

// The preset is the first known token present; torch wins over lc, and
// unknown or missing tokens fall back to the RC preset.
test("presetFromTokens picks torch, then lc, else rc", () => {
    assert.strictEqual(presetFromTokens(new Set(["torch", "lc"])), "torch");
    assert.strictEqual(presetFromTokens(new Set(["lc"])), "lc");
    assert.strictEqual(presetFromTokens(new Set(["trap", "nope"])), "rc");
    assert.strictEqual(presetFromTokens(new Set()), "rc");
});

// Empty hash defaults to the closed RC preset with integrator 0.
test("stateFromHash parses empty string to defaults", () => {
    assert.deepStrictEqual(stateFromHash(""), { preset: "rc", integrator: 0, closed: true });
});

// Parses #lc and #trap tokens into the corresponding preset and integrator index.
test("stateFromHash parses #lc and #trap", () => {
    assert.deepStrictEqual(stateFromHash("#lc"), { preset: "lc", integrator: 0, closed: true });
    assert.deepStrictEqual(stateFromHash("#trap"), { preset: "rc", integrator: 1, closed: true });
    assert.deepStrictEqual(stateFromHash("#lc&trap"), { preset: "lc", integrator: 1, closed: true });
});

// Encodes non-default preset and integrator selections back into a minimal URL hash.
test("hashFromState produces expected hash", () => {
    assert.strictEqual(hashFromState({ preset: "rc", integrator: 0 }), "");
    assert.strictEqual(hashFromState({ preset: "lc", integrator: 0 }), "#lc");
    assert.strictEqual(hashFromState({ preset: "rc", integrator: 1 }), "#trap");
    assert.strictEqual(hashFromState({ preset: "lc", integrator: 1 }), "#lc&trap");
});

