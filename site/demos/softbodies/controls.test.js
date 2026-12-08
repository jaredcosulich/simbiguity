import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, showReadouts, syncButtons } from "./controls.js";

function fakeElement(attrs = {}) {
  const listeners = {};
  const map = new Map();
  return {
    dataset: { ...attrs },
    textContent: "",
    attrs: map,
    listeners,
    setAttribute(k, v) { map.set(k, v); },
    addEventListener(type, fn) { listeners[type] = fn; },
    setPointerCapture() {},
  };
}

describe("syncButtons", () => {
  // Sets aria-pressed true only on the active preset button plus pause and press toggles.
  it("syncs aria-pressed across preset pause and press buttons", () => {
    const bBall = fakeElement({ preset: "ball" });
    const bWire = fakeElement({ preset: "wire" });
    const pause = fakeElement();
    const press = fakeElement();
    const root = {
      querySelectorAll: (sel) => (sel === "[data-preset]" ? [bBall, bWire] : []),
      querySelector: (sel) => (sel === "#pause" ? pause : sel === "#press" ? press : null),
    };

    syncButtons(root, { preset: "wire", paused: true, pressing: false });
    assert.equal(bBall.attrs.get("aria-pressed"), "false");
    assert.equal(bWire.attrs.get("aria-pressed"), "true");
    assert.equal(pause.attrs.get("aria-pressed"), "true");
    assert.equal(press.attrs.get("aria-pressed"), "false");
  });
});

describe("showReadouts", () => {
  // Writes formatted strings to matching readout nodes and uses a dash for unknown keys.
  it("populates readout elements and falls back to dash for unknown keys", () => {
    const timeEl = fakeElement({ readout: "time" });
    const squashEl = fakeElement({ readout: "squash" });
    const extraEl = fakeElement({ readout: "unknownKey" });
    const root = {
      querySelectorAll: () => [timeEl, squashEl, extraEl],
    };

    showReadouts(root, {
      time: 0.5,
      squash: 12.3,
      volumeError: 0.1,
      primaryDeflection: 4.5,
      secondaryDeflection: 0.0,
      plasticStrain: 0.0,
      tets: 120,
    });
    assert.equal(timeEl.textContent, "0.50 s");
    assert.equal(squashEl.textContent, "12.3 %");
    assert.equal(extraEl.textContent, "–");
  });
});

describe("bindControls", () => {
  // Pointer drag orbits the camera, wheel zooms, and panel buttons invoke callbacks.
  it("wires pointer orbit wheel zoom and panel buttons", () => {
    const canvas = fakeElement();
    const bShelf = fakeElement({ preset: "shelf" });
    const pause = fakeElement();
    const press = fakeElement();
    const root = {
      querySelectorAll: (sel) => (sel === "[data-preset]" ? [bShelf] : []),
      querySelector: (sel) => (sel === "#pause" ? pause : sel === "#press" ? press : null),
    };

    const calls = [];
    const demo = {
      orbit: (dyaw, dpitch) => calls.push(["orbit", dyaw, dpitch]),
      zoom: (f) => calls.push(["zoom", f]),
    };

    bindControls(root, canvas, demo, {
      onPreset: (p) => calls.push(["preset", p]),
      onPause: () => calls.push(["pause"]),
      onPress: () => calls.push(["press"]),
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

    // Panel buttons fire callbacks.
    bShelf.listeners.click();
    pause.listeners.click();
    press.listeners.click();
    assert.deepEqual(calls.slice(2), [["preset", "shelf"], ["pause"], ["press"]]);
  });
});
