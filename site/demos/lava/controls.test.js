import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindControls,
  clampEffusion,
  clampTemp,
  syncControls,
  syncInputs,
} from "./controls.js";
import { SCENE_INFO } from "./state.js";

function makeFakeElement(extra = {}) {
  const listeners = new Map();
  const attrs = new Map();
  return {
    textContent: "",
    value: "",
    disabled: false,
    dataset: {},
    attrs,
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    setAttribute(k, v) {
      attrs.set(k, v);
    },
    trigger(type) {
      listeners.get(type)?.();
    },
    ...extra,
  };
}

function makeFakeDoc() {
  const byId = new Map([
    ["scene-title", makeFakeElement()],
    ["scene-blurb", makeFakeElement()],
    ["scene-caption", makeFakeElement()],
    ["pause", makeFakeElement()],
    ["toggle-vent", makeFakeElement()],
    ["restart", makeFakeElement()],
    ["step-time", makeFakeElement()],
    ["effusion-slider", makeFakeElement({ value: "12" })],
    ["effusion-val", makeFakeElement()],
    ["temp-slider", makeFakeElement({ value: "1440" })],
    ["temp-val", makeFakeElement()],
    ["lava-select", makeFakeElement({ value: "basalt" })],
  ]);
  const tabs = [
    makeFakeElement({ dataset: { scene: "channel" } }),
    makeFakeElement({ dataset: { scene: "stall" } }),
    makeFakeElement({ dataset: { scene: "compare" } }),
  ];
  return {
    byId,
    tabs,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => (sel === "[data-scene]" ? tabs : []),
  };
}

describe("clampEffusion and clampTemp", () => {
  // Clamps effusion to 0..40 integers and eruption temperature to 1220..1470 K in 5 K steps.
  it("clamps effusion rates and snaps eruption temperatures to 5 K bounds", () => {
    assert.equal(clampEffusion(-10), 0);
    assert.equal(clampEffusion(18.6), 19);
    assert.equal(clampEffusion(99), 40);
    assert.equal(clampTemp(1000), 1220);
    assert.equal(clampTemp(1363), 1365);
    assert.equal(clampTemp(1600), 1470);
  });
});

describe("syncControls and syncInputs", () => {
  // Updates scene copy, tab aria-selected flags, button labels, compare lock, and sliders.
  it("synchronizes tabs labels vent toggle compare lock and input sliders", () => {
    const doc = makeFakeDoc();
    syncControls(doc, { scene: "compare", effusion: 0, lava: "basalt", temp: 1440 }, true);
    assert.equal(doc.byId.get("scene-title").textContent, SCENE_INFO.compare.title);
    assert.equal(doc.byId.get("pause").textContent, "Play");
    assert.equal(doc.byId.get("toggle-vent").textContent, "Reopen vent");
    assert.equal(doc.byId.get("lava-select").disabled, true);
    assert.equal(doc.tabs[2].attrs.get("aria-selected"), "true");
    assert.equal(doc.tabs[0].attrs.get("aria-selected"), "false");

    syncInputs(doc, 22, 1347, "andesite");
    assert.equal(doc.byId.get("effusion-slider").value, "22");
    assert.equal(doc.byId.get("effusion-val").textContent, "22 m³/s");
    assert.equal(doc.byId.get("temp-slider").value, "1345");
    assert.equal(doc.byId.get("temp-val").textContent, "1345 K");
    assert.equal(doc.byId.get("lava-select").value, "andesite");
  });
});

describe("bindControls", () => {
  // Wires every tab, button, slider, and magma selector to its matching handler callback.
  it("dispatches scene step vent pause restart slider and magma events", () => {
    const doc = makeFakeDoc();
    const handlers = {
      events: [],
      onScene(s) {
        this.events.push(["scene", s]);
      },
      onStepTime(t) {
        this.events.push(["step", t]);
      },
      onToggleVent() {
        this.events.push(["vent"]);
      },
      onTogglePause() {
        this.events.push(["pause"]);
      },
      onRestart() {
        this.events.push(["restart"]);
      },
      onEffusion(v) {
        this.events.push(["effusion", v]);
      },
      onTemp(v) {
        this.events.push(["temp", v]);
      },
      onLava(l) {
        this.events.push(["lava", l]);
      },
    };
    bindControls(doc, handlers);

    doc.tabs[1].trigger("click");
    doc.byId.get("step-time").trigger("click");
    doc.byId.get("toggle-vent").trigger("click");
    doc.byId.get("pause").trigger("click");
    doc.byId.get("restart").trigger("click");
    doc.byId.get("effusion-slider").value = "30";
    doc.byId.get("effusion-slider").trigger("input");
    doc.byId.get("temp-slider").value = "1312";
    doc.byId.get("temp-slider").trigger("input");
    doc.byId.get("lava-select").value = "andesite";
    doc.byId.get("lava-select").trigger("change");

    assert.equal(doc.byId.get("effusion-val").textContent, "30 m³/s");
    assert.equal(doc.byId.get("temp-val").textContent, "1310 K");
    assert.deepEqual(handlers.events, [
      ["scene", "stall"],
      ["step", 60],
      ["vent"],
      ["pause"],
      ["restart"],
      ["effusion", 30],
      ["temp", 1310],
      ["lava", "andesite"],
    ]);
  });
});
