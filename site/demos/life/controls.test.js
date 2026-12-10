import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindControls,
  controlStates,
  LV_PRESETS,
  lvPresetValues,
  parentOptions,
  syncControls,
} from "./controls.js";
import { defaultSceneState } from "./state.js";

function makeFakeDoc() {
  const elements = new Map();
  const makeEl = (id, extra = {}) => {
    const listeners = new Map();
    const attrs = new Map();
    const labelChild = { textContent: "" };
    const el = {
      id,
      textContent: "",
      innerHTML: "",
      hidden: false,
      value: "0",
      dataset: {},
      setAttribute: (k, v) => attrs.set(k, v),
      getAttribute: (k) => attrs.get(k),
      querySelector: () => labelChild,
      labelChild,
      addEventListener: (ev, fn) => listeners.set(ev, fn),
      trigger: (ev, eventObj) => listeners.get(ev)?.(eventObj ?? { target: el }),
      ...extra,
    };
    elements.set(id, el);
    return el;
  };

  for (const id of [
    "scene-title",
    "scene-blurb",
    "primary-plot-title",
    "primary-plot-caption",
    "primary-legend-a",
    "primary-legend-b",
    "primary-legend-c",
    "secondary-plot-title",
    "secondary-plot-caption",
    "secondary-legend-a",
    "secondary-legend-b",
    "controls-cycles",
    "controls-garden",
    "controls-cross",
    "slider-prey",
    "val-prey",
    "slider-predators",
    "val-predators",
    "slider-aphids",
    "val-aphids",
    "slider-ladybirds",
    "val-ladybirds",
    "slider-birds",
    "val-birds",
    "mendel-mode-row",
    "select-parent-a",
    "select-parent-b",
    "parent-a-wrap",
    "parent-b-wrap",
    "batch-20",
    "batch-1000",
    "new-seed",
  ]) {
    makeEl(id);
  }

  const tabs = ["cycles", "garden", "vines", "mendel"].map((scene) =>
    makeEl(`tab-${scene}`, { dataset: { scene } }),
  );
  const lvPresets = ["classic", "small", "equilibrium"].map((lvPreset) =>
    makeEl(`lv-${lvPreset}`, { dataset: { lvPreset } }),
  );
  const gardenPresets = ["balanced", "alt", "collapse", "overdose"].map((gardenPreset) =>
    makeEl(`gp-${gardenPreset}`, { dataset: { gardenPreset } }),
  );
  const mendelModes = ["3", "1", "2"].map((mendelMode) =>
    makeEl(`mm-${mendelMode}`, { dataset: { mendelMode } }),
  );

  const selectorMap = {
    "#primary-legend-a .lbl": elements.get("primary-legend-a").labelChild,
    "#primary-legend-b .lbl": elements.get("primary-legend-b").labelChild,
    "#secondary-legend-a .lbl": elements.get("secondary-legend-a").labelChild,
    "#secondary-legend-b .lbl": elements.get("secondary-legend-b").labelChild,
  };

  return {
    getElementById: (id) => elements.get(id),
    querySelector: (sel) => selectorMap[sel],
    querySelectorAll: (sel) => {
      if (sel.includes("data-scene")) return tabs;
      if (sel.includes("data-lv-preset")) return lvPresets;
      if (sel.includes("data-garden-preset")) return gardenPresets;
      if (sel.includes("data-mendel-mode")) return mendelModes;
      return [];
    },
    tabs,
    lvPresets,
    gardenPresets,
    mendelModes,
  };
}

describe("lvPresetValues", () => {
  // Known Lotka-Volterra preset keys return their exact coordinates and unknown keys fall back to classic.
  it("resolves known presets and falls back to classic", () => {
    assert.deepEqual(lvPresetValues("equilibrium"), LV_PRESETS.equilibrium);
    assert.deepEqual(lvPresetValues("small"), LV_PRESETS.small);
    assert.deepEqual(lvPresetValues("missing"), LV_PRESETS.classic);
  });
});

describe("parentOptions", () => {
  // Vines mode returns crimson-pink-blue options while Mendel mode returns round-wrinkled options.
  it("returns distinct genotype option sets for vines and mendel", () => {
    const vines = parentOptions(true);
    assert.equal(vines.length, 3);
    assert.ok(vines[2][1].includes("cerulean blue"));

    const mendel = parentOptions(false);
    assert.equal(mendel.length, 3);
    assert.ok(mendel[2][1].includes("wrinkled"));
  });
});

