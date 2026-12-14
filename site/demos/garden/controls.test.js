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
    ["drought-slider", makeFakeElement()],
    ["drought-val", makeFakeElement()],
    ["water-left", makeFakeElement()],
    ["water-right", makeFakeElement()],
    ["water-even", makeFakeElement()],
    ["step-roots", makeFakeElement()],
    ["reset-roots", makeFakeElement()],
    ["cut-trunk-btn", makeFakeElement()],
    ["garden-stage", makeFakeElement()],
    ["trunk-stage", makeFakeElement()],
    ["trunk-hint", makeFakeElement()],
    ["drought-start-slider", makeFakeElement()],
    ["drought-start-val", makeFakeElement()],
    ["drought-sev-slider", makeFakeElement()],
    ["drought-sev-val", makeFakeElement()],
    ["sample-shift-slider", makeFakeElement()],
    ["sample-shift-val", makeFakeElement()],
    ["rings-chart-title", makeFakeElement()],
    ["rings-chart-subtitle", makeFakeElement()],
  ]);
  const tabs = [
    makeFakeElement({ scene: "field-oak" }),
    makeFakeElement({ scene: "autumn-maple" }),
    makeFakeElement({ scene: "autumn-fall" }),
    makeFakeElement({ scene: "cut-trunk" }),
  ];
  const trunkViewBtns = [
    makeFakeElement({ trunkView: "end-grain" }),
    makeFakeElement({ trunkView: "cross-date" }),
  ];
  const trunkSpeciesBtns = [
    makeFakeElement({ trunkSpecies: "oak" }),
    makeFakeElement({ trunkSpecies: "pine" }),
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
    trunkViewBtns,
    trunkSpeciesBtns,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => {
      if (sel === ".tabs button[data-scene]") return tabs;
      if (sel === "[data-species]") return speciesBtns;
      if (sel === "[data-comp]") return compBtns;
      if (sel === "[data-season-doy]") return seasonBtns;
      if (sel === "[data-wind]") return windBtns;
      if (sel === "[data-fall-mode]") return fallModeBtns;
      if (sel === "[data-probe]") return probeBtns;
      if (sel === "[data-trunk-view]") return trunkViewBtns;
      if (sel === "[data-trunk-species]") return trunkSpeciesBtns;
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

    syncControls(doc, { ...state, wind: 24, drought: 0.95 }, false);
    assert.equal(doc.byId.get("wind-val").textContent, "24.0 m/s");
    assert.equal(doc.windBtns[1].getAttribute("aria-pressed"), "true");
    assert.equal(doc.byId.get("grow-toggle").textContent, "Animate growth");
    assert.equal(doc.byId.get("drought-slider").value, "95");
    assert.equal(doc.byId.get("drought-val").textContent, "95% (wilted)");
    assert.equal(doc.byId.get("fall-controls").hidden, true);
    assert.equal(doc.byId.get("fall-trajectory-card").hidden, true);

    syncControls(doc, { ...defaultSceneState("autumn-fall"), fallMode: "compare", probeKind: "samara" }, false);
    assert.equal(doc.byId.get("fall-controls").hidden, false);
    assert.equal(doc.byId.get("fall-trajectory-card").hidden, false);
    assert.equal(doc.byId.get("fall-readout-rows").hidden, false);
    assert.equal(doc.fallModeBtns[1].getAttribute("aria-pressed"), "true");
    assert.equal(doc.probeBtns[1].getAttribute("aria-pressed"), "true");
  });

  // Toggles stage visibility and updates trunk sliders and chart labels when cut-trunk is active.
  it("synchronizes cut-trunk stage visibility sliders and chart titles", () => {
    const doc = makeFakeDoc();
    const state = {
      ...defaultSceneState("cut-trunk"),
      species: "pine",
      trunkView: "cross-date",
      droughtStart: 35,
      droughtSeverity: 0,
      sampleShift: 18,
    };
    syncControls(doc, state, false);
    assert.equal(doc.byId.get("garden-stage").hidden, true);
    assert.equal(doc.byId.get("trunk-stage").hidden, false);
    assert.equal(doc.trunkViewBtns[1].getAttribute("aria-pressed"), "true");
    assert.equal(doc.trunkSpeciesBtns[1].getAttribute("aria-pressed"), "true");
    assert.equal(doc.byId.get("drought-start-val").textContent, "Years 36–45");
    assert.equal(doc.byId.get("drought-sev-val").textContent, "0% (none)");
    assert.equal(doc.byId.get("sample-shift-val").textContent, "+18 yr");
    assert.ok(doc.byId.get("rings-chart-title").textContent.includes("Standardised"));

    syncControls(doc, { ...state, trunkView: "end-grain", droughtSeverity: 0.85 }, false);
    assert.equal(doc.byId.get("drought-sev-val").textContent, "85%");
    assert.ok(doc.byId.get("rings-chart-title").textContent.includes("Annual ring width"));
  });
});

