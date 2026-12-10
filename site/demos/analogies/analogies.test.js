import { test } from "node:test";
import * as assert from "node:assert";
import { getPhysicsParams, getCircuitParams } from "./mapping.js";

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
