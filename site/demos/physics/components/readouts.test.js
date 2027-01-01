// Unit tests for site/demos/physics/components/readouts.js optional row management.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { setOptionalRow } from "./readouts.js";

function makeFakeContainer() {
  const byId = new Map();
  const makeEl = () => {
    const el = {
      id: "",
      textContent: "",
      remove() {
        byId.delete(this.id);
      },
    };
    return el;
  };
  return {
    byId,
    makeEl,
    querySelector: (sel) => (sel.startsWith("#") ? byId.get(sel.slice(1)) ?? null : null),
    appendChild: (el) => {
      byId.set(el.id, el);
      return el;
    },
  };
}

describe("setOptionalRow", () => {
  // Creates an optional readout row once, updates it in place on subsequent calls, and removes it when cleared with null.
  it("creates updates and removes optional readout rows by id", () => {
    const container = makeFakeContainer();

    assert.equal(setOptionalRow(container, "chain-period", null, container.makeEl), null);
    assert.equal(container.byId.size, 0);

    const created = setOptionalRow(
      container,
      "chain-period",
      "period — s (Bernoulli: 1.668 s)",
      container.makeEl,
    );
    assert.equal(created.id, "chain-period");
    assert.equal(created.textContent, "period — s (Bernoulli: 1.668 s)");
    assert.equal(container.byId.size, 1);

    const updated = setOptionalRow(
      container,
      "chain-period",
      "period 1.67 s (Bernoulli: 1.668 s)",
      container.makeEl,
    );
    assert.equal(updated, created);
    assert.equal(created.textContent, "period 1.67 s (Bernoulli: 1.668 s)");

    assert.equal(setOptionalRow(container, "chain-period", null, container.makeEl), null);
    assert.equal(container.byId.size, 0);
  });
});
