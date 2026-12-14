import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindSpatialControls,
  spatialControlView,
  syncSpatialControls,
} from "./spatial-controls.js";
import { defaultSceneState } from "./state.js";

function makeFakeSpatialDoc() {
  const elements = new Map();
  const makeEl = (id, extra = {}) => {
    const listeners = new Map();
    const attrs = new Map();
    const el = {
      id,
      textContent: "",
      value: "0",
      dataset: {},
      setAttribute: (k, v) => attrs.set(k, v),
      getAttribute: (k) => attrs.get(k),
      addEventListener: (ev, fn) => listeners.set(ev, fn),
      trigger: (ev, eventObj) => listeners.get(ev)?.(eventObj ?? { target: el }),
      ...extra,
    };
    elements.set(id, el);
    return el;
  };

  for (const id of [
    "slider-diffusion",
    "val-diffusion",
    "slider-advection",
    "val-advection",
    "spatial-stochastic",
    "spatial-play",
    "spatial-step",
    "spatial-reset",
  ]) {
    makeEl(id);
  }

  const presets = ["invasion", "spirals", "refuge", "migration"].map((spatialPreset) =>
    makeEl(`sp-${spatialPreset}`, { dataset: { spatialPreset } }),
  );
  const tools = ["rabbits", "foxes", "refuge", "erase"].map((spatialTool) =>
    makeEl(`st-${spatialTool}`, { dataset: { spatialTool } }),
  );

  return {
    getElementById: (id) => elements.get(id),
    querySelectorAll: (sel) => {
      if (sel.includes("data-spatial-preset")) return presets;
      if (sel.includes("data-spatial-tool")) return tools;
      return [];
    },
    presets,
    tools,
  };
}

describe("spatialControlView", () => {
  // Formats spatial preset buttons, brush tool states, numeric sliders, and chart metadata.
  it("computes pressed states formatted slider text and chart metadata", () => {
    const base = {
      ...defaultSceneState("spatial"),
      spatialPreset: "migration",
      spatialTool: "refuge",
      diffusion: 0.15,
      advection: 2.2,
      stochastic: true,
    };
    const view = spatialControlView(base);
    assert.equal(view.spatialPressed.migration, true);
    assert.equal(view.spatialPressed.invasion, false);
    assert.equal(view.spatialTools.refuge, true);
    assert.equal(view.spatialTools.rabbits, false);
    assert.equal(view.diffusionText, "0.15");
    assert.equal(view.advectionText, "2.20");
    assert.equal(view.stochasticPressed, true);
    assert.ok(view.chartMeta.secondaryPlotTitle.includes("grazing"));

    const nonSpatial = spatialControlView(defaultSceneState("cycles"));
    assert.equal(nonSpatial.chartMeta, null);
  });
});

describe("syncSpatialControls", () => {
  // Writes aria-pressed attributes and formatted slider values into spatial DOM elements.
  it("synchronizes preset buttons tool toggles sliders and stochastic button", () => {
    const doc = makeFakeSpatialDoc();
    const view = spatialControlView({
      ...defaultSceneState("spatial"),
      spatialPreset: "refuge",
      spatialTool: "erase",
      diffusion: 0.32,
      advection: 1.4,
      stochastic: true,
    });
    syncSpatialControls(doc, view);
    assert.equal(doc.presets[2].getAttribute("aria-pressed"), "true");
    assert.equal(doc.presets[0].getAttribute("aria-pressed"), "false");
    assert.equal(doc.tools[3].getAttribute("aria-pressed"), "true");
    assert.equal(doc.getElementById("slider-diffusion").value, "0.32");
    assert.equal(doc.getElementById("val-diffusion").textContent, "0.32");
    assert.equal(doc.getElementById("slider-advection").value, "1.4");
    assert.equal(doc.getElementById("val-advection").textContent, "1.40");
    assert.equal(doc.getElementById("spatial-stochastic").getAttribute("aria-pressed"), "true");
  });
});

describe("bindSpatialControls", () => {
  // Clicking spatial buttons and dragging sliders dispatches every spatial handler with typed arguments.
  it("wires preset tool slider stochastic play step and reset handlers", () => {
    const doc = makeFakeSpatialDoc();
    const state = defaultSceneState("spatial");
    const counts = { play: 0, step: 0, reset: 0 };
    bindSpatialControls(doc, {
      onSpatialPreset: (p) => {
        state.spatialPreset = p;
      },
      onSpatialTool: (t) => {
        state.spatialTool = t;
      },
      onSpatialDiffusion: (v) => {
        state.diffusion = v;
      },
      onSpatialAdvection: (v) => {
        state.advection = v;
      },
      onSpatialStochastic: () => {
        state.stochastic = !state.stochastic;
      },
      onSpatialTogglePlay: () => {
        counts.play += 1;
      },
      onSpatialStep: () => {
        counts.step += 1;
      },
      onSpatialReset: () => {
        counts.reset += 1;
      },
    });

    doc.presets[1].trigger("click");
    doc.tools[2].trigger("click");
    doc.getElementById("slider-diffusion").value = "0.42";
    doc.getElementById("slider-diffusion").trigger("input");
    doc.getElementById("slider-advection").value = "1.8";
    doc.getElementById("slider-advection").trigger("input");
    doc.getElementById("spatial-stochastic").trigger("click");
    doc.getElementById("spatial-play").trigger("click");
    doc.getElementById("spatial-step").trigger("click");
    doc.getElementById("spatial-reset").trigger("click");

    const view = spatialControlView(state);
    assert.equal(view.spatialPressed.spirals, true);
    assert.equal(view.spatialTools.refuge, true);
    assert.equal(view.diffusionText, "0.42");
    assert.equal(view.advectionText, "1.80");
    assert.equal(view.stochasticPressed, true);
    assert.equal(counts.play, 1);
    assert.equal(counts.step, 1);
    assert.equal(counts.reset, 1);
  });
});
