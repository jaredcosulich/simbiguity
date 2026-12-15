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
    ...extra,
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    trigger(type, event = {}) {
      listeners.get(type)?.(event);
    },
    setAttribute(k, v) {
      attrs.set(k, v);
    },
    getAttribute(k) {
      return attrs.get(k);
    },
  };
}

describe("bindControls syncControls and syncInputs", () => {
  // Wires preset tabs, action buttons, and hydrology/PCO2 sliders to controller handlers.
  it("dispatches tab button and slider events to handlers", () => {
    const tabs = ["hillside", "well", "karst", "chamber"].map((p) =>
      makeElement({ dataset: { preset: p } }),
    );
    const ids = [
      "step-years",
      "pause",
      "restart",
      "rain-slider",
      "rain-val",
      "well-slider",
      "well-val",
      "soil-pco2-slider",
      "soil-pco2-val",
      "cave-pco2-slider",
      "cave-pco2-val",
      "scene-title",
      "scene-blurb",
      "scene-caption",
      "chart-title",
    ];
    const byId = new Map(ids.map((id) => [id, makeElement()]));
    const doc = {
      querySelectorAll: () => tabs,
      getElementById: (id) => byId.get(id) ?? null,
    };

    const observed = {
      preset: null,
      stepped: 0,
      toggled: 0,
      restarted: 0,
      rain: 0,
      well: 0,
      soil: 0,
      cave: 0,
    };
    bindControls(doc, {
      onPreset: (p) => {
        observed.preset = p;
      },
      onStepYears: () => {
        observed.stepped += 1;
      },
      onTogglePause: () => {
        observed.toggled += 1;
      },
      onRestart: () => {
        observed.restarted += 1;
      },
      onRain: (v) => {
        observed.rain = v;
      },
      onWell: (v) => {
        observed.well = v;
      },
      onSoilPco2: (v) => {
        observed.soil = v;
      },
      onCavePco2: (v) => {
        observed.cave = v;
      },
    });

    tabs[2].trigger("click");
    byId.get("step-years").trigger("click");
    byId.get("pause").trigger("click");
    byId.get("restart").trigger("click");
    byId.get("rain-slider").trigger("input", { target: { value: "1200" } });
    byId.get("well-slider").trigger("input", { target: { value: "14.5" } });
    byId.get("soil-pco2-slider").trigger("input", { target: { value: "0.025" } });
    byId.get("cave-pco2-slider").trigger("input", { target: { value: "0.002" } });

    assert.equal(observed.preset, "karst");
    assert.equal(observed.stepped, 1);
    assert.equal(observed.toggled, 1);
    assert.equal(observed.restarted, 1);
    assert.equal(observed.rain, 1200);
    assert.equal(observed.well, 14.5);
    assert.equal(observed.soil, 0.025);
    assert.equal(observed.cave, 0.002);
    assert.equal(byId.get("rain-val").textContent, "1200 mm/yr");
    assert.equal(byId.get("well-val").textContent, "14.5 L/s");
    assert.equal(byId.get("soil-pco2-val").textContent, "2.50% atm");
    assert.equal(byId.get("cave-pco2-val").textContent, "0.20% atm");

    const state = {
      preset: "chamber",
      rain: 500,
      wellRate: 0,
      soilPco2: 0.012,
      cavePco2: 0.0004,
    };
    syncControls(doc, state, false);
    syncInputs(doc, state);
    assert.equal(tabs[3].getAttribute("aria-selected"), "true");
    assert.equal(tabs[0].getAttribute("aria-selected"), "false");
    assert.equal(byId.get("scene-title").textContent, PRESET_INFO.chamber.title);
    assert.equal(byId.get("pause").textContent, "Pause");
    assert.equal(byId.get("rain-slider").value, "500");
    assert.equal(byId.get("soil-pco2-val").textContent, "1.20% atm");
  });
});
