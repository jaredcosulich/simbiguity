import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createMetalControls,
  formatMetalFilmReadouts,
  temperStageLabel,
} from "./metal-controls.js";

describe("temperStageLabel", () => {
  // Bare steel under 5 nm, then straw, bronze, purple, blue and second-order bands.
  it("maps oxide thickness in nm to heat-tint temper stages", () => {
    assert.equal(temperStageLabel(0), "Bare");
    assert.equal(temperStageLabel(4), "Bare");
    assert.equal(temperStageLabel(22), "Straw");
    assert.equal(temperStageLabel(30), "Bronze");
    assert.equal(temperStageLabel(40), "Purple");
    assert.equal(temperStageLabel(52), "Blue");
    assert.equal(temperStageLabel(95), "2nd-order straw");
    assert.equal(temperStageLabel(180), "2nd-order band");
  });

  // Negative or non-finite values clamp safely to Bare.
  it("clamps negative and non-finite inputs to bare", () => {
    assert.equal(temperStageLabel(-10), "Bare");
    assert.equal(temperStageLabel(NaN), "Bare");
    assert.equal(temperStageLabel(Infinity), "Bare");
  });
});

describe("formatMetalFilmReadouts", () => {
  // Iron displays both thickness in nm and the corresponding steel temper stage label.
  it("includes temper stage suffix for iron", () => {
    assert.deepEqual(formatMetalFilmReadouts({ metal: "iron", film: 52 }), {
      metalValue: "iron",
      filmValue: "52",
      filmLabel: "52 nm · Blue",
    });
    assert.deepEqual(formatMetalFilmReadouts({ metal: "iron", film: 22 }), {
      metalValue: "iron",
      filmValue: "22",
      filmLabel: "22 nm · Straw",
    });
  });

  // Non-iron metals omit the iron-oxide temper stage suffix.
  it("omits temper stage suffix for other catalog metals", () => {
    assert.deepEqual(formatMetalFilmReadouts({ metal: "gold", film: 34 }), {
      metalValue: "gold",
      filmValue: "34",
      filmLabel: "34 nm",
    });
  });

  // Out-of-range thickness and unknown metal ids fall back safely to valid bounds.
  it("clamps thickness and falls back on unknown metal or non-finite film", () => {
    assert.deepEqual(formatMetalFilmReadouts({ metal: "brass", film: 999 }), {
      metalValue: "brass",
      filmValue: "400",
      filmLabel: "400 nm",
    });
    assert.deepEqual(formatMetalFilmReadouts({ metal: "unknown", film: NaN }), {
      metalValue: "iron",
      filmValue: "48",
      filmLabel: "48 nm · Blue",
    });
  });
});

/** Minimal fake DOM for testing createMetalControls in Node. */
function fakeMetalDoc() {
  const listeners = {};
  const control = (id) => ({
    value: "",
    addEventListener: (ev, fn) => { listeners[`${id}:${ev}`] = fn; },
  });
  const nodes = {
    "metal-controls": { hidden: true },
    "metal-picker": control("metal-picker"),
    "film-thickness": control("film-thickness"),
    "film-thickness-value": { textContent: "" },
  };
  return {
    nodes,
    listeners,
    doc: { getElementById: (id) => nodes[id] },
  };
}

describe("createMetalControls", () => {
  // Shows the metal picker and thickness slider only when the temper preset is active.
  it("shows panel only for temper scene and syncs labels", () => {
    const { doc, nodes } = fakeMetalDoc();
    let scene = "metals";
    const state = { metal: "iron", film: 52 };
    const ctrl = createMetalControls(doc, {
      getScene: () => scene,
      getState: () => state,
      onChange: () => {},
    });
    ctrl.sync();
    assert.equal(nodes["metal-controls"].hidden, true);

    scene = "temper";
    ctrl.sync();
    assert.equal(nodes["metal-controls"].hidden, false);
    assert.equal(nodes["metal-picker"].value, "iron");
    assert.equal(nodes["film-thickness"].value, "52");
    assert.equal(nodes["film-thickness-value"].textContent, "52 nm · Blue");
  });

  // Metal select change sets metalChanged true while film slider input sets metalChanged false.
  it("emits metalChanged flag accurately on select and slider events", () => {
    const { doc, nodes, listeners } = fakeMetalDoc();
    let state = { metal: "iron", film: 48 };
    const events = [];
    const ctrl = createMetalControls(doc, {
      getScene: () => "temper",
      getState: () => state,
      onChange: (next, meta) => {
        state = next;
        events.push({ next, meta });
      },
    });
    ctrl.sync();

    nodes["film-thickness"].value = "22";
    listeners["film-thickness:input"]();
    assert.deepEqual(events[0], {
      next: { metal: "iron", film: 22 },
      meta: { metalChanged: false },
    });
    assert.equal(nodes["film-thickness-value"].textContent, "22 nm · Straw");

    nodes["metal-picker"].value = "copper";
    listeners["metal-picker:change"]();
    assert.deepEqual(events[1], {
      next: { metal: "copper", film: 22 },
      meta: { metalChanged: true },
    });
    assert.equal(nodes["film-thickness-value"].textContent, "22 nm");
  });
});
