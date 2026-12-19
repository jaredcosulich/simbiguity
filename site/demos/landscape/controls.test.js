import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, pressedStates, syncControls } from "./controls.js";

describe("pressedStates", () => {
  // Marks only the active view and world buttons pressed and shows crosshair in walk mode.
  it("marks active walk and hills buttons pressed", () => {
    assert.deepEqual(pressedStates({ view: "walk", world: "hills", rings: false }), {
      view: { walk: true, fly: false, path: false, cliff: false, "wet-valley": false, "fly-2km": false },
      world: { hills: true, empty: false },
      rings: false,
      crosshairHidden: false,
    });
  });

  // Hides the first-person crosshair in fly mode and reflects active clipmap ring toggle.
  it("hides crosshair in fly mode and reflects rings flag", () => {
    assert.deepEqual(pressedStates({ view: "fly", world: "empty", rings: true }), {
      view: { walk: false, fly: true, path: false, cliff: false, "wet-valley": false, "fly-2km": false },
      world: { hills: false, empty: true },
      rings: true,
      crosshairHidden: true,
    });
  });

  // Shows the crosshair in path view and hides it in cliff, wet-valley and fly-2km views.
  it("keeps crosshair visible on path view and hidden on aerial views", () => {
    assert.equal(pressedStates({ view: "path", world: "hills", rings: false }).crosshairHidden, false);
    assert.equal(pressedStates({ view: "cliff", world: "hills", rings: false }).crosshairHidden, true);
    assert.equal(pressedStates({ view: "wet-valley", world: "hills", rings: false }).crosshairHidden, true);
    assert.equal(pressedStates({ view: "fly-2km", world: "hills", rings: false }).crosshairHidden, true);
  });

  // Presses no choice button when given unknown view or world names.
  it("leaves unknown view and world buttons unpressed", () => {
    const p = pressedStates({ view: "unknown", world: "unknown", rings: false });
    assert.deepEqual(p.view, { walk: false, fly: false, path: false, cliff: false, "wet-valley": false, "fly-2km": false });
    assert.deepEqual(p.world, { hills: false, empty: false });
  });
});

function fakeDoc() {
  const listeners = [];
  const makeEl = (extra = {}) => ({
    dataset: {},
    attrs: {},
    value: "",
    textContent: "",
    hidden: false,
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ el: this, type, fn }); },
    ...extra,
  });

  const byId = {
    hour: makeEl({ value: "12" }),
    "hour-out": makeEl(),
    turbidity: makeEl({ value: "2" }),
    "turbidity-out": makeEl(),
    rain: makeEl({ value: "0.55" }),
    "rain-out": makeEl(),
    "rings-toggle": makeEl(),
    reset: makeEl(),
    crosshair: makeEl(),
  };

  const groups = {
    "[data-preset-hour]": [
      makeEl({ dataset: { presetHour: "6.3" } }),
      makeEl({ dataset: { presetHour: "17.75" } }),
    ],
    "[data-view]": [
      makeEl({ dataset: { view: "walk" } }),
      makeEl({ dataset: { view: "fly" } }),
    ],
    "[data-world]": [
      makeEl({ dataset: { world: "hills" } }),
      makeEl({ dataset: { world: "empty" } }),
    ],
  };

  return {
    doc: {
      getElementById: (id) => byId[id] ?? null,
      querySelectorAll: (sel) => groups[sel] ?? [],
    },
    byId,
    groups,
    listeners,
  };
}

describe("syncControls", () => {
  // Syncs sliders, formatted outputs, aria-pressed attributes and crosshair visibility.
  it("updates sliders, outputs, aria-pressed flags and crosshair", () => {
    const { doc, byId, groups } = fakeDoc();
    syncControls(doc, { hour: 17.75, turbidity: 3.4, rain: 0.95, view: "fly", world: "empty", rings: true });
    assert.equal(byId.hour.value, "17.75");
    assert.equal(byId["hour-out"].textContent, "17:45");
    assert.equal(byId.turbidity.value, "3.4");
    assert.equal(byId["turbidity-out"].textContent, "3.4");
    assert.equal(byId.rain.value, "0.95");
    assert.equal(byId["rain-out"].textContent, "95%");
    assert.equal(byId["rings-toggle"].attrs["aria-pressed"], "true");
    assert.equal(byId.crosshair.hidden, true);
    assert.deepEqual(groups["[data-view]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.deepEqual(groups["[data-world]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
  });

  // Handles missing elements gracefully without throwing.
  it("tolerates missing DOM elements", () => {
    const emptyDoc = { getElementById: () => null, querySelectorAll: () => [] };
    assert.doesNotThrow(() => syncControls(emptyDoc, { hour: 12, turbidity: 2, view: "walk", world: "hills", rings: false }));
  });
});

describe("bindControls", () => {
  // Dispatches clamped patches for sliders and presets, toggles rings, and triggers reset.
  it("dispatches patches, ring toggles and resets from DOM events", () => {
    const { doc, byId, listeners } = fakeDoc();
    const patches = [];
    let ringToggles = 0;
    let resets = 0;
    bindControls(doc, (p) => patches.push(p), () => { ringToggles += 1; }, () => { resets += 1; });

    byId.hour.value = "25";
    byId.turbidity.value = "1.0";
    byId.rain.value = "1.5";
    for (const l of listeners) l.fn();

    assert.deepEqual(patches, [
      { hour: 20.0 },
      { turbidity: 1.7 },
      { rain: 1.0 },
      { hour: 6.3 },
      { hour: 17.75 },
      { view: "walk" },
      { view: "fly" },
      { world: "hills" },
      { world: "empty" },
    ]);
    assert.equal(ringToggles, 1);
    assert.equal(resets, 1);
  });
});
