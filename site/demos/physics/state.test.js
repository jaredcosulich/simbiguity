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

// Snapshot time t is read as a non-negative number of seconds; missing,
// negative, or non-numeric values default to null so the demo runs live.
test("parseState reads snapshot time t", () => {
    assert.strictEqual(parseState("#preset=double_pendulum&t=30").t, 30);
    assert.strictEqual(parseState("#preset=double_pendulum&t=0").t, 0);
    assert.strictEqual(parseState("#preset=double_pendulum&t=1.5").t, 1.5);
    assert.strictEqual(parseState("#preset=double_pendulum").t, null);
    assert.strictEqual(parseState("#preset=double_pendulum&t=-2").t, null);
    assert.strictEqual(parseState("#preset=double_pendulum&t=later").t, null);
});

// Snapshot time t is written into the hash only when set and round-trips cleanly.
test("formatState writes snapshot time t only when set", () => {
    const s = parseState("#preset=double_pendulum");
    assert.ok(!formatState(s).includes("&t="));
    const withT = formatState({ ...s, t: 30 });
    assert.ok(withT.includes("&t=30"));
    assert.strictEqual(parseState(`#${withT}`).t, 30);
});

// Pendulum angle in degrees is parsed as any finite number and defaults to null when omitted or invalid.
test("parseState reads pendulum release angle", () => {
    assert.strictEqual(parseState("#preset=pendulum&angle=90").angle, 90);
    assert.strictEqual(parseState("#preset=pendulum&angle=5").angle, 5);
    assert.strictEqual(parseState("#preset=pendulum&angle=-30").angle, -30);
    assert.strictEqual(parseState("#preset=pendulum").angle, null);
    assert.strictEqual(parseState("#preset=pendulum&angle=wide").angle, null);
});

// Pendulum angle is written into the hash only when set and round-trips cleanly.
test("formatState writes angle only when set", () => {
    const s = parseState("#preset=pendulum");
    assert.ok(!formatState(s).includes("&angle="));
    const withAngle = formatState({ ...s, angle: 90 });
    assert.ok(withAngle.includes("&angle=90"));
    assert.strictEqual(parseState(`#${withAngle}`).angle, 90);
});

// Cradle speed in m/s is parsed as a strictly positive finite number and defaults to null otherwise.
test("parseState reads cradle striker speed", () => {
    assert.strictEqual(parseState("#preset=cradle&speed=60").speed, 60);
    assert.strictEqual(parseState("#preset=cradle&speed=2.5").speed, 2.5);
    assert.strictEqual(parseState("#preset=cradle").speed, null);
    assert.strictEqual(parseState("#preset=cradle&speed=0").speed, null);
    assert.strictEqual(parseState("#preset=cradle&speed=-5").speed, null);
    assert.strictEqual(parseState("#preset=cradle&speed=fast").speed, null);
});

// Cradle speed is written into the hash only when set and round-trips cleanly.
test("formatState writes speed only when set", () => {
    const s = parseState("#preset=cradle");
    assert.ok(!formatState(s).includes("&speed="));
    const withSpeed = formatState({ ...s, speed: 60 });
    assert.ok(withSpeed.includes("&speed=60"));
    assert.strictEqual(parseState(`#${withSpeed}`).speed, 60);
});
