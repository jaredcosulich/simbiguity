import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, controlDisplays, syncControls } from "./controls.js";
import { PRESETS } from "./state.js";

function fakeElement(initial = {}) {
  const attrs = {};
  const listeners = {};
  return {
    value: "",
    textContent: "",
    dataset: initial.dataset || {},
    attrs,
    setAttribute(k, v) { attrs[k] = v; },
    addEventListener(ev, fn) { (listeners[ev] ||= []).push(fn); },
    emit(ev, payload) { for (const fn of listeners[ev] || []) fn(payload); },
  };
}

describe("controlDisplays", () => {
  // Formats shallow depth and short fetch with one decimal, deep ocean as integers.
  it("formats shallow lake and deep ocean display strings accurately", () => {
    const lake = controlDisplays(PRESETS.lake);
    assert.equal(lake.depthOut, "2.0 m");
    assert.equal(lake.fetchOut, "2.5 km");
    assert.equal(lake.hourOut, "11:30");
    assert.equal(lake.weatherPressed, "false");

    const buoy = controlDisplays({ ...PRESETS.buoy, weatherWind: true });
    assert.equal(buoy.depthOut, "80 m");
    assert.equal(buoy.fetchOut, "250 km");
    assert.equal(buoy.weatherPressed, "true");
  });
});

describe("syncControls", () => {
  // Updates slider values, outputs, weather toggle and active preset button.
  it("syncs all sliders, outputs and aria-pressed buttons to state", () => {
    const els = {
      wind: fakeElement(),
      "wind-out": fakeElement(),
      depth: fakeElement(),
      "depth-out": fakeElement(),
      fetch: fakeElement(),
      "fetch-out": fakeElement(),
      hour: fakeElement(),
      "hour-out": fakeElement(),
      "weather-toggle": fakeElement(),
    };
    const presetBtns = [
      fakeElement({ dataset: { preset: "buoy" } }),
      fakeElement({ dataset: { preset: "gale" } }),
    ];
    const doc = {
      getElementById: (id) => els[id] ?? null,
      querySelectorAll: () => presetBtns,
    };

    syncControls(doc, PRESETS.gale);
    assert.equal(els.wind.value, "15.8");
    assert.equal(els["wind-out"].textContent, "15.8 m/s");
    assert.equal(els["weather-toggle"].attrs["aria-pressed"], "false");
    assert.equal(presetBtns[0].attrs["aria-pressed"], "false");
    assert.equal(presetBtns[1].attrs["aria-pressed"], "true");
  });
});

describe("bindControls", () => {
  // Wires slider inputs, preset clicks, weather toggle and reset callback.
  it("dispatches patches, preset selections, weather toggle and reset", () => {
    const els = {
      wind: fakeElement(),
      depth: fakeElement(),
      fetch: fakeElement(),
      hour: fakeElement(),
      "weather-toggle": fakeElement(),
      reset: fakeElement(),
    };
    const presetBtns = [
      fakeElement({ dataset: { preset: "lake" } }),
      fakeElement({ dataset: { preset: "unknown" } }),
    ];
    const doc = {
      getElementById: (id) => els[id] ?? null,
      querySelectorAll: () => presetBtns,
    };

    const events = [];
    bindControls(doc, {
      onPatch: (p) => events.push(["patch", p]),
      onPreset: (p) => events.push(["preset", p.preset]),
      onToggleWeather: () => events.push(["weather"]),
      onReset: () => events.push(["reset"]),
    });

    els.wind.emit("input", { target: { value: "12.5" } });
    els.depth.emit("input", { target: { value: "15" } });
    els.fetch.emit("input", { target: { value: "40" } });
    els.hour.emit("input", { target: { value: "7.5" } });
    els["weather-toggle"].emit("click");
    presetBtns[0].emit("click");
    presetBtns[1].emit("click");
    els.reset.emit("click");

    assert.deepEqual(events, [
      ["patch", { preset: "", wind: 12.5, weatherWind: false }],
      ["patch", { preset: "", depth: 15 }],
      ["patch", { preset: "", fetch: 40000 }],
      ["patch", { preset: "", hour: 7.5 }],
      ["weather"],
      ["preset", "lake"],
      ["reset"],
    ]);
  });
});
