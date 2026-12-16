import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, syncControls, syncInputs } from "./controls.js";
import { PRESET_INFO } from "./state.js";

function makeElement(extra = {}) {
  const listeners = new Map();
  const attrs = new Map();
  return {
    textContent: "",
    value: "",
    checked: false,
    dataset: {},
    ...extra,
    setAttribute(k, v) {
      attrs.set(k, v);
    },
    getAttribute(k) {
      return attrs.get(k);
    },
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    fire(type, event = {}) {
      listeners.get(type)?.(event);
    },
  };
}

function makeFakeDoc() {
  const tabs = ["dry", "wet", "berm", "rock"].map((preset) =>
    makeElement({ dataset: { preset } }),
  );
  const byId = new Map([
    ["scene-title", makeElement()],
    ["scene-blurb", makeElement()],
    ["scene-caption", makeElement()],
    ["pause", makeElement()],
    ["toggle-click-mode", makeElement()],
    ["entrainment-toggle", makeElement()],
    ["trigger-crown", makeElement()],
    ["add-berm", makeElement()],
    ["restart", makeElement()],
    ["mu-slider", makeElement()],
    ["mu-val", makeElement()],
    ["xi-slider", makeElement()],
    ["xi-val", makeElement()],
    ["slab-slider", makeElement()],
    ["slab-val", makeElement()],
  ]);
  return {
    tabs,
    byId,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: () => tabs,
  };
}

describe("syncControls", () => {
  // Updates preset copy, aria-selected tab state, pause button, click mode, and entrainment toggle.
  it("syncs preset copy tab aria-selected pause label click mode and checkbox", () => {
    const doc = makeFakeDoc();
    syncControls(doc, { preset: "berm", clickMode: "berm", entrainment: true }, true);

    assert.equal(doc.byId.get("scene-title").textContent, PRESET_INFO.berm.title);
    assert.equal(doc.byId.get("pause").textContent, "Resume");
    assert.equal(doc.byId.get("toggle-click-mode").textContent, "Click mode: Place deflection berm");
    assert.equal(doc.byId.get("entrainment-toggle").checked, true);
    assert.equal(doc.tabs[2].getAttribute("aria-selected"), "true");
    assert.equal(doc.tabs[0].getAttribute("aria-selected"), "false");

    syncControls(doc, { preset: "dry", clickMode: "slab", entrainment: false }, false);
    assert.equal(doc.byId.get("pause").textContent, "Pause");
    assert.equal(doc.byId.get("toggle-click-mode").textContent, "Click mode: Trigger slab release");
    assert.equal(doc.byId.get("entrainment-toggle").checked, false);
  });
});

describe("syncInputs", () => {
  // Formats slider values and numeric readouts for mu, xi, and slab thickness.
  it("writes mu xi and slab slider positions and display labels", () => {
    const doc = makeFakeDoc();
    syncInputs(doc, { mu: 0.155, xi: 2000, slab: 2.6 });

    assert.equal(doc.byId.get("mu-slider").value, "0.155");
    assert.equal(doc.byId.get("mu-val").textContent, "0.155");
    assert.equal(doc.byId.get("xi-slider").value, "2000");
    assert.equal(doc.byId.get("xi-val").textContent, "2000 m/s²");
    assert.equal(doc.byId.get("slab-slider").value, "2.6");
    assert.equal(doc.byId.get("slab-val").textContent, "2.6 m");
  });
});

describe("bindControls", () => {
  // Dispatches every tab, action button, slider, and checkbox event to the matching handler.
  it("wires preset tabs action buttons sliders and entrainment checkbox", () => {
    const doc = makeFakeDoc();
    let selectedPreset = "";
    let triggerCount = 0;
    let bermCount = 0;
    let clickToggleCount = 0;
    let pauseToggleCount = 0;
    let restartCount = 0;
    let muValue = 0;
    let xiValue = 0;
    let slabValue = 0;
    let entrainmentValue = true;

    bindControls(doc, {
      onPreset: (p) => {
        selectedPreset = p;
      },
      onTriggerCrown: () => {
        triggerCount += 1;
      },
      onAddBerm: () => {
        bermCount += 1;
      },
      onToggleClickMode: () => {
        clickToggleCount += 1;
      },
      onTogglePause: () => {
        pauseToggleCount += 1;
      },
      onRestart: () => {
        restartCount += 1;
      },
      onMu: (v) => {
        muValue = v;
      },
      onXi: (v) => {
        xiValue = v;
      },
      onSlab: (v) => {
        slabValue = v;
      },
      onEntrainment: (v) => {
        entrainmentValue = v;
      },
    });

    doc.tabs[1].fire("click");
    doc.byId.get("trigger-crown").fire("click");
    doc.byId.get("add-berm").fire("click");
    doc.byId.get("toggle-click-mode").fire("click");
    doc.byId.get("pause").fire("click");
    doc.byId.get("restart").fire("click");
    doc.byId.get("mu-slider").fire("input", { target: { value: "0.35" } });
    doc.byId.get("xi-slider").fire("input", { target: { value: "900" } });
    doc.byId.get("slab-slider").fire("input", { target: { value: "3.2" } });
    doc.byId.get("entrainment-toggle").fire("change", { target: { checked: false } });

    assert.equal(selectedPreset, "wet");
    assert.equal(triggerCount, 1);
    assert.equal(bermCount, 1);
    assert.equal(clickToggleCount, 1);
    assert.equal(pauseToggleCount, 1);
    assert.equal(restartCount, 1);
    assert.equal(muValue, 0.35);
    assert.equal(xiValue, 900);
    assert.equal(slabValue, 3.2);
    assert.equal(entrainmentValue, false);
  });
});
