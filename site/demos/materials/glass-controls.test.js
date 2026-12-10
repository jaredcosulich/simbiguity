import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createGlassControls, formatGlassReadouts } from "./glass-controls.js";

describe("formatGlassReadouts", () => {
  // Formats typical water parameters to two decimals and whole percent tint.
  it("formats typical water parameters for display", () => {
    assert.deepEqual(formatGlassReadouts({ ior: 1.333, roughness: 0.02, tint: 0.15 }), {
      iorValue: "1.33",
      roughValue: "0.02",
      tintValue: "0.15",
      tintLabel: "15%",
    });
  });

  // Clamps out-of-range values to the physical slider bounds.
  it("clamps out of range values to slider bounds", () => {
    assert.deepEqual(formatGlassReadouts({ ior: 5.0, roughness: -0.2, tint: 1.5 }), {
      iorValue: "2.42",
      roughValue: "0.00",
      tintValue: "1.00",
      tintLabel: "100%",
    });
  });

  // Falls back to default water parameters when given NaN or non-finite inputs.
  it("falls back to defaults on non-finite inputs", () => {
    assert.deepEqual(formatGlassReadouts({ ior: NaN, roughness: Infinity, tint: -Infinity }), {
      iorValue: "1.33",
      roughValue: "0.02",
      tintValue: "0.15",
      tintLabel: "15%",
    });
  });
});

/** Minimal fake DOM for testing createGlassControls in Node. */
function fakeGlassDoc() {
  const listeners = {};
  const input = (id) => ({
    value: "",
    addEventListener: (ev, fn) => { listeners[`${id}:${ev}`] = fn; },
  });
  const nodes = {
    "glass-controls": { hidden: true },
    "glass-ior": input("glass-ior"),
    "glass-ior-value": { textContent: "" },
    "glass-rough": input("glass-rough"),
    "glass-rough-value": { textContent: "" },
    "glass-tint": input("glass-tint"),
    "glass-tint-value": { textContent: "" },
  };
  return {
    nodes,
    listeners,
    doc: { getElementById: (id) => nodes[id] },
  };
}

describe("createGlassControls", () => {
  // Shows the glass sliders only when the glass scene preset is active and populates labels.
  it("shows panel only for glass scene and syncs labels", () => {
    const { doc, nodes } = fakeGlassDoc();
    let scene = "materials";
    const state = { ior: 1.52, roughness: 0.45, tint: 0.8 };
    const ctrl = createGlassControls(doc, {
      getScene: () => scene,
      getState: () => state,
      onChange: () => {},
    });
    ctrl.sync();
    assert.equal(nodes["glass-controls"].hidden, true);

    scene = "glass";
    ctrl.sync();
    assert.equal(nodes["glass-controls"].hidden, false);
    assert.equal(nodes["glass-ior"].value, "1.52");
    assert.equal(nodes["glass-ior-value"].textContent, "1.52");
    assert.equal(nodes["glass-rough-value"].textContent, "0.45");
    assert.equal(nodes["glass-tint-value"].textContent, "80%");
  });

  // Slider input events emit updated numeric glass parameters and refresh labels.
  it("emits updated glass parameters on slider input", () => {
    const { doc, nodes, listeners } = fakeGlassDoc();
    let state = { ior: 1.333, roughness: 0.02, tint: 0.15 };
    const changes = [];
    const ctrl = createGlassControls(doc, {
      getScene: () => "glass",
      getState: () => state,
      onChange: (next) => {
        state = next;
        changes.push(next);
      },
    });
    ctrl.sync();
    nodes["glass-ior"].value = "1.65";
    nodes["glass-rough"].value = "0.20";
    nodes["glass-tint"].value = "0.50";
    listeners["glass-ior:input"]();
    assert.deepEqual(changes, [{ ior: 1.65, roughness: 0.2, tint: 0.5 }]);
    assert.equal(nodes["glass-ior-value"].textContent, "1.65");
    assert.equal(nodes["glass-tint-value"].textContent, "50%");
  });
});
