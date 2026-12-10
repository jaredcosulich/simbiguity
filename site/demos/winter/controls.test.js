import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindControls,
  clampPrecip,
  clampTemp,
  formatPrecip,
  formatTemp,
  syncControls,
  syncWeatherSliders,
} from "./controls.js";
import { SCENE_INFO } from "./state.js";

describe("clampTemp", () => {
  // Clamps and rounds temperatures to the -20 to +12 C slider range.
  it("clamps and rounds air temperatures to slider bounds", () => {
    assert.equal(clampTemp(-35), -20);
    assert.equal(clampTemp(22), 12);
    assert.equal(clampTemp(-4.4), -4);
    assert.equal(clampTemp(2.6), 3);
  });
});

describe("formatTemp", () => {
  // Prepends a plus sign for zero and positive temperatures.
  it("formats signed Celsius slider labels", () => {
    assert.equal(formatTemp(-8), "-8 °C");
    assert.equal(formatTemp(0), "+0 °C");
    assert.equal(formatTemp(6), "+6 °C");
  });
});

describe("clampPrecip", () => {
  // Clamps and snaps precipitation rates to 0.5 mm/h increments in 0 to 8.
  it("clamps and snaps precipitation to half-millimetre steps", () => {
    assert.equal(clampPrecip(-2), 0);
    assert.equal(clampPrecip(12), 8);
    assert.equal(clampPrecip(2.3), 2.5);
    assert.equal(clampPrecip(2.1), 2);
  });
});

describe("formatPrecip", () => {
  // Formats precipitation to one decimal place with mm/h units.
  it("formats precipitation labels with one decimal place", () => {
    assert.equal(formatPrecip(0), "0.0 mm/h");
    assert.equal(formatPrecip(3.5), "3.5 mm/h");
  });
});

describe("syncControls", () => {
  // Updates scene metadata, tab aria-selected states, speed, and pause label.
  it("syncs scene metadata tabs speed and pause button text", () => {
    const els = {
      "scene-title": {},
      "scene-blurb": {},
      "scene-caption": {},
      speed: {},
      pause: {},
    };
    const tabs = [
      { dataset: { scene: "overnight" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
      { dataset: { scene: "pond" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
    ];
    const doc = {
      getElementById: (id) => els[id] ?? null,
      querySelectorAll: () => tabs,
    };
    syncControls(doc, { scene: "pond", speed: 14400 }, true);
    assert.equal(els["scene-title"].textContent, SCENE_INFO.pond.title);
    assert.equal(els.speed.value, "14400");
    assert.equal(els.pause.textContent, "Play");
    assert.equal(tabs[0].attrs["aria-selected"], "false");
    assert.equal(tabs[1].attrs["aria-selected"], "true");

    syncControls(doc, { scene: "overnight", speed: 3600 }, false);
    assert.equal(els.pause.textContent, "Pause");
  });
});

describe("syncWeatherSliders", () => {
  // Clamps weather values and writes both slider values and display spans.
  it("syncs clamped temperature and precipitation sliders", () => {
    const els = {
      "temp-slider": {},
      "temp-val": {},
      "precip-slider": {},
      "precip-val": {},
    };
    const doc = { getElementById: (id) => els[id] ?? null };
    syncWeatherSliders(doc, -4.2, 2.6);
    assert.equal(els["temp-slider"].value, "-4");
    assert.equal(els["temp-val"].textContent, "-4 °C");
    assert.equal(els["precip-slider"].value, "2.5");
    assert.equal(els["precip-val"].textContent, "2.5 mm/h");
  });
});

describe("bindControls", () => {
  // Wires tabs, buttons, speed select, and weather sliders to their callbacks.
  it("dispatches user events to all control handlers", () => {
    const events = [];
    const makeEl = (extra = {}) => ({
      ...extra,
      listeners: {},
      addEventListener(type, fn) { this.listeners[type] = fn; },
    });
    const tab = makeEl({ dataset: { scene: "steep" } });
    const els = {
      speed: makeEl({ value: "7200" }),
      "step-day": makeEl(),
      pause: makeEl(),
      restart: makeEl(),
      "temp-slider": makeEl({ value: "4" }),
      "temp-val": {},
      "precip-slider": makeEl({ value: "3.5" }),
      "precip-val": {},
    };
    const doc = {
      getElementById: (id) => els[id] ?? null,
      querySelectorAll: () => [tab],
    };
    bindControls(doc, {
      onScene: (s) => events.push(["scene", s]),
      onSpeed: (v) => events.push(["speed", v]),
      onStepHours: (h) => events.push(["step", h]),
      onTogglePause: () => events.push(["pause"]),
      onRestart: () => events.push(["restart"]),
      onTemp: (t) => events.push(["temp", t]),
      onPrecip: (p) => events.push(["precip", p]),
    });
    tab.listeners.click();
    els.speed.listeners.change();
    els["step-day"].listeners.click();
    els.pause.listeners.click();
    els.restart.listeners.click();
    els["temp-slider"].listeners.input();
    els["precip-slider"].listeners.input();

    assert.deepEqual(events, [
      ["scene", "steep"],
      ["speed", 7200],
      ["step", 24],
      ["pause"],
      ["restart"],
      ["temp", 4],
      ["precip", 3.5],
    ]);
    assert.equal(els["temp-val"].textContent, "+4 °C");
    assert.equal(els["precip-val"].textContent, "3.5 mm/h");
  });
});
