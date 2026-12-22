import { test } from "node:test";
import * as assert from "node:assert";
import { getPhysicsParams, getCircuitParams } from "./mapping.js";
import { createAnalogiesLoop, stepAnalogiesOscillators, warmupAnalogies } from "./loop.js";

// Verified test behavior
test("mapping.js is exact and invertible", () => {
    const st = { m: 2, c: 0.5, k: 50, f0: 5, omega: 15 };
    const pp = getPhysicsParams(st);
    assert.equal(pp.m, 2);
    assert.equal(pp.k, 50);
    assert.equal(pp.c, 0.5);
    const cp = getCircuitParams(st);
    assert.equal(cp.l, 2);
    assert.equal(cp.r, 0.5);
    assert.equal(cp.c, 1/50);
});

// Verified test behavior
test("stepAnalogiesOscillators advances physics and circuit once per substep and 3D board once per frame", () => {
    const calls = { physics: 0, circuit: 0, circuit3D: 0, circuit3DDt: 0 };
    const plottedX = [];
    const plottedQ = [];
    const physics = {
        step(dt) { calls.physics += 1; assert.equal(dt, 1e-4); },
        positions() { return [0, 0, 0, 0.25 * calls.physics]; },
    };
    const circuit = {
        step(dt) {
            calls.circuit += 1;
            assert.equal(dt, 1e-4);
            const parts = new Float64Array(16);
            parts[3 * 4] = 2.0 * calls.circuit;
            return { parts };
        },
        plotPush(x) { plottedX.push(x); },
        plotPush2(q) { plottedQ.push(q); },
    };
    const circuit3D = {
        advance(dt) { calls.circuit3D += 1; calls.circuit3DDt += dt; },
    };

    stepAnalogiesOscillators({ physics, circuit, circuit3D, cp: { c: 0.01 }, dt: 1e-4, steps: 4 });

    assert.equal(calls.physics, 4);
    assert.equal(calls.circuit, 4);
    assert.equal(calls.circuit3D, 1);
    assert.ok(Math.abs(calls.circuit3DDt - 4e-4) < 1e-12);
    assert.deepEqual(plottedX, [0.25, 0.5, 0.75, 1.0]);
    assert.deepEqual(plottedQ, [0.02, 0.04, 0.06, 0.08]);
});

// Verified test behavior
test("createAnalogiesLoop paces canvases across macrotasks and honors invalidate and stop", async () => {
    const events = [];
    const scheduled = [];
    const cancelled = [];
    let nextId = 1;
    let invalidateOnPhysics = false;
    let firstFrameCalls = 0;

    const loop = createAnalogiesLoop({
        step() { events.push("step"); },
        async renderPhysics() {
            events.push("phys");
            if (invalidateOnPhysics) {
                invalidateOnPhysics = false;
                loop.invalidate();
            }
        },
        async renderCircuit() { events.push("circ"); },
        async renderPlot() { events.push("plot"); },
        onFirstFrame() { firstFrameCalls += 1; },
        async yieldTurn() { events.push("yield"); },
        scheduleFrame(fn) {
            const id = nextId++;
            scheduled.push({ id, fn });
            return id;
        },
        cancelFrame(id) { cancelled.push(id); },
    });

    assert.equal(await loop.runOneFrame(), false);
    loop.start();
    loop.start();
    assert.equal(scheduled.length, 1);

    const ok1 = await loop.runOneFrame();
    assert.equal(ok1, true);
    assert.equal(firstFrameCalls, 1);
    assert.deepEqual(events, ["step", "yield", "phys", "yield", "circ", "yield", "plot", "yield"]);
    assert.equal(scheduled.length, 2);

    const ok1b = await loop.runOneFrame();
    assert.equal(ok1b, true);
    assert.equal(firstFrameCalls, 1);
    assert.equal(scheduled.length, 3);

    events.length = 0;
    invalidateOnPhysics = true;
    const ok2 = await loop.runOneFrame();
    assert.equal(ok2, false);
    assert.deepEqual(events, ["step", "yield", "phys", "yield"]);
    assert.equal(scheduled.length, 4);

    loop.stop();
    assert.deepEqual(cancelled, [4]);
    assert.equal(await loop.runOneFrame(), false);
});

// Warms up both oscillators, samples every stride substeps, and advances circuit3D once.
test("warmupAnalogies samples at the requested stride and handles zero duration", () => {
    const counts = { physics: 0, circuit: 0, advanceDt: 0 };
    let pushedX = 0;
    let pushedQ = 0;
    const physics = {
        step() { counts.physics += 1; },
        positions() { return [0, 0, 0, counts.physics * 0.25]; },
    };
    const circuit = {
        step() {
            counts.circuit += 1;
            const parts = new Float64Array(16);
            parts[12] = counts.circuit;
            return { parts };
        },
        plotPush() { pushedX += 1; },
        plotPush2() { pushedQ += 1; },
    };
    const circuit3D = {
        advance(dt) { counts.advanceDt += dt; },
    };

    const summary = warmupAnalogies({ physics, circuit, circuit3D, cp: { c: 0.5 }, seconds: 0.01, dt: 0.001, sampleStride: 5 });
    assert.equal(summary.totalSteps, 10);
    assert.equal(counts.physics, 10);
    assert.equal(counts.circuit, 10);
    assert.ok(Math.abs(summary.advancedSeconds - 0.01) < 1e-12);
    assert.ok(Math.abs(counts.advanceDt - 0.01) < 1e-12);
    assert.deepEqual(summary.xSamples, [0.25, 1.5]);
    assert.deepEqual(summary.qSamples, [0.5, 3.0]);
    assert.equal(pushedX, 2);
    assert.equal(pushedQ, 2);

    const zeroSummary = warmupAnalogies({ physics, circuit, circuit3D, cp: { c: 0.5 }, seconds: 0, dt: 0.001, sampleStride: 5 });
    assert.equal(zeroSummary.totalSteps, 0);
    assert.equal(zeroSummary.xSamples.length, 0);
});
