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
  // Sets aria-pressed on active preset, material and pause buttons plus moisture slider value and label.
  it("syncs preset material pause states and moisture slider", () => {
    const bHourglass = fakeElement({ preset: "hourglass" });
    const bDamp = fakeElement({ preset: "damp-sand" });
    const mDry = fakeElement({ material: "dry-sand" });
    const mWet = fakeElement({ material: "wet-sand" });
    const pause = fakeElement();
    const slider = fakeElement();
    const label = fakeElement();
    const root = {
      querySelectorAll: (sel) => {
        if (sel === "[data-preset]") return [bHourglass, bDamp];
        if (sel === "[data-material]") return [mDry, mWet];
        return [];
      },
      querySelector: (sel) => {
        if (sel === "#pause") return pause;
        if (sel === "#moisture") return slider;
        if (sel === "#moisture-value") return label;
        return null;
      },
    };

    syncControls(root, { preset: "damp-sand", material: "wet-sand", moisture: 0.35, paused: true });
    assert.equal(bHourglass.attrs.get("aria-pressed"), "false");
    assert.equal(bDamp.attrs.get("aria-pressed"), "true");
    assert.equal(mDry.attrs.get("aria-pressed"), "false");
    assert.equal(mWet.attrs.get("aria-pressed"), "true");
    assert.equal(pause.attrs.get("aria-pressed"), "true");
    assert.equal(slider.value, "0.35");
    assert.equal(label.textContent, "35%");
  });
});

describe("showReadouts", () => {
  // Writes formatted strings to matching readout elements and falls back to dash for unknown keys.
  it("populates readout elements and uses dash for unknown keys", () => {
    const timeEl = fakeElement({ readout: "time" });
    const matEl = fakeElement({ readout: "material" });
    const extraEl = fakeElement({ readout: "unknownKey" });
    const root = {
      querySelectorAll: () => [timeEl, matEl, extraEl],
    };

    showReadouts(root, {
      time: 1.25,
      preset: 1,
      material: 2,
      grains: 800,
      measuredRepose: 38.4,
      catalogRepose: 40.0,
      moisture: 0,
      flowRate: 0,
      beverlooRate: 0,
      grainsPassed: 0,
      footprintVol: 0,
      volumeError: 0,
    });
    assert.equal(timeEl.textContent, "1.25 s");
    assert.equal(matEl.textContent, "Crushed gravel");
    assert.equal(extraEl.textContent, "–");
  });
});

describe("bindControls", () => {
  // Pointer drag orbits the camera, wheel zooms, and buttons plus slider fire callbacks.
  it("wires pointer orbit wheel zoom buttons and moisture slider", () => {
    const canvas = fakeElement();
    const bPile = fakeElement({ preset: "sand-pile" });
    const mSugar = fakeElement({ material: "sugar" });
    const slider = fakeElement();
    const reset = fakeElement();
    const pause = fakeElement();
    const root = {
      querySelectorAll: (sel) => {
        if (sel === "[data-preset]") return [bPile];
        if (sel === "[data-material]") return [mSugar];
        return [];
      },
      querySelector: (sel) => {
        if (sel === "#moisture") return slider;
        if (sel === "#reset") return reset;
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
      onMaterial: (m) => calls.push(["material", m]),
      onMoisture: (v) => calls.push(["moisture", v]),
      onReset: () => calls.push(["reset"]),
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
    bPile.listeners.click();
    mSugar.listeners.click();
    slider.value = "0.45";
    slider.listeners.input();
    reset.listeners.click();
    pause.listeners.click();
    assert.deepEqual(calls.slice(2), [
      ["preset", "sand-pile"],
      ["material", "sugar"],
      ["moisture", 0.45],
      ["reset"],
      ["pause"],
    ]);
  });
});