function makeCallRecorder() {
  const entries = [];
  return {
    record: (...args) => entries.push(args),
    entries: () => entries.slice(),
  };
}

describe("bindControls", () => {
  // Wires button clicks and slider input events to the corresponding handler callbacks.
  it("dispatches scene species competition season and slider handlers", () => {
    const doc = makeFakeDoc();
    const rec = makeCallRecorder();
    bindControls(doc, {
      onScene: (v) => rec.record("scene", v),
      onSpecies: (v) => rec.record("species", v),
      onCompetition: (v) => rec.record("comp", v),
      onSeasonPreset: (d, t) => rec.record("season", d, t),
      onStepYear: () => rec.record("step"),
      onToggleGrow: () => rec.record("toggle"),
      onResetSeedling: () => rec.record("reset"),
      onAge: (v) => rec.record("age", v),
      onDoy: (v) => rec.record("doy", v),
      onTemp: (v) => rec.record("temp", v),
      onHour: (v) => rec.record("hour", v),
      onWind: (v) => rec.record("wind", v),
      onFallMode: (v) => rec.record("fallMode", v),
      onDropSingle: (v) => rec.record("probe", v),
      onDrought: (v) => rec.record("drought", v),
      onWaterSoil: (x, d, a) => rec.record("water", x, d, a),
      onStepRoots: (d) => rec.record("stepRoots", d),
      onResetRoots: () => rec.record("resetRoots"),
      onCutTrunk: () => rec.record("cutTrunk"),
      onTrunkView: (v) => rec.record("trunkView", v),
      onTrunkSpecies: (v) => rec.record("trunkSpecies", v),
      onDroughtStart: (v) => rec.record("droughtStart", v),
      onDroughtSeverity: (v) => rec.record("droughtSev", v),
      onSampleShift: (v) => rec.record("sampleShift", v),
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
    doc.byId.get("drought-slider").trigger("input", { target: { value: "80" } });
    doc.byId.get("water-left").trigger("click");
    doc.byId.get("water-right").trigger("click");
    doc.byId.get("water-even").trigger("click");
    doc.byId.get("step-roots").trigger("click");
    doc.byId.get("reset-roots").trigger("click");
    doc.byId.get("cut-trunk-btn").trigger("click");
    doc.trunkViewBtns[1].trigger("click");
    doc.trunkSpeciesBtns[1].trigger("click");
    doc.byId.get("drought-start-slider").trigger("input", { target: { value: "45" } });
    doc.byId.get("drought-sev-slider").trigger("input", { target: { value: "70" } });
    doc.byId.get("sample-shift-slider").trigger("input", { target: { value: "20" } });

    assert.deepEqual(rec.entries(), [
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
      ["drought", 0.8],
      ["water", 0.24, 0.34, 1.4],
      ["water", 0.76, 0.34, 1.4],
      ["drought", 0.0],
      ["stepRoots", 5.0],
      ["resetRoots"],
      ["cutTrunk"],
      ["trunkView", "cross-date"],
      ["trunkSpecies", "pine"],
      ["droughtStart", 45],
      ["droughtSev", 0.7],
      ["sampleShift", 20],
    ]);
  });
});
