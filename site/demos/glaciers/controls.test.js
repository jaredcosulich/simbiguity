import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, syncControls, syncInputs } from "./controls.js";
import { SCENE_INFO } from "./state.js";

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
    ["chart-title", makeFakeElement()],
    ["step-years", makeFakeElement()],
    ["toggle-ice", makeFakeElement()],
    ["pause", makeFakeElement()],
    ["restart", makeFakeElement()],
    ["ela-slider", makeFakeElement({ value: "2820" })],
    ["ela-val", makeFakeElement()],
    ["warming-slider", makeFakeElement({ value: "0.0" })],
    ["warming-val", makeFakeElement()],
    ["grad-slider", makeFakeElement({ value: "0.0065" })],
    ["grad-val", makeFakeElement()],
  ]);
  const tabs = [
    makeFakeElement({ dataset: { scene: "grow" } }),
    makeFakeElement({ dataset: { scene: "retreat" } }),
    makeFakeElement({ dataset: { scene: "carve" } }),
  ];
  return {
    byId,
    tabs,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => (sel === ".tabs button[data-scene]" ? tabs : []),
  };
}

describe("syncControls and syncInputs", () => {
  // Updates active tab aria-selected state, headers, carving button copy, and formatted sliders.
  it("synchronizes tabs labels hideIce button pause state and sliders", () => {
    const doc = makeFakeDoc();
    syncControls(doc, { scene: "carve", hideIce: true }, true);

    assert.equal(doc.byId.get("scene-title").textContent, SCENE_INFO.carve.title);
    assert.equal(doc.byId.get("chart-title").textContent, SCENE_INFO.carve.chartTitle);
    assert.equal(doc.byId.get("step-years").textContent, "+25 yr carving");
    assert.equal(doc.byId.get("toggle-ice").textContent, "Show glacier ice");
    assert.equal(doc.byId.get("pause").textContent, "Play");
    assert.equal(doc.tabs[2].attrs.get("aria-selected"), "true");
    assert.equal(doc.tabs[0].attrs.get("aria-selected"), "false");

    syncInputs(doc, 2940, 0.0085, 2.6);
    assert.equal(doc.byId.get("ela-slider").value, "2940");
    assert.equal(doc.byId.get("ela-val").textContent, "2940 m");
    assert.equal(doc.byId.get("warming-slider").value, "2.6");
    assert.equal(doc.byId.get("warming-val").textContent, "+2.6 °C");
    assert.equal(doc.byId.get("grad-slider").value, "0.0085");
    assert.equal(doc.byId.get("grad-val").textContent, "8.5 mm/yr·m");
  });
});

describe("bindControls", () => {
  // Dispatches every scenario tab, button, and climate slider event to its handler callback.
  it("wires tabs buttons and climate sliders to control handlers", () => {
    const doc = makeFakeDoc();
    const events = [];
    bindControls(doc, {
      onScene: (s) => events.push(["scene", s]),
      onStepYears: (y) => events.push(["step", y]),
      onToggleIce: () => events.push(["ice"]),
      onTogglePause: () => events.push(["pause"]),
      onRestart: () => events.push(["restart"]),
      onEla: (v) => events.push(["ela", v]),
      onWarming: (v) => events.push(["warming", v]),
      onGrad: (v) => events.push(["grad", v]),
    });

    doc.tabs[1].trigger("click");
    doc.byId.get("step-years").trigger("click");
    doc.byId.get("toggle-ice").trigger("click");
    doc.byId.get("pause").trigger("click");
    doc.byId.get("restart").trigger("click");
    doc.byId.get("ela-slider").value = "2910";
    doc.byId.get("ela-slider").trigger("input");
    doc.byId.get("warming-slider").value = "-1.2";
    doc.byId.get("warming-slider").trigger("input");
    doc.byId.get("grad-slider").value = "0.0075";
    doc.byId.get("grad-slider").trigger("input");

    assert.equal(doc.byId.get("ela-val").textContent, "2910 m");
    assert.equal(doc.byId.get("warming-val").textContent, "-1.2 °C");
    assert.equal(doc.byId.get("grad-val").textContent, "7.5 mm/yr·m");
    assert.deepEqual(events, [
      ["scene", "retreat"],
      ["step", 25],
      ["ice"],
      ["pause"],
      ["restart"],
      ["ela", 2910],
      ["warming", -1.2],
      ["grad", 0.0075],
    ]);
  });
});
