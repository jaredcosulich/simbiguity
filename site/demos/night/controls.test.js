import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, pressedStates, syncControls } from "./controls.js";

const MODES = ["chart", "lamp", "hall"];

describe("pressedStates", () => {
  // Exactly one mode button, one lamp button and one eye/camera button
  // read as pressed, and only the current mode's control group shows.
  it("presses the current night settings only", () => {
    assert.deepEqual(pressedStates({ mode: "lamp", lamp: false, vision: true }, MODES), {
      mode: { chart: false, lamp: true, hall: false },
      lamp: { on: false, off: true },
      vision: { on: true, off: false },
      show: { dimmer: false, lamp: true, walk: false },
    });
  });

  // The dimmer shows for the chart and the walk button for the hall.
  it("shows each mode's own controls", () => {
    assert.deepEqual(pressedStates({ mode: "chart", lamp: true, vision: true }, MODES).show, { dimmer: true, lamp: false, walk: false });
    assert.deepEqual(pressedStates({ mode: "hall", lamp: true, vision: false }, MODES).show, { dimmer: false, lamp: false, walk: true });
  });
});

/** A fake page with the panel's buttons, groups and slider. */
function fakeDoc() {
  const listeners = [];
  const el = (data) => ({
    dataset: data,
    attrs: {},
    hidden: false,
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ type, fn, el: this }); },
  });
  const all = {
    "[data-mode]": MODES.map((mode) => el({ mode })),
    "[data-lamp]": ["on", "off"].map((lamp) => el({ lamp })),
    "[data-vision]": ["on", "off"].map((vision) => el({ vision })),
    "[data-walk]": [el({ walk: "again" })],
    "[data-show]": ["dimmer", "lamp", "walk"].map((show) => el({ show })),
  };
  const slider = el({});
  slider.value = "0";
  const doc = { querySelectorAll: (q) => all[q], getElementById: (id) => (id === "lux" ? slider : null) };
  return { doc, all, slider, listeners };
}

describe("syncControls", () => {
  // aria-pressed, the shown group and the slider all follow the state, so
  // screen readers, styling and the dimmer agree.
  it("syncs buttons, groups and the dimmer", () => {
    const { doc, all, slider } = fakeDoc();
    syncControls(doc, pressedStates({ mode: "hall", lamp: true, vision: false }, MODES), 100);
    assert.deepEqual(all["[data-mode]"].map((b) => b.attrs["aria-pressed"]), ["false", "false", "true"]);
    assert.deepEqual(all["[data-vision]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.deepEqual(all["[data-show]"].map((g) => g.hidden), [true, true, false]);
    assert.equal(slider.value, "2");
  });
});

describe("bindControls", () => {
  // Each control asks for its own change: a mode (which also releases a
  // held time), the lamp, the eye or camera, a fresh walk, and the
  // dimmer's lux.
  it("turns each night control into a state change", () => {
    const { doc, slider, listeners } = fakeDoc();
    const changes = [];
    bindControls(doc, (c) => changes.push(c));
    slider.value = "-1";
    for (const l of listeners) l.fn();
    const restart = changes.find((c) => "restart" in c);
    assert.equal(typeof restart.restart, "number");
    assert.deepEqual(changes.filter((c) => !("restart" in c)), [
      { mode: "chart", t: null }, { mode: "lamp", t: null }, { mode: "hall", t: null },
      { lamp: true }, { lamp: false },
      { vision: true }, { vision: false },
      { lux: 0.1 },
    ]);
    assert.equal(listeners.at(-1).type, "input");
  });
});
