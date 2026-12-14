import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, syncControls } from "./controls.js";
import { defaultSceneState } from "./state.js";

function makeFakeElement(dataset = {}) {
  const listeners = new Map();
  const attrs = new Map();
  return {
    dataset,
    textContent: "",
    value: "",
    style: {},
    setAttribute: (k, v) => attrs.set(k, v),
    getAttribute: (k) => attrs.get(k),
    addEventListener: (ev, fn) => listeners.set(ev, fn),
    trigger: (ev, payload = {}) => listeners.get(ev)?.(payload),
  };
}

function makeFakeDoc() {
  const byId = new Map([
    ["scene-title", makeFakeElement()],
    ["scene-blurb", makeFakeElement()],
    ["scene-hint", makeFakeElement()],
    ["age-slider", makeFakeElement()],
    ["age-val", makeFakeElement()],
    ["doy-slider", makeFakeElement()],
    ["doy-val", makeFakeElement()],
    ["temp-slider", makeFakeElement()],
    ["temp-val", makeFakeElement()],
    ["hour-slider", makeFakeElement()],
    ["hour-val", makeFakeElement()],
    ["wind-slider", makeFakeElement()],
    ["wind-val", makeFakeElement()],
    ["grow-toggle", makeFakeElement()],
    ["step-year", makeFakeElement()],
    ["reset-seedling", makeFakeElement()],
    ["fall-controls", makeFakeElement()],
    ["fall-trajectory-card", makeFakeElement()],
    ["fall-readout-rows", makeFakeElement()],
  ]);
  const tabs = [
    makeFakeElement({ scene: "field-oak" }),
    makeFakeElement({ scene: "autumn-maple" }),
    makeFakeElement({ scene: "autumn-fall" }),
  ];
  const speciesBtns = [
    makeFakeElement({ species: "oak" }),
    makeFakeElement({ species: "maple" }),
  ];
  const compBtns = [
    makeFakeElement({ comp: "alone" }),
    makeFakeElement({ comp: "stand" }),
  ];
  const seasonBtns = [
    makeFakeElement({ seasonDoy: "286", seasonTemp: "8" }),
  ];
  const windBtns = [
    makeFakeElement({ wind: "0" }),
    makeFakeElement({ wind: "24" }),
  ];
  const fallModeBtns = [
    makeFakeElement({ fallMode: "mixed" }),
    makeFakeElement({ fallMode: "compare" }),
  ];
  const probeBtns = [
    makeFakeElement({ probe: "compare" }),
    makeFakeElement({ probe: "samara" }),
  ];

  return {
    byId,
    tabs,
    speciesBtns,
    compBtns,
    seasonBtns,
    windBtns,
    fallModeBtns,
    probeBtns,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => {
      if (sel === ".tabs button[data-scene]") return tabs;
      if (sel === "[data-species]") return speciesBtns;
      if (sel === "[data-comp]") return compBtns;
      if (sel === "[data-season-doy]") return seasonBtns;
      if (sel === "[data-wind]") return windBtns;
      if (sel === "[data-fall-mode]") return fallModeBtns;
      if (sel === "[data-probe]") return probeBtns;
      return [];
    },
  };
}

