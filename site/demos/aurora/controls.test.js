import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, syncControls, syncInputs } from "./controls.js";
import { PRESET_INFO } from "./state.js";

function makeFakeElement(extra = {}) {
  const listeners = new Map();
  const attrs = new Map();
  const el = {
    textContent: "",
    value: "",
    dataset: {},
    attrs,
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    setAttribute(k, v) {
      attrs.set(k, v);
    },
    trigger(type) {
      listeners.get(type)?.({ target: el });
    },
    ...extra,
  };
  return el;
}

function makeFakeDoc() {
  const byId = new Map([
    ["scene-title", makeFakeElement()],
    ["scene-blurb", makeFakeElement()],
    ["scene-caption", makeFakeElement()],
    ["kp-val", makeFakeElement()],
    ["e0-val", makeFakeElement()],
    ["kp-slider", makeFakeElement({ value: "2.0" })],
    ["e0-slider", makeFakeElement({ value: "2.4" })],
    ["substorm-btn", makeFakeElement()],
    ["pause", makeFakeElement()],
    ["restart", makeFakeElement()],
  ]);
  const tabs = [
    makeFakeElement({ dataset: { preset: "quiet" } }),
    makeFakeElement({ dataset: { preset: "substorm" } }),
    makeFakeElement({ dataset: { preset: "sar" } }),
    makeFakeElement({ dataset: { preset: "dipole" } }),
  ];
  return {
    byId,
    tabs,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => (sel === ".tabs button[data-preset]" ? tabs : []),
  };
}

describe("syncControls and syncInputs", () => {
  // Synchronizes preset tab selection, scene copy, formatted Kp/E0 labels, pause button, and sliders.
  it("synchronizes tabs labels pause button and range inputs", () => {
    const doc = makeFakeDoc();
    syncControls(doc, { preset: "substorm", kp: 7.0, e0: 10.5 }, true);

    assert.equal(doc.byId.get("scene-title").textContent, PRESET_INFO.substorm.title);
    assert.equal(doc.byId.get("scene-blurb").textContent, PRESET_INFO.substorm.blurb);
    assert.equal(doc.byId.get("scene-caption").textContent, PRESET_INFO.substorm.caption);
    assert.equal(doc.byId.get("kp-val").textContent, "Kp 7.0");
    assert.equal(doc.byId.get("e0-val").textContent, "10.50 keV");
    assert.equal(doc.byId.get("pause").textContent, "Resume");
    assert.equal(doc.tabs[1].attrs.get("aria-selected"), "true");
    assert.equal(doc.tabs[0].attrs.get("aria-selected"), "false");

    syncInputs(doc, { kp: 6.4, e0: 3.75 });
    assert.equal(doc.byId.get("kp-slider").value, "6.4");
    assert.equal(doc.byId.get("e0-slider").value, "3.75");
  });
});

describe("bindControls", () => {
  // Dispatches tab clicks, Kp/E0 slider inputs, substorm trigger, pause toggle, and restart events.
  it("wires tabs sliders and action buttons to handler callbacks", () => {
    const doc = makeFakeDoc();
    const recorder = {
      events: [],
      onPreset(p) {
        this.events.push(["preset", p]);
      },
      onKp(v) {
        this.events.push(["kp", v]);
      },
      onE0(v) {
        this.events.push(["e0", v]);
      },
      onSubstorm() {
        this.events.push(["substorm"]);
      },
      onTogglePause() {
        this.events.push(["pause"]);
      },
      onRestart() {
        this.events.push(["restart"]);
      },
    };
    bindControls(doc, recorder);

    doc.tabs[3].trigger("click");
    doc.byId.get("kp-slider").value = "5.5";
    doc.byId.get("kp-slider").trigger("input");
    doc.byId.get("e0-slider").value = "8.25";
    doc.byId.get("e0-slider").trigger("input");
    doc.byId.get("substorm-btn").trigger("click");
    doc.byId.get("pause").trigger("click");
    doc.byId.get("restart").trigger("click");

    assert.deepEqual(recorder.events, [
      ["preset", "dipole"],
      ["kp", 5.5],
      ["e0", 8.25],
      ["substorm"],
      ["pause"],
      ["restart"],
    ]);
  });
});