describe("controlStates", () => {
  // Each scene computes the right panel visibility, legend visibility, and parent selector state.
  it("computes visibility flags and labels across all scenes", () => {
    const cycles = controlStates(defaultSceneState("cycles"));
    assert.equal(cycles.showCycles, true);
    assert.equal(cycles.showGarden, false);
    assert.equal(cycles.showCross, false);
    assert.equal(cycles.preyText, "6.00");

    const garden = controlStates({ ...defaultSceneState("garden"), preset: "collapse" });
    assert.equal(garden.showGarden, true);
    assert.equal(garden.gardenPressed.collapse, true);
    assert.equal(garden.gardenPressed.balanced, false);

    const vines = controlStates({ ...defaultSceneState("vines"), count: 1000 });
    assert.equal(vines.showCross, true);
    assert.equal(vines.showMendelModes, false);
    assert.equal(vines.hideParents, false);
    assert.equal(vines.batch1000Pressed, true);

    const mendel = controlStates(defaultSceneState("mendel"));
    assert.equal(mendel.showMendelModes, true);
    assert.equal(mendel.hideParents, true);
  });
});

describe("syncControls", () => {
  // Syncing updates aria attributes, legend visibility, sliders, and parent selectors in the DOM.
  it("writes aria states visibility and labels for cycles garden and mendel", () => {
    const doc = makeFakeDoc();

    syncControls(doc, defaultSceneState("cycles"));
    assert.equal(doc.getElementById("controls-cycles").hidden, false);
    assert.equal(doc.getElementById("primary-legend-c").hidden, true);
    assert.equal(doc.getElementById("val-prey").textContent, "6.00");

    syncControls(doc, { ...defaultSceneState("garden"), preset: "alt", aphids: 740, ladybirds: 44, birds: 5 });
    assert.equal(doc.getElementById("controls-garden").hidden, false);
    assert.equal(doc.getElementById("primary-legend-c").hidden, false);
    assert.equal(doc.getElementById("val-aphids").textContent, "740");
    assert.equal(doc.gardenPresets[1].getAttribute("aria-pressed"), "true");

    syncControls(doc, { ...defaultSceneState("mendel"), crossMode: 1, count: 1000 });
    assert.equal(doc.getElementById("controls-cross").hidden, false);
    assert.equal(doc.getElementById("mendel-mode-row").hidden, false);
    assert.equal(doc.getElementById("parent-a-wrap").hidden, false);
    assert.equal(doc.getElementById("batch-1000").getAttribute("aria-pressed"), "true");
    assert.equal(doc.mendelModes[1].getAttribute("aria-pressed"), "true");
  });
});

describe("bindControls", () => {
  // Clicking buttons, changing selects, and dragging sliders invokes every handler with typed payloads.
  it("dispatches all tab preset slider select and batch callbacks", () => {
    const doc = makeFakeDoc();
    const events = [];
    bindControls(doc, {
      onScene: (s) => events.push(["scene", s]),
      onLvPreset: (p) => events.push(["lv", p]),
      onPrey: (v) => events.push(["prey", v]),
      onPredators: (v) => events.push(["pred", v]),
      onGardenPreset: (p) => events.push(["garden", p]),
      onGardenSlider: (k, v) => events.push(["gslider", k, v]),
      onMendelMode: (m) => events.push(["mode", m]),
      onParentA: (v) => events.push(["pa", v]),
      onParentB: (v) => events.push(["pb", v]),
      onBatchCount: (n) => events.push(["batch", n]),
      onNewSeed: () => events.push(["seed"]),
    });

    doc.tabs[1].trigger("click");
    doc.lvPresets[2].trigger("click");
    doc.getElementById("slider-prey").value = "5.5";
    doc.getElementById("slider-prey").trigger("input");
    doc.getElementById("slider-predators").value = "2.2";
    doc.getElementById("slider-predators").trigger("input");
    doc.gardenPresets[2].trigger("click");
    doc.getElementById("slider-aphids").value = "800";
    doc.getElementById("slider-aphids").trigger("input");
    doc.getElementById("slider-ladybirds").value = "40";
    doc.getElementById("slider-ladybirds").trigger("input");
    doc.getElementById("slider-birds").value = "6";
    doc.getElementById("slider-birds").trigger("input");
    doc.mendelModes[2].trigger("click");
    doc.getElementById("select-parent-a").value = "2";
    doc.getElementById("select-parent-a").trigger("change");
    doc.getElementById("select-parent-b").value = "0";
    doc.getElementById("select-parent-b").trigger("change");
    doc.getElementById("batch-20").trigger("click");
    doc.getElementById("batch-1000").trigger("click");
    doc.getElementById("new-seed").trigger("click");

    assert.deepEqual(events, [
      ["scene", "garden"],
      ["lv", "equilibrium"],
      ["prey", 5.5],
      ["pred", 2.2],
      ["garden", "collapse"],
      ["gslider", "aphids", 800],
      ["gslider", "ladybirds", 40],
      ["gslider", "birds", 6],
      ["mode", 2],
      ["pa", 2],
      ["pb", 0],
      ["batch", 20],
      ["batch", 1000],
      ["seed"],
    ]);
  });
});