describe("syncControls", () => {
  // Reflects active scene, species, competition, sliders, formatted values, and growth toggle label in DOM.
  it("synchronizes tab states slider values and grow button label", () => {
    const doc = makeFakeDoc();
    const state = defaultSceneState("autumn-maple");
    syncControls(doc, state, true);

    assert.equal(doc.tabs[0].getAttribute("aria-selected"), "false");
    assert.equal(doc.tabs[1].getAttribute("aria-selected"), "true");
    assert.equal(doc.speciesBtns[1].getAttribute("aria-pressed"), "true");
    assert.equal(doc.compBtns[0].getAttribute("aria-pressed"), "true");
    assert.equal(doc.byId.get("age-val").textContent, "42 yr");
    assert.equal(doc.byId.get("temp-val").textContent, "6.5 °C");
    assert.equal(doc.byId.get("hour-val").textContent, "16:00 UTC");
    assert.equal(doc.byId.get("wind-val").textContent, "0.0 m/s (still)");
    assert.equal(doc.windBtns[0].getAttribute("aria-pressed"), "true");
    assert.equal(doc.windBtns[1].getAttribute("aria-pressed"), "false");
    assert.equal(doc.byId.get("grow-toggle").textContent, "Pause growth");

    syncControls(doc, { ...state, wind: 24 }, false);
    assert.equal(doc.byId.get("wind-val").textContent, "24.0 m/s");
    assert.equal(doc.windBtns[1].getAttribute("aria-pressed"), "true");
    assert.equal(doc.byId.get("grow-toggle").textContent, "Animate growth");
    assert.equal(doc.byId.get("fall-controls").hidden, true);
    assert.equal(doc.byId.get("fall-trajectory-card").hidden, true);

    syncControls(doc, { ...defaultSceneState("autumn-fall"), fallMode: "compare", probeKind: "samara" }, false);
    assert.equal(doc.byId.get("fall-controls").hidden, false);
    assert.equal(doc.byId.get("fall-trajectory-card").hidden, false);
    assert.equal(doc.byId.get("fall-readout-rows").hidden, false);
    assert.equal(doc.fallModeBtns[1].getAttribute("aria-pressed"), "true");
    assert.equal(doc.probeBtns[1].getAttribute("aria-pressed"), "true");
  });
});

describe("bindControls", () => {
  // Wires button clicks and slider input events to the corresponding handler callbacks.
  it("dispatches scene species competition season and slider handlers", () => {
    const doc = makeFakeDoc();
    const calls = [];
    bindControls(doc, {
      onScene: (v) => calls.push(["scene", v]),
      onSpecies: (v) => calls.push(["species", v]),
      onCompetition: (v) => calls.push(["comp", v]),
      onSeasonPreset: (d, t) => calls.push(["season", d, t]),
      onStepYear: () => calls.push(["step"]),
      onToggleGrow: () => calls.push(["toggle"]),
      onResetSeedling: () => calls.push(["reset"]),
      onAge: (v) => calls.push(["age", v]),
      onDoy: (v) => calls.push(["doy", v]),
      onTemp: (v) => calls.push(["temp", v]),
      onHour: (v) => calls.push(["hour", v]),
      onWind: (v) => calls.push(["wind", v]),
      onFallMode: (v) => calls.push(["fallMode", v]),
      onDropSingle: (v) => calls.push(["probe", v]),
    });

    doc.tabs[1].trigger("click");
    doc.speciesBtns[1].trigger("click");
    doc.compBtns[1].trigger("click");
    doc.seasonBtns[0].trigger("click");
    doc.byId.get("step-year").trigger("click");
    doc.byId.get("grow-toggle").trigger("click");
    doc.byId.get("reset-seedling").trigger("click");
    doc.byId.get("age-slider").trigger("input", { target: { value: "25" } });
    doc.byId.get("doy-slider").trigger("input", { target: { value: "200" } });
    doc.byId.get("temp-slider").trigger("input", { target: { value: "12.5" } });
    doc.byId.get("hour-slider").trigger("input", { target: { value: "15.5" } });
    doc.byId.get("wind-slider").trigger("input", { target: { value: "12" } });
    doc.windBtns[1].trigger("click");
    doc.fallModeBtns[1].trigger("click");
    doc.probeBtns[1].trigger("click");

    assert.deepEqual(calls, [
      ["scene", "autumn-maple"],
      ["species", "maple"],
      ["comp", "stand"],
      ["season", 286, 8],
      ["step"],
      ["toggle"],
      ["reset"],
      ["age", 25],
      ["doy", 200],
      ["temp", 12.5],
      ["hour", 15.5],
      ["wind", 12],
      ["wind", 24],
      ["fallMode", "compare"],
      ["probe", "samara"],
    ]);
  });
});
