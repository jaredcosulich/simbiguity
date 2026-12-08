import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { airLabels, bindControls, controlStates, syncAirSliders, syncControls } from "./controls.js";
import { LIQUID_SLUGS, SCENE_SLUGS } from "./state.js";

function fakeDoc() {
  const byId = {};
  const listeners = {};
  const makeEl = (id, extra = {}) => {
    const el = {
      id,
      textContent: "",
      value: "",
      hidden: false,
      attrs: {},
      dataset: {},
      setAttribute(k, v) { this.attrs[k] = v; },
      addEventListener(type, fn) { (listeners[`${id}:${type}`] ??= []).push(fn); },
      ...extra,
    };
    byId[id] = el;
    return el;
  };
  for (const id of [
    "scene-title", "scene-blurb", "scene-caption", "plaster-labels",
    "speed", "pause", "drip-now", "restart",
    "temp-slider", "rh-slider", "temp-val", "rh-val",
  ]) {
    makeEl(id);
  }
  const sceneBtns = SCENE_SLUGS.map((scene) => makeEl(`tab-${scene}`, { dataset: { scene } }));
  const liquidBtns = LIQUID_SLUGS.map((liquid) => makeEl(`liq-${liquid}`, { dataset: { liquid } }));
  const doc = {
    getElementById: (id) => byId[id],
    querySelectorAll: (q) => (q === "[data-scene]" ? sceneBtns : liquidBtns),
  };
  return { doc, byId, sceneBtns, liquidBtns, listeners };
}

describe("controlStates", () => {
  // Selects only the active scene tab, presses only the active liquid, and toggles pause text.
  it("computes active tab pressed liquid and pause button label", () => {
    const ui = controlStates({ scene: "plaster", liquid: "water", speed: 60 }, true);
    assert.deepEqual(ui.scenes, { paper: false, cloth: false, glass: false, plaster: true });
    assert.deepEqual(ui.liquids, { water: true, tea: false, coffee: false, ink: false });
    assert.equal(ui.showPlasterLabels, true);
    assert.equal(ui.speedValue, "60");
    assert.equal(ui.pauseLabel, "Resume");
  });

  // Unpaused cloth scene hides plaster labels and shows Pause.
  it("hides plaster labels on non plaster scenes", () => {
    const ui = controlStates({ scene: "cloth", liquid: "tea", speed: 30 }, false);
    assert.equal(ui.showPlasterLabels, false);
    assert.equal(ui.pauseLabel, "Pause");
  });
});

describe("airLabels", () => {
  // Rounds fractional temperature and humidity readings cleanly for slider labels.
  it("rounds temperature and relative humidity labels", () => {
    assert.deepEqual(airLabels(21.6, 40.4), {
      tempValue: "22",
      rhValue: "40",
      tempText: "22 °C",
      rhText: "40 %",
    });
  });
});

describe("syncControls", () => {
  // Applies aria attributes, headings, plaster label visibility, speed and pause label to DOM.
  it("synchronizes tabs liquid buttons and headings in DOM", () => {
    const { doc, byId, sceneBtns, liquidBtns } = fakeDoc();
    syncControls(doc, { scene: "paper", liquid: "ink", speed: 10 }, false);
    assert.deepEqual(sceneBtns.map((b) => b.attrs["aria-selected"]), ["true", "false", "false", "false"]);
    assert.deepEqual(liquidBtns.map((b) => b.attrs["aria-pressed"]), ["false", "false", "false", "true"]);
    assert.equal(byId["plaster-labels"].hidden, true);
    assert.equal(byId["speed"].value, "10");
    assert.equal(byId["pause"].textContent, "Pause");
  });
});

describe("syncAirSliders", () => {
  // Updates both slider values and their readout spans.
  it("writes rounded temperature and humidity to sliders and spans", () => {
    const { doc, byId } = fakeDoc();
    syncAirSliders(doc, 28.2, 24.8);
    assert.equal(byId["temp-slider"].value, "28");
    assert.equal(byId["rh-slider"].value, "25");
    assert.equal(byId["temp-val"].textContent, "28 °C");
    assert.equal(byId["rh-val"].textContent, "25 %");
  });
});

describe("bindControls", () => {
  // Clicking controls and sliding air inputs dispatches the corresponding handler callbacks.
  it("routes every control event to its callback", () => {
    const { doc, byId, listeners } = fakeDoc();
    const events = [];
    bindControls(doc, {
      onScene: (s) => events.push(["scene", s]),
      onLiquid: (l) => events.push(["liquid", l]),
      onDripCentre: () => events.push(["drip"]),
      onSpeed: (v) => events.push(["speed", v]),
      onTogglePause: () => events.push(["pause"]),
      onRestart: () => events.push(["restart"]),
      onAir: (t, rh) => events.push(["air", t, rh]),
    });

    listeners["tab-paper:click"][0]();
    listeners["liq-coffee:click"][0]();
    listeners["drip-now:click"][0]();
    byId["speed"].value = "60";
    listeners["speed:change"][0]();
    listeners["pause:click"][0]();
    listeners["restart:click"][0]();
    byId["temp-slider"].value = "30";
    byId["rh-slider"].value = "20";
    listeners["temp-slider:input"][0]();

    assert.deepEqual(events, [
      ["scene", "paper"],
      ["liquid", "coffee"],
      ["drip"],
      ["speed", 60],
      ["pause"],
      ["restart"],
      ["air", 30, 20],
    ]);
    assert.equal(byId["temp-val"].textContent, "30 °C");
    assert.equal(byId["rh-val"].textContent, "20 %");
  });
});
