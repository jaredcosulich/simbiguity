import "./setup.js";
import { test, describe, it, beforeEach } from "node:test";
import assert from "node:assert";

import "./components/app.js";

describe("Sandbox UI Components", () => {
  // sandbox-app component registers successfully
  it("registers sandbox-app", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-app"));
  });

  // sandbox-toolbar component registers successfully
  it("registers sandbox-toolbar", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-toolbar"));
  });

  // sandbox-sidebar component registers successfully
  it("registers sandbox-sidebar", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-sidebar"));
  });

  // sandbox-board-area component registers successfully
  it("registers sandbox-board-area", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-board-area"));
  });

  // Verified test behavior
  it("registers sandbox-canvas", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-canvas"));
  });

  // Verified test behavior
  it("registers sandbox-issues", () => {
    assert.ok(globalThis.customElements._registry.has("sandbox-issues"));
  });
});
