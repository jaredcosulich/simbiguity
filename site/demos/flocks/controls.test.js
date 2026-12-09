import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, controlStates, syncControls } from "./controls.js";

function makeFakeDoc() {
  const elements = new Map();
  const makeEl = (id, extra = {}) => {
    const listeners = new Map();
    const attrs = new Map();
    const el = {
      id,
      textContent: "",
      innerHTML: "",
      hidden: false,
      value: "0",
      max: "1.5",
      dataset: {},
      setAttribute: (k, v) => attrs.set(k, v),
      getAttribute: (k) => attrs.get(k),
      addEventListener: (ev, fn) => listeners.set(ev, fn),
      trigger: (ev) => listeners.get(ev)?.(),
      ...extra,
    };
    elements.set(id, el);
    return el;
  };

  for (const id of [
    "scene-title",
    "scene-blurb",
    "scene-hint",
    "predator-controls",
    "pred-pursue",
    "pred-steer",
    "pred-off",
    "pause",
    "restart",
    "noise-wrap",
    "noise-slider",
    "noise-val",
    "wind-wrap",
    "wind-slider",
    "wind-val",
    "plot-title",
    "plot-caption",
    "legend-first",
    "legend-second",
  ]) {
    makeEl(id);
  }

  const tabs = ["murmuration", "sardines", "vicsek", "single"].map((scene) =>
    makeEl(`tab-${scene}`, { dataset: { scene } }),
  );

  return {
    getElementById: (id) => elements.get(id),
    querySelectorAll: (sel) => (sel.includes("data-scene") ? tabs : []),
    tabs,
  };
}

describe("controlStates", () => {
  // Murmuration shows predator controls and wind slider with pursue pressed by default.
  it("enables predator and wind controls for murmuration", () => {
    const view = controlStates(
      { scene: "murmuration", noise: 0.14, wind: 0.45 },
      { paused: false, predatorActive: true, steerMode: false },
    );
    assert.equal(view.scenes.murmuration, true);
    assert.equal(view.scenes.sardines, false);
    assert.equal(view.showPredator, true);
    assert.equal(view.showWind, true);
    assert.equal(view.showNoise, true);
    assert.equal(view.predPursuePressed, true);
    assert.equal(view.predSteerPressed, false);
    assert.equal(view.predOffPressed, false);
    assert.equal(view.pauseLabel, "Pause");
    assert.equal(view.windText, "0.45×");
  });

  // Vicsek hides predator and wind controls and expands angular noise slider to 2 pi.
  it("configures vicsek noise range and hides predator and wind", () => {
    const view = controlStates(
      { scene: "vicsek", noise: 3.14, wind: 0 },
      { paused: true, predatorActive: false, steerMode: false },
    );
    assert.equal(view.showPredator, false);
    assert.equal(view.showWind, false);
    assert.equal(view.showNoise, true);
    assert.equal(view.noiseMax, "6.283");
    assert.equal(view.noiseText, "3.14 rad");
    assert.equal(view.plotTitle, "Order parameter φ(η)");
    assert.equal(view.plotCaption, "η: 0 → 2π");
    assert.equal(view.pauseLabel, "Resume");
  });

  // Single bird scene hides predator, wind and noise controls altogether.
  it("hides predator wind and noise for single bird scene", () => {
    const view = controlStates(
      { scene: "single", noise: 0, wind: 0 },
      { paused: false, predatorActive: false, steerMode: false },
    );
    assert.equal(view.showPredator, false);
    assert.equal(view.showWind, false);
    assert.equal(view.showNoise, false);
  });
});

describe("syncControls", () => {
  // Syncing updates aria attributes, visibility flags, slider limits and labels in the DOM.
  it("writes aria states visibility and labels into document elements", () => {
    const doc = makeFakeDoc();
    syncControls(
      doc,
      { scene: "sardines", noise: 0.08, wind: 0 },
      { paused: false, predatorActive: true, steerMode: true },
    );
    assert.equal(doc.getElementById("predator-controls").hidden, false);
    assert.equal(doc.getElementById("wind-wrap").hidden, true);
    assert.equal(doc.getElementById("pred-steer").getAttribute("aria-pressed"), "true");
    assert.equal(doc.getElementById("pred-pursue").getAttribute("aria-pressed"), "false");
    assert.equal(doc.tabs[1].getAttribute("aria-selected"), "true");
    assert.equal(doc.tabs[0].getAttribute("aria-selected"), "false");
  });
});

describe("bindControls", () => {
  // Clicking buttons and dragging sliders forwards typed values to every handler.
  it("dispatches scene predator pause restart and slider callbacks", () => {
    const doc = makeFakeDoc();
    const events = [];
    bindControls(doc, {
      onScene: (s) => events.push(["scene", s]),
      onPredPursue: () => events.push(["pursue"]),
      onPredSteer: () => events.push(["steer"]),
      onPredOff: () => events.push(["off"]),
      onTogglePause: () => events.push(["pause"]),
      onRestart: () => events.push(["restart"]),
      onNoise: (v) => events.push(["noise", v]),
      onWind: (v) => events.push(["wind", v]),
    });

    doc.tabs[2].trigger("click");
    doc.getElementById("pred-pursue").trigger("click");
    doc.getElementById("pred-steer").trigger("click");
    doc.getElementById("pred-off").trigger("click");
    doc.getElementById("pause").trigger("click");
    doc.getElementById("restart").trigger("click");
    doc.getElementById("noise-slider").value = "2.5";
    doc.getElementById("noise-slider").trigger("input");
    doc.getElementById("wind-slider").value = "1.2";
    doc.getElementById("wind-slider").trigger("input");

    assert.deepEqual(events, [
      ["scene", "vicsek"],
      ["pursue"],
      ["steer"],
      ["off"],
      ["pause"],
      ["restart"],
      ["noise", 2.5],
      ["wind", 1.2],
    ]);
  });
});
