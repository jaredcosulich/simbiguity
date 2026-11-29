import "./setup.js";
import { test, describe, it, beforeEach } from "node:test";
import assert from "node:assert";

import "./components/app.js";

describe("Sandbox UI Components", () => {
  // Verified test behavior
  it("registers sandbox-app", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-app"));
  });

  // Verified test behavior
  it("registers sandbox-toolbar", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-toolbar"));
  });

  // Verified test behavior
  it("registers sandbox-sidebar", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-sidebar"));
  });

  // Verified test behavior
  it("registers sandbox-board-area", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-board-area"));
  });
});
