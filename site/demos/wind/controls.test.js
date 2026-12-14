import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindControls,
  clampRoughness,
  clampWindDir,
  clampWindSpeed,
  formatRoughness,
  formatWindDir,
  formatWindSpeed,
  logSliderFromRoughness,
  roughnessFromLogSlider,
  syncControls,
  syncWindSliders,
} from "./controls.js";
import { SCENE_INFO } from "./state.js";

describe("clampWindSpeed", () => {
  // Clamps and snaps wind speeds to 0.5 m/s steps in the 0 to 25 m/s slider range.
  it("clamps and rounds wind speeds to half-metre steps", () => {
    assert.equal(clampWindSpeed(-3), 0);
    assert.equal(clampWindSpeed(40), 25);
    assert.equal(clampWindSpeed(10.3), 10.5);
    assert.equal(clampWindSpeed(10.1), 10);
  });
});

describe("formatWindSpeed", () => {
  // Formats wind speed labels with one decimal place and m/s units.
  it("formats wind speed labels consistently", () => {
    assert.equal(formatWindSpeed(0), "0.0 m/s");
    assert.equal(formatWindSpeed(11.5), "11.5 m/s");
  });
});

describe("clampWindDir", () => {
  // Wraps arbitrary bearings into 0 to 355 degrees snapped to 5 degree increments.
  it("wraps negative and over-360 bearings into five-degree steps", () => {
    assert.equal(clampWindDir(270), 270);
    assert.equal(clampWindDir(-90), 270);
    assert.equal(clampWindDir(360), 0);
    assert.equal(clampWindDir(263), 265);
  });
});

describe("formatWindDir", () => {
  // Appends the matching eight-point compass bearing to formatted degrees.
  it("formats degrees with eight-point compass bearings", () => {
    assert.equal(formatWindDir(0), "0° (N)");
    assert.equal(formatWindDir(90), "90° (E)");
    assert.equal(formatWindDir(270), "270° (W)");
    assert.equal(formatWindDir(225), "225° (SW)");
  });
});

describe("clampRoughness", () => {
  // Clamps aerodynamic roughness length z0 to 0.0002..2.0 m and round-trips log slider.
  it("clamps roughness and round-trips logarithmic slider coordinates", () => {
    assert.equal(clampRoughness(0.00001), 0.0002);
    assert.equal(clampRoughness(5.0), 2.0);
    assert.equal(clampRoughness(0.03), 0.03);

    const logVal = logSliderFromRoughness(0.03);
    assert.ok(Math.abs(roughnessFromLogSlider(logVal) - 0.03) < 1e-6);
    assert.ok(formatRoughness(0.03).includes("Short grass"));
    assert.ok(formatRoughness(1.0).includes("Forest"));
  });
});

describe("syncControls", () => {
  // Updates scene metadata, tab aria-selected states, and pause button label.
  it("syncs scene metadata tabs and pause label", () => {
    const els = {
      "scene-title": {},
      "scene-blurb": {},
      "scene-caption": {},
      pause: {},
    };
    const tabs = [
      { dataset: { scene: "calm" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
      { dataset: { scene: "ridge" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
    ];
    const doc = {
      getElementById: (id) => els[id] ?? null,
      querySelectorAll: () => tabs,
    };
    syncControls(doc, { scene: "ridge" }, true);
    assert.equal(els["scene-title"].textContent, SCENE_INFO.ridge.title);
    assert.equal(els.pause.textContent, "Play");
    assert.equal(tabs[0].attrs["aria-selected"], "false");
    assert.equal(tabs[1].attrs["aria-selected"], "true");

    syncControls(doc, { scene: "calm" }, false);
    assert.equal(els.pause.textContent, "Pause");
  });
});

describe("syncWindSliders", () => {
  // Clamps wind values and updates all three sliders and text readouts.
  it("syncs speed direction and roughness slider values and labels", () => {
    const els = {
      "speed-slider": {},
      "speed-val": {},
      "dir-slider": {},
      "dir-val": {},
      "roughness-slider": {},
      "roughness-val": {},
    };
    const doc = { getElementById: (id) => els[id] ?? null };
    syncWindSliders(doc, 11.2, 270, 0.03);
    assert.equal(els["speed-slider"].value, "11");
    assert.equal(els["speed-val"].textContent, "11.0 m/s");
    assert.equal(els["dir-slider"].value, "270");
    assert.equal(els["dir-val"].textContent, "270° (W)");
    assert.ok(els["roughness-val"].textContent.includes("Short grass"));
  });
});

describe("bindControls", () => {
  // Dispatches button clicks and slider input events to the registered handlers.
  it("wires tabs buttons and wind sliders to callbacks", () => {
    const events = [];
    const makeEl = (value = "") => {
      const listeners = {};
      return {
        value,
        textContent: "",
        addEventListener(type, fn) { listeners[type] = fn; },
        fire(type) { listeners[type]?.(); },
      };
    };
    const tab = {
      dataset: { scene: "forest" },
      fn: null,
      addEventListener(_t, fn) { this.fn = fn; },
    };
    const els = {
      "step-gust": makeEl(),
      pause: makeEl(),
      restart: makeEl(),
      "speed-slider": makeEl("14.5"),
      "speed-val": makeEl(),
      "dir-slider": makeEl("180"),
      "dir-val": makeEl(),
      "roughness-slider": makeEl("0"),
      "roughness-val": makeEl(),
    };
    const doc = {
      getElementById: (id) => els[id] ?? null,
      querySelectorAll: () => [tab],
    };
    bindControls(doc, {
      onScene: (s) => events.push(["scene", s]),
      onStepSeconds: (dt) => events.push(["step", dt]),
      onTogglePause: () => events.push(["pause"]),
      onRestart: () => events.push(["restart"]),
      onSpeed: (v) => events.push(["speed", v]),
      onDir: (v) => events.push(["dir", v]),
      onRoughness: (v) => events.push(["roughness", v]),
    });

    tab.fn();
    els["step-gust"].fire("click");
    els.pause.fire("click");
    els.restart.fire("click");
    els["speed-slider"].fire("input");
    els["dir-slider"].fire("input");
    els["roughness-slider"].fire("input");

    assert.deepEqual(events, [
      ["scene", "forest"],
      ["step", 2.0],
      ["pause"],
      ["restart"],
      ["speed", 14.5],
      ["dir", 180],
      ["roughness", 1],
    ]);
  });
});
