import test from "node:test";
import assert from "node:assert";
import { formatState, onlyWindChanged, parseState } from "./state.js";

// Empty hash defaults to the pendulum preset using Verlet integration.
test("parseState defaults", () => {
    const s = parseState("");
    assert.strictEqual(s.preset, "pendulum");
    assert.strictEqual(s.integrator, "verlet");
});

// Parses explicit preset and integrator query parameters from the URL hash.
test("parseState with values", () => {
    const s = parseState("#preset=chain&integrator=explicit_euler");
    assert.strictEqual(s.preset, "chain");
    assert.strictEqual(s.integrator, "explicit_euler");
});

// A breeze in the URL is read as a number of m/s; without one, or with
// one that is not a number, the wind is null so the preset keeps its own.
test("parseState reads the breeze", () => {
    assert.strictEqual(parseState("#preset=curtain&wind=1.5").wind, 1.5);
    assert.strictEqual(parseState("#preset=curtain&wind=0").wind, 0);
    assert.strictEqual(parseState("#preset=curtain").wind, null);
    assert.strictEqual(parseState("#preset=curtain&wind=gusty").wind, null);
});

// The breeze goes into a shared URL only when it is set, so old links and
// presets without a breeze look exactly as before, and it reads back intact.
test("formatState writes the breeze only when set", () => {
    const s = parseState("#preset=flag");
    assert.ok(!formatState(s).includes("wind"));
    const withWind = formatState({ ...s, wind: 2.5 });
    assert.ok(withWind.endsWith("&wind=2.5"));
    assert.strictEqual(parseState(`#${withWind}`).wind, 2.5);
});

// Moving only the Breeze slider keeps the running scene (the curtain sways
// from where it hangs); changing anything else, or nothing, starts afresh.
test("onlyWindChanged spots a breeze-only change", () => {
    const s = parseState("#preset=curtain");
    assert.strictEqual(onlyWindChanged(s, { ...s, wind: 1.5 }), true);
    assert.strictEqual(onlyWindChanged({ ...s, wind: 1.5 }, s), true);
    assert.strictEqual(onlyWindChanged(s, s), false);
    assert.strictEqual(onlyWindChanged(s, { ...s, preset: "flag", wind: 1.5 }), false);
});
