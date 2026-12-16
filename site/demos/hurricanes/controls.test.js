import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, syncControls, syncInputs } from "./controls.js";
import { PRESET_INFO } from "./state.js";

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
    ["toggle-view", makeFakeElement()],
    ["steer-ashore", makeFakeElement()],
    ["step-hours", makeFakeElement()],
    ["pause", makeFakeElement()],
    ["restart", makeFakeElement()],
    ["sst-slider", makeFakeElement({ value: "29.0" })],
    ["sst-val", makeFakeElement()],
    ["outflow-slider", makeFakeElement({ value: "-55.3" })],
    ["outflow-val", makeFakeElement()],
    ["lat-slider", makeFakeElement({ value: "20.0" })],
    ["lat-val", makeFakeElement()],
    ["speed-slider", makeFakeElement({ value: "4.5" })],
    ["speed-val", makeFakeElement()],
  ]);
  const tabs = [
    makeFakeElement({ dataset: { preset: "orbit" } }),
    makeFakeElement({ dataset: { preset: "eye" } }),
    makeFakeElement({ dataset: { preset: "landfall" } }),
  ];
  return {
    byId,
    tabs,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => (sel === ".tabs button[data-preset]" ? tabs : []),
  };
}

describe("syncControls and syncInputs", () => {
  // Synchronizes preset tabs, button labels, aria-pressed flags, and formatted slider values.
  it("synchronizes tabs view landfall pause and slider readouts", () => {
    const doc = makeFakeDoc();
    syncControls(
      doc,
      {
        preset: "landfall",
        sst: 30.5,
        outflow: -62.0,
        lat: -20.0,
        speed: 8.0,
        view: "eye",
        landfall: true,
      },
      true,
    );

    assert.equal(doc.byId.get("scene-title").textContent, PRESET_INFO.landfall.title);
    assert.equal(doc.byId.get("toggle-view").textContent, "View from orbit");
    assert.equal(doc.byId.get("steer-ashore").textContent, "Return over open sea");
    assert.equal(doc.byId.get("steer-ashore").attrs.get("aria-pressed"), "true");
    assert.equal(doc.byId.get("pause").textContent, "Resume");
    assert.equal(doc.tabs[2].attrs.get("aria-selected"), "true");
    assert.equal(doc.tabs[0].attrs.get("aria-selected"), "false");
    assert.equal(doc.byId.get("sst-val").textContent, "30.5 °C");
    assert.equal(doc.byId.get("lat-val").textContent, "20.0° S");

    syncInputs(doc, { sst: 29.0, outflow: -55.3, lat: 0, speed: 4.0 });
    assert.equal(doc.byId.get("lat-val").textContent, "0.0° (Equator)");
  });
});

describe("bindControls", () => {
  // Wires preset tabs, action buttons, and parameter sliders to controller handlers.
  it("dispatches all button clicks and slider inputs to handlers", () => {
    const doc = makeFakeDoc();
    const state = {
      preset: "orbit",
      sst: 29.0,
      outflow: -55.3,
      lat: 20.0,
      speed: 4.5,
      view: "orbit",
      landfall: false,
      steppedHours: 0,
      paused: false,
      restarted: 0,
    };
    bindControls(doc, {
      onPreset: (p) => {
        state.preset = p;
        syncControls(doc, state, state.paused);
      },
      onStepHours: (h) => {
        doc.byId.get("step-hours").dataset.hours = String(h);
      },
      onToggleView: () => {
        state.view = state.view === "eye" ? "orbit" : "eye";
        syncControls(doc, state, state.paused);
      },
      onSteerAshore: () => {
        state.landfall = !state.landfall;
        syncControls(doc, state, state.paused);
      },
      onTogglePause: () => {
        state.paused = !state.paused;
        syncControls(doc, state, state.paused);
      },
      onRestart: () => {
        doc.byId.get("restart").dataset.restarted = "yes";
      },
      onSst: (v) => {
        state.sst = v;
        syncInputs(doc, state);
      },
      onOutflow: (v) => {
        state.outflow = v;
        syncInputs(doc, state);
      },
      onLatitude: (v) => {
        state.lat = v;
        syncInputs(doc, state);
      },
      onSpeed: (v) => {
        state.speed = v;
        syncInputs(doc, state);
      },
    });

    doc.tabs[1].trigger("click");
    doc.byId.get("step-hours").trigger("click");
    doc.byId.get("toggle-view").trigger("click");
    doc.byId.get("steer-ashore").trigger("click");
    doc.byId.get("pause").trigger("click");
    doc.byId.get("restart").trigger("click");
    doc.byId.get("sst-slider").value = "31.5";
    doc.byId.get("sst-slider").trigger("input");
    doc.byId.get("outflow-slider").value = "-68.0";
    doc.byId.get("outflow-slider").trigger("input");
    doc.byId.get("lat-slider").value = "-15";
    doc.byId.get("lat-slider").trigger("input");
    doc.byId.get("speed-slider").value = "9.5";
    doc.byId.get("speed-slider").trigger("input");

    assert.equal(doc.byId.get("scene-title").textContent, PRESET_INFO.eye.title);
    assert.equal(doc.byId.get("toggle-view").textContent, "View from orbit");
    assert.equal(doc.byId.get("steer-ashore").attrs.get("aria-pressed"), "true");
    assert.equal(doc.byId.get("pause").textContent, "Resume");
    assert.equal(doc.byId.get("sst-val").textContent, "31.5 °C");
    assert.equal(doc.byId.get("outflow-val").textContent, "-68.0 °C");
    assert.equal(doc.byId.get("lat-val").textContent, "15.0° S");
    assert.equal(doc.byId.get("speed-val").textContent, "9.5 m/s");
    assert.equal(doc.byId.get("step-hours").dataset.hours, "6");
    assert.equal(doc.byId.get("restart").dataset.restarted, "yes");
  });
});
