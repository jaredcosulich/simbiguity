import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DIAL_LABELS, bindControls, dialOptions, fillDials, pressedStates, syncControls } from "./controls.js";

describe("fillDials", () => {
  // Each of the three selects is filled with one option per dial value,
  // labelled for the reader, and returned keyed by dial.
  it("fills the aperture, shutter and ISO selects", () => {
    globalThis.Option ??= class { constructor(text, value) { this.text = text; this.value = value; } };
    const sels = {};
    const doc = {
      getElementById: (id) => (sels[id] = { replaceChildren(...opts) { this.options = opts; } }),
    };
    const dials = fillDials(doc);
    assert.deepEqual(Object.keys(dials), ["aperture", "shutter", "iso"]);
    assert.equal(dials.aperture.options[0].text, "f/1.4");
    assert.equal(dials.shutter.options.at(-1).text, "1/1000 s");
    assert.deepEqual(dials.iso.options.map((o) => o.value), ["100", "200", "400", "800", "1600", "3200"]);
  });
});
import { APERTURES, PRESETS } from "./state.js";

describe("dialOptions", () => {
  // Each value becomes one option: the label the reader sees and the
  // number as the select's value string.
  it("labels each aperture as an f-number", () => {
    const opts = dialOptions(APERTURES, DIAL_LABELS.aperture);
    assert.equal(opts.length, APERTURES.length);
    assert.deepEqual(opts[0], { text: "f/1.4", value: "1.4" });
    assert.deepEqual(opts.at(-1), { text: "f/16", value: "16" });
  });

  // Shutter speeds read as fractions of a second, ISO with its unit.
  it("labels shutter and ISO with their units", () => {
    assert.deepEqual(dialOptions([250], DIAL_LABELS.shutter), [{ text: "1/250 s", value: "250" }]);
    assert.deepEqual(dialOptions([100], DIAL_LABELS.iso), [{ text: "ISO 100", value: "100" }]);
  });

  // No values give no options rather than an error.
  it("returns no options for no values", () => {
    assert.deepEqual(dialOptions([], DIAL_LABELS.iso), []);
  });
});

describe("pressedStates", () => {
  // At the room preset by night, "The room" and "Night" are pressed.
  it("presses the room and night for the default state", () => {
    assert.deepEqual(pressedStates({ ...PRESETS.room, daylight: false }), {
      preset: {
        room: true, window: false, portrait: false, deep: false, freeze: false, smear: false, grain: false,
      },
      day: { 0: true, 1: false },
    });
  });

  // Dials that match neither preset press neither preset button.
  it("presses no preset for custom dials", () => {
    const p = pressedStates({ aperture: 4, shutter: 60, iso: 400, daylight: true });
    assert.deepEqual(p.preset, {
      room: false, window: false, portrait: false, deep: false, freeze: false, smear: false, grain: false,
    });
    assert.deepEqual(p.day, { 0: false, 1: true });
  });
});

/** A fake page with the panel's controls. */
function fakeDoc() {
  const listeners = [];
  const el = (data = {}) => ({
    dataset: data,
    attrs: {},
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ el: this, type, fn }); },
  });
  const buttons = {
    "[data-preset]": [el({ preset: "room" }), el({ preset: "window" })],
    "[data-day]": [el({ day: "0" }), el({ day: "1" })],
  };
  const bloom = el();
  const focus = el();
  const focusOut = el();
  const autofocus = el();
  const grading = el();
  const byId = { bloom, focus, "focus-out": focusOut, autofocus, grading };
  const doc = {
    querySelectorAll: (q) => buttons[q],
    getElementById: (id) => byId[id] ?? null,
  };
  const dials = { aperture: el(), shutter: el(), iso: el() };
  return { doc, dials, buttons, bloom, focus, focusOut, autofocus, grading, listeners };
}

describe("syncControls", () => {
  // Every control is set to show the state: select values, the pressed
  // preset and day buttons, focus slider/output, autofocus, grading, and bloom.
  it("shows the window preset by day without bloom", () => {
    const { doc, dials, buttons, bloom, focus, focusOut, autofocus, grading } = fakeDoc();
    syncControls(doc, dials, {
      ...PRESETS.window, daylight: true, bloom: false, focus: 1.65, autofocus: true, grading: "daylight",
    });
    assert.equal(dials.aperture.value, "8");
    assert.equal(dials.shutter.value, "250");
    assert.deepEqual(buttons["[data-preset]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.deepEqual(buttons["[data-day]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.equal(bloom.checked, false);
    assert.equal(focus.value, "1.65");
    assert.equal(focus.disabled, true);
    assert.equal(focusOut.textContent, "1.65 m");
    assert.equal(autofocus.checked, true);
    assert.equal(grading.value, "daylight");
  });
});

describe("bindControls", () => {
  // Each control asks for its own change: a dial its number, a preset
  // button all its fields, a day button daylight, bloom, focus, autofocus, grading.
  it("turns each control event into a state change", () => {
    const { doc, dials, listeners } = fakeDoc();
    const changes = [];
    bindControls(doc, dials, (c) => changes.push(c));
    dials.iso.value = "1600";
    for (const l of listeners) l.fn({ target: { checked: false, value: "2.25" } });
    assert.deepEqual(changes, [
      { aperture: Number.NaN },
      { shutter: Number.NaN },
      { iso: 1600 },
      { ...PRESETS.room },
      { ...PRESETS.window },
      { daylight: false },
      { daylight: true },
      { bloom: false },
      { focus: 2.25, autofocus: false },
      { autofocus: false },
      { grading: "2.25" },
    ]);
  });
});
