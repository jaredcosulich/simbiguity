import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { SANDBOX_PARTS, partMeta } from "./parts.js";

describe("SANDBOX_PARTS", () => {
  // Exposes all seven placeable sandbox part kinds with unique positive kind codes and labels.
  it("lists all seven placeable sandbox part kinds", () => {
    assert.equal(SANDBOX_PARTS.length, 7);
    const kinds = SANDBOX_PARTS.map((p) => p.kind);
    assert.deepEqual(kinds, [1, 2, 3, 4, 5, 6, 7]);
    for (const part of SANDBOX_PARTS) {
      assert.ok(part.name.length > 0);
      assert.equal(typeof part.defaultValue, "number");
    }
  });

  // Keeps the part catalog frozen so components cannot accidentally mutate shared metadata.
  it("is frozen against accidental mutation", () => {
    assert.equal(Object.isFrozen(SANDBOX_PARTS), true);
  });
});

describe("partMeta", () => {
  // Returns the matching catalog entry with unit and default value for known part kinds.
  it("resolves known part kinds to their catalog metadata", () => {
    assert.equal(partMeta(1).name, "Battery");
    assert.equal(partMeta(1).unit, "V");
    assert.equal(partMeta(5).name, "Resistor");
    assert.equal(partMeta(5).unit, "Ω");
    assert.equal(partMeta(4).name, "Wire");
    assert.equal(partMeta(4).unit, "");
  });

  // Returns a safe fallback descriptor for unknown, zero, or negative kind codes.
  it("returns a fallback descriptor for unknown kinds", () => {
    assert.deepEqual(partMeta(99), { kind: 99, name: "Part 99", unit: "", defaultValue: 0 });
    assert.deepEqual(partMeta(0), { kind: 0, name: "Part 0", unit: "", defaultValue: 0 });
    assert.deepEqual(partMeta(-1), { kind: -1, name: "Part -1", unit: "", defaultValue: 0 });
  });
});
