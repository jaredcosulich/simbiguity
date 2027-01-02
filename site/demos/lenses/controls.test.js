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
    "[data-bench]": ["magnifier", "spectacles", "anamorphic", "raindrop"].map((bench) => el({ bench })),
    "[data-bench-panel]": ["magnifier", "spectacles", "anamorphic", "raindrop"].map((benchPanel) => el({ benchPanel })),
    "[data-spec-mode]": ["reading", "distance"].map((specMode) => el({ specMode })),
    "[data-glasses]": ["off", "on"].map((glasses) => el({ glasses })),
    "[data-edge-rays]": ["off", "on"].map((edgeRays) => el({ edgeRays })),
    "[data-lens-form]": ["flat-first", "curved-first", "best-form"].map((lensForm) => el({ lensForm })),
    "[data-raindrop-k]": ["1", "2"].map((raindropK) => el({ raindropK })),
    "[data-anamorphic-mirror]": ["cylinder", "cone"].map((anamorphicMirror) => el({ anamorphicMirror })),
  };
  const ids = {
    "u-slider": el(),
    "f-slider": el(),
    "preset-close": el(),
    "preset-focus": el(),
    "preset-inside": el(),
    "preset-past": el(),
    "flip-lens": el({ nextForm: "curved-first" }),
    "eye-point-slider": el(),
    "eye-point-label": el(),
    "cylinder-radius-group": el(),
    "cone-angle-group": el(),
    "radius-slider": el(),
    "cone-angle-slider": el(),
    "eye-dist-slider": el(),
    "eye-dist-label": el(),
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
      raindrop: false,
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
    assert.deepEqual(all["[data-bench]"].map((b) => b.attrs["aria-pressed"]), ["false", "true", "false", "false"]);
    assert.deepEqual(all["[data-bench-panel]"].map((p) => p.hidden), [true, false, true, true]);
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

    syncControls(doc, { ...DEFAULTS, edgeRays: true, lensForm: "flat-first" });
    assert.deepEqual(all["[data-edge-rays]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.deepEqual(all["[data-lens-form]"].map((b) => b.attrs["aria-pressed"]), ["true", "false", "false"]);
    assert.equal(ids["flip-lens"].dataset.nextForm, "curved-first");

    syncControls(doc, { ...DEFAULTS, edgeRays: true, lensForm: "curved-first" });
    assert.equal(ids["flip-lens"].dataset.nextForm, "flat-first");

    syncControls(doc, { ...DEFAULTS, bench: "raindrop", raindropReflections: 2 });
    assert.deepEqual(all["[data-bench]"].map((b) => b.attrs["aria-pressed"]), ["false", "false", "false", "true"]);
    assert.deepEqual(all["[data-raindrop-k]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);

    syncControls(doc, { ...DEFAULTS, bench: "anamorphic", anamorphicMirror: "cone", coneHalfAngleDeg: 34 });
    assert.deepEqual(all["[data-anamorphic-mirror]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.equal(ids["cylinder-radius-group"].hidden, true);
    assert.equal(ids["cone-angle-group"].hidden, false);
    assert.equal(ids["cone-angle-slider"].value, "34");
    assert.equal(ids["eye-dist-label"].textContent, "Eye height above table");

    syncControls(doc, { ...DEFAULTS, bench: "anamorphic", anamorphicMirror: "cylinder" });
    assert.deepEqual(all["[data-anamorphic-mirror]"].map((b) => b.attrs["aria-pressed"]), ["true", "false"]);
    assert.equal(ids["cylinder-radius-group"].hidden, false);
    assert.equal(ids["cone-angle-group"].hidden, true);
    assert.equal(ids["eye-dist-label"].textContent, "Eye distance");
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
    fire(all["[data-edge-rays]"][1], "click");
    fire(all["[data-edge-rays]"][0], "click");
    fire(all["[data-lens-form]"][2], "click");
    fire(all["[data-raindrop-k]"][1], "click");
    fire(all["[data-raindrop-k]"][0], "click");
    fire(all["[data-anamorphic-mirror]"][1], "click");
    fire(all["[data-anamorphic-mirror]"][0], "click");
    fire(ids["flip-lens"], "click");
    ids["u-slider"].value = "85";
    fire(ids["u-slider"], "input");
    ids["f-slider"].value = "75";
    fire(ids["f-slider"], "input");
    fire(ids["preset-close"], "click");
    fire(ids["preset-focus"], "click");
    fire(ids["preset-inside"], "click");
    fire(ids["preset-past"], "click");
    ids["eye-point-slider"].value = "1.25";
    fire(ids["eye-point-slider"], "input");
    ids["radius-slider"].value = "54";
    fire(ids["radius-slider"], "input");
    ids["cone-angle-slider"].value = "35";
    fire(ids["cone-angle-slider"], "input");
    ids["eye-dist-slider"].value = "56";
    fire(ids["eye-dist-slider"], "input");

    assert.deepEqual(patches, [
      { bench: "anamorphic" },
      { spectaclesMode: "distance", eyePointM: 0.5 },
      { spectaclesMode: "reading", eyePointM: 1.0 },
      { worn: true },
      { edgeRays: true, focalLengthM: 0.1 },
      { edgeRays: false },
      { edgeRays: true, lensForm: "best-form" },
      { raindropReflections: 2 },
      { raindropReflections: 1 },
      { anamorphicMirror: "cone" },
      { anamorphicMirror: "cylinder" },
      { edgeRays: true, lensForm: "curved-first" },
      { objectDistanceM: 0.085 },
      { focalLengthM: 0.075 },
      { bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.02, edgeRays: false },
      { bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.042, edgeRays: false },
      { bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.04 },
      { bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.085 },
      { eyePointM: 1.25 },
      { radiusM: 0.054 },
      { coneHalfAngleDeg: 35 },
      { eyeDistanceM: 0.56 },
    ]);
  });
});
