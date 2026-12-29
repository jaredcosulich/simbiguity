import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { bindControls, pressedBenches, syncControls } from "./controls.js";
import { DEFAULTS } from "./state.js";

function fakeDoc() {
  const listeners = [];
  const el = (data = {}) => ({
    dataset: data,
    attrs: {},
    hidden: false,
    value: "0",
    textContent: "",
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ type, fn, el: this }); },
  });
  const all = {
    "[data-bench]": ["magnifier", "spectacles", "anamorphic"].map((bench) => el({ bench })),
    "[data-bench-panel]": ["magnifier", "spectacles", "anamorphic"].map((benchPanel) => el({ benchPanel })),
    "[data-spec-mode]": ["reading", "distance"].map((specMode) => el({ specMode })),
    "[data-glasses]": ["off", "on"].map((glasses) => el({ glasses })),
  };
  const ids = {
    "u-slider": el(),
    "f-slider": el(),
    "preset-inside": el(),
    "preset-past": el(),
    "eye-point-slider": el(),
    "eye-point-label": el(),
    "radius-slider": el(),
    "eye-dist-slider": el(),
  };
  const doc = {
    querySelectorAll: (q) => all[q] ?? [],
    getElementById: (id) => ids[id] ?? null,
  };
  return { doc, all, ids, listeners };
}

describe("pressedBenches", () => {
  // Marks only the active optical bench tab as pressed.
  it("marks active optical bench tab pressed", () => {
    assert.deepEqual(pressedBenches({ bench: "spectacles" }), {
      magnifier: false,
      spectacles: true,
      anamorphic: false,
    });
  });
});

describe("syncControls", () => {
  // Synchronizes bench tabs, visible control panel, slider values, and eye label.
  it("synchronizes tabs panels sliders and eye-point label to state", () => {
    const { doc, all, ids } = fakeDoc();
    const state = {
      ...DEFAULTS,
      bench: "spectacles",
      spectaclesMode: "distance",
      eyePointM: 0.5,
      worn: true,
      objectDistanceM: 0.085,
      focalLengthM: 0.06,
      radiusM: 0.05,
      eyeDistanceM: 0.52,
    };
    syncControls(doc, state);
    assert.deepEqual(all["[data-bench]"].map((b) => b.attrs["aria-pressed"]), ["false", "true", "false"]);
    assert.deepEqual(all["[data-bench-panel]"].map((p) => p.hidden), [true, false, true]);
    assert.deepEqual(all["[data-spec-mode]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.deepEqual(all["[data-glasses]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.equal(ids["u-slider"].value, "85");
    assert.equal(ids["f-slider"].value, "60");
    assert.equal(ids["eye-point-slider"].value, "0.50");
    assert.equal(ids["radius-slider"].value, "50");
    assert.equal(ids["eye-dist-slider"].value, "52");
    assert.equal(ids["eye-point-label"].textContent, "Far point (furthest sharp)");

    syncControls(doc, { ...state, spectaclesMode: "reading" });
    assert.equal(ids["eye-point-label"].textContent, "Near point (closest sharp)");
  });
});

describe("bindControls", () => {
  // Emits expected state patches for every bench button, preset, toggle, and slider.
  it("dispatches patches for every control interaction", () => {
    const { doc, all, ids, listeners } = fakeDoc();
    const patches = [];
    bindControls(doc, (p) => patches.push(p));
    const fire = (el, type) => listeners.find((l) => l.el === el && l.type === type).fn();

    fire(all["[data-bench]"][2], "click");
    fire(all["[data-spec-mode]"][1], "click");
    fire(all["[data-spec-mode]"][0], "click");
    fire(all["[data-glasses]"][1], "click");
    ids["u-slider"].value = "85";
    fire(ids["u-slider"], "input");
    ids["f-slider"].value = "75";
    fire(ids["f-slider"], "input");
    fire(ids["preset-inside"], "click");
    fire(ids["preset-past"], "click");
    ids["eye-point-slider"].value = "1.25";
    fire(ids["eye-point-slider"], "input");
    ids["radius-slider"].value = "54";
    fire(ids["radius-slider"], "input");
    ids["eye-dist-slider"].value = "56";
    fire(ids["eye-dist-slider"], "input");

    assert.deepEqual(patches, [
      { bench: "anamorphic" },
      { spectaclesMode: "distance", eyePointM: 0.5 },
      { spectaclesMode: "reading", eyePointM: 1.0 },
      { worn: true },
      { objectDistanceM: 0.085 },
      { focalLengthM: 0.075 },
      { bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.04 },
      { bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.085 },
      { eyePointM: 1.25 },
      { radiusM: 0.054 },
      { eyeDistanceM: 0.56 },
    ]);
  });
});
