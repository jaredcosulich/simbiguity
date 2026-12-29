import test from "node:test";
import assert from "node:assert";
import { stateFromHash, hashFromState, presetFromTokens, fixedTimeFromHash, stepToFixedTime } from "./state.js";

// #torch and #recharge open their respective presets, with or without #trap,
// and round-trip back to the same hash.
test("stateFromHash and hashFromState round-trip torch and recharge presets", () => {
    assert.deepStrictEqual(stateFromHash("#torch"), { preset: "torch", integrator: 0, closed: true });
    assert.deepStrictEqual(stateFromHash("#torch&trap"), { preset: "torch", integrator: 1, closed: true });
    assert.strictEqual(hashFromState({ preset: "torch", integrator: 0 }), "#torch");
    assert.deepStrictEqual(stateFromHash("#recharge"), { preset: "recharge", integrator: 0, closed: true });
    assert.deepStrictEqual(stateFromHash("#recharge&trap"), { preset: "recharge", integrator: 1, closed: true });
    assert.strictEqual(hashFromState({ preset: "recharge", integrator: 0 }), "#recharge");
});

// The preset is the first known token present; recharge wins over torch,
// torch wins over lc, and unknown or missing tokens fall back to rc.
test("presetFromTokens picks recharge, then torch, then lc, else rc", () => {
    assert.strictEqual(presetFromTokens(new Set(["recharge", "torch"])), "recharge");
    assert.strictEqual(presetFromTokens(new Set(["torch", "lc"])), "torch");
    assert.strictEqual(presetFromTokens(new Set(["lc"])), "lc");
    assert.strictEqual(presetFromTokens(new Set(["trap", "nope"])), "rc");
    assert.strictEqual(presetFromTokens(new Set()), "rc");
});

// fixedTimeFromHash parses non-negative finite t=<seconds> tokens and returns
// null when absent, negative, or non-numeric.
test("fixedTimeFromHash reads valid fixed-time tokens and rejects invalid ones", () => {
    assert.strictEqual(fixedTimeFromHash("#recharge&t=0"), 0);
    assert.strictEqual(fixedTimeFromHash("#recharge&t=3600"), 3600);
    assert.strictEqual(fixedTimeFromHash("#recharge"), null);
    assert.strictEqual(fixedTimeFromHash("#recharge&t=-5"), null);
    assert.strictEqual(fixedTimeFromHash("#recharge&t=abc"), null);
});

// stepToFixedTime advances by a single 1 s step at t=0 and splits positive
// durations into ~30 s chunks whose sum equals fixedTime.
test("stepToFixedTime steps once at zero and splits positive durations into chunks", () => {
    const zeroApplied = stepToFixedTime(() => {}, 0);
    assert.deepStrictEqual(zeroApplied, [1]);

    let hourTotal = 0;
    const hourApplied = stepToFixedTime((dt) => { hourTotal += dt; }, 3600);
    assert.strictEqual(hourApplied.length, 120);
    assert.strictEqual(hourTotal, 3600);

    const shortApplied = stepToFixedTime(() => {}, 10);
    assert.deepStrictEqual(shortApplied, [10]);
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

