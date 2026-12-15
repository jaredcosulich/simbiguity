import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, syncControls, syncInputs } from "./controls.js";
import { stateFromHash } from "./state.js";

function makeFakeDoc() {
  const byId = new Map();
  const makeEl = (id, extra = {}) => {
    const listeners = new Map();
    const attrs = new Map();
    const el = {
      id,
      value: "",
      textContent: "",
      hidden: false,
      dataset: {},
      addEventListener(type, fn) {
        listeners.set(type, fn);
      },
      dispatch(type, event = { target: el }) {
        listeners.get(type)?.(event);
      },
      setAttribute(k, v) {
        attrs.set(k, v);
      },
      getAttribute(k) {
        return attrs.get(k);
      },
      ...extra,
    };
    byId.set(id, el);
    return el;
  };

  const tabs = ["turnover", "black-ice", "snow-flood", "safe-load", "polar-sea"].map((p) => {
    const el = makeEl(`tab-${p}`, { dataset: { preset: p } });
    return el;
  });

  const ids = [
    "step-days",
    "pause",
    "restart",
    "offshore-burst",
    "onshore-burst",
    "temp-slider",
    "wind-slider",
    "snow-slider",
    "salinity-slider",
    "thickness-slider",
    "speed-slider",
    "load-select",
    "scene-title",
    "scene-blurb",
    "scene-caption",
    "chart-title",
    "pack-wind-actions",
    "temp-val",
    "wind-val",
    "snow-val",
    "salinity-val",
    "thickness-val",
    "speed-val",
  ];
  for (const id of ids) makeEl(id);

  return {
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => (sel === "[data-preset]" ? tabs : []),
    tabs,
  };
}

describe("bindControls", () => {
  // Wires preset tabs, buttons, sliders, and load selector to the matching handler callbacks.
  it("dispatches preset button slider and load events to handlers", () => {
    const doc = makeFakeDoc();
    const seen = [];
    bindControls(doc, {
      onPreset: (p) => seen.push(["preset", p]),
      onStepDays: (d) => seen.push(["step", d]),
      onTogglePause: () => seen.push(["pause"]),
      onRestart: () => seen.push(["restart"]),
      onWindDirection: (w) => seen.push(["windDir", w]),
      onTemp: (v) => seen.push(["temp", v]),
      onWind: (v) => seen.push(["wind", v]),
      onSnow: (v) => seen.push(["snow", v]),
      onSalinity: (v) => seen.push(["salinity", v]),
      onThickness: (v) => seen.push(["thickness", v]),
      onSpeed: (v) => seen.push(["speed", v]),
      onLoad: (v) => seen.push(["load", v]),
    });

    doc.tabs[4].dispatch("click");
    doc.getElementById("step-days").dispatch("click");
    doc.getElementById("pause").dispatch("click");
    doc.getElementById("restart").dispatch("click");
    doc.getElementById("offshore-burst").dispatch("click");
    doc.getElementById("onshore-burst").dispatch("click");
    doc.getElementById("temp-slider").dispatch("input", { target: { value: "-18" } });
    doc.getElementById("wind-slider").dispatch("input", { target: { value: "12" } });
    doc.getElementById("snow-slider").dispatch("input", { target: { value: "4" } });
    doc.getElementById("salinity-slider").dispatch("input", { target: { value: "35" } });
    doc.getElementById("thickness-slider").dispatch("input", { target: { value: "20" } });
    doc.getElementById("speed-slider").dispatch("input", { target: { value: "3" } });
    doc.getElementById("load-select").dispatch("change", { target: { value: "car" } });

    assert.equal(seen.length, 13);
    assert.equal(seen[0][1], doc.tabs[4].dataset.preset);
    assert.deepEqual(seen.slice(1, 6), [
      ["step", 3.0],
      ["pause"],
      ["restart"],
      ["windDir", -14.0],
      ["windDir", 14.0],
    ]);
    assert.deepEqual(seen.slice(6), [
      ["temp", -18],
      ["wind", 12],
      ["snow", 4],
      ["salinity", 35],
      ["thickness", 20],
      ["speed", 3],
      ["load", "car"],
    ]);
  });
});

describe("syncControls", () => {
  // Highlights active preset tab, toggles pause label, and shows polar wind buttons only in polar mode.
  it("syncs aria-selected pause text and polar wind action visibility", () => {
    const doc = makeFakeDoc();
    syncControls(doc, stateFromHash("#preset=black-ice"), false);
    assert.equal(doc.tabs[1].getAttribute("aria-selected"), "true");
    assert.equal(doc.tabs[4].getAttribute("aria-selected"), "false");
    assert.equal(doc.getElementById("pause").textContent, "Pause");
    assert.equal(doc.getElementById("pack-wind-actions").hidden, true);

    syncControls(doc, stateFromHash("#preset=polar-sea"), true);
    assert.equal(doc.tabs[4].getAttribute("aria-selected"), "true");
    assert.equal(doc.getElementById("pause").textContent, "Resume");
    assert.equal(doc.getElementById("pack-wind-actions").hidden, false);
  });
});

describe("syncInputs", () => {
  // Formats slider values and live directional wind and thickness labels.
  it("formats slider values directional wind labels and live thickness", () => {
    const doc = makeFakeDoc();
    syncInputs(doc, stateFromHash("#preset=polar-sea&wind=-10&speed=2"), 24.6);
    assert.equal(doc.getElementById("temp-val").textContent, "-18.0 °C");
    assert.equal(doc.getElementById("wind-val").textContent, "-10.0 m/s (offshore)");
    assert.equal(doc.getElementById("salinity-val").textContent, "35.0 psu");
    assert.equal(doc.getElementById("thickness-val").textContent, "24.6 cm");
    assert.equal(doc.getElementById("speed-val").textContent, "2.0×");
  });
});
