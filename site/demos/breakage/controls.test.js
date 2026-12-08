import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, showReadouts, syncControls } from "./controls.js";

function fakeElement(attrs = {}) {
  const listeners = {};
  const map = new Map();
  return {
    dataset: { ...attrs },
    textContent: "",
    value: "",
    attrs: map,
    listeners,
    setAttribute(k, v) { map.set(k, v); },
    addEventListener(type, fn) { listeners[type] = fn; },
    setPointerCapture() {},
  };
}

describe("syncControls", () => {
  // Sets aria-pressed on active preset, floor and pause buttons plus slider value and label.
  it("syncs preset floor pause states and drop height slider", () => {
    const bStone = fakeElement({ preset: "glass-stone" });
    const bBench = fakeElement({ preset: "drop-bench" });
    const fStone = fakeElement({ floor: "stone" });
    const fOak = fakeElement({ floor: "oak" });
    const pause = fakeElement();
    const slider = fakeElement();
    const label = fakeElement();
    const root = {
      querySelectorAll: (sel) => {
        if (sel === "[data-preset]") return [bStone, bBench];
        if (sel === "[data-floor]") return [fStone, fOak];
        return [];
      },
      querySelector: (sel) => {
        if (sel === "#pause") return pause;
        if (sel === "#height") return slider;
        if (sel === "#height-value") return label;
        return null;
      },
    };

    syncControls(root, { preset: "drop-bench", floor: "oak", height: 1.4, paused: true });
    assert.equal(bStone.attrs.get("aria-pressed"), "false");
    assert.equal(bBench.attrs.get("aria-pressed"), "true");
    assert.equal(fStone.attrs.get("aria-pressed"), "false");
    assert.equal(fOak.attrs.get("aria-pressed"), "true");
    assert.equal(pause.attrs.get("aria-pressed"), "true");
    assert.equal(slider.value, "1.40");
    assert.equal(label.textContent, "1.40 m");
  });
});

describe("showReadouts", () => {
  // Writes formatted strings to matching readout elements and falls back to dash for unknown keys.
  it("populates readout elements and uses dash for unknown keys", () => {
    const timeEl = fakeElement({ readout: "time" });
    const floorEl = fakeElement({ readout: "floor" });
    const extraEl = fakeElement({ readout: "unknownKey" });
    const root = {
      querySelectorAll: () => [timeEl, floorEl, extraEl],
    };

    showReadouts(root, {
      time: 0.75,
      dropHeight: 0.75,
      floorId: 1,
      totalPieces: 5,
      fractureCount: 1,
      peakStressMpa: 120.5,
      strengthMpa: 50.0,
      impactEnergyJ: 0.9,
      glassPieces: 5,
      porcelainPieces: 0,
      brassPieces: 0,
    });
    assert.equal(timeEl.textContent, "0.75 s");
    assert.equal(floorEl.textContent, "Oak");
    assert.equal(extraEl.textContent, "–");
  });
});

describe("bindControls", () => {
  // Pointer drag orbits the camera, wheel zooms, and buttons plus slider fire callbacks.
  it("wires pointer orbit wheel zoom buttons and height slider", () => {
    const canvas = fakeElement();
    const bPane = fakeElement({ preset: "window-pane" });
    const fCarpet = fakeElement({ floor: "carpet" });
    const slider = fakeElement();
    const drop = fakeElement();
    const pause = fakeElement();
    const root = {
      querySelectorAll: (sel) => {
        if (sel === "[data-preset]") return [bPane];
        if (sel === "[data-floor]") return [fCarpet];
        return [];
      },
      querySelector: (sel) => {
        if (sel === "#height") return slider;
        if (sel === "#drop") return drop;
        if (sel === "#pause") return pause;
        return null;
      },
    };

    const calls = [];
    const demo = {
      orbit: (dyaw, dpitch) => calls.push(["orbit", dyaw, dpitch]),
      zoom: (f) => calls.push(["zoom", f]),
    };

    bindControls(root, canvas, demo, {
      onPreset: (p) => calls.push(["preset", p]),
      onFloor: (f) => calls.push(["floor", f]),
      onHeight: (h) => calls.push(["height", h]),
      onDrop: () => calls.push(["drop"]),
      onPause: () => calls.push(["pause"]),
    });

    // Pointer move without down does nothing.
    canvas.listeners.pointermove({ clientX: 20, clientY: 30 });
    assert.equal(calls.length, 0);

    // Drag orbits, release stops dragging.
    canvas.listeners.pointerdown({ clientX: 10, clientY: 10, pointerId: 1 });
    canvas.listeners.pointermove({ clientX: 20, clientY: 15 });
    canvas.listeners.pointerup();
    canvas.listeners.pointermove({ clientX: 40, clientY: 40 });
    assert.deepEqual(calls[0], ["orbit", -0.08, 0.04]);
    assert.equal(calls.length, 1);

    // Wheel zoom prevents default and scales distance.
    let prevented = false;
    canvas.listeners.wheel({ deltaY: 100, preventDefault: () => { prevented = true; } });
    assert.equal(prevented, true);
    assert.deepEqual(calls[1], ["zoom", 1.1]);

    // Panel controls fire callbacks.
    bPane.listeners.click();
    fCarpet.listeners.click();
    slider.value = "1.85";
    slider.listeners.input();
    drop.listeners.click();
    pause.listeners.click();
    assert.deepEqual(calls.slice(2), [
      ["preset", "window-pane"],
      ["floor", "carpet"],
      ["height", 1.85],
      ["drop"],
      ["pause"],
    ]);
  });
});
