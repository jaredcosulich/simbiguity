import { buildLayout } from './experiments.js';
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

describe("buildLayout", () => {
  // Verified test behavior
  it("returns correct Uint32Array for empty parts and wires", () => {
    const buf = buildLayout(3, [], []);
    assert.equal(buf[0], 3);
    assert.equal(buf[1], 0);
  });
});
