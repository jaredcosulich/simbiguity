import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, bindHour, pressedStates, syncControls, syncHour } from "./controls.js";

const CHOICES = { place: ["london", "quito"], facing: ["n", "e", "s", "w"] };

describe("pressedStates", () => {
  // Exactly one button per row reads as pressed: the one the state names.
  it("presses the current choice in each row only", () => {
    assert.deepEqual(pressedStates({ place: "quito", facing: "w" }, CHOICES), {
      place: { london: false, quito: true },
      facing: { n: false, e: false, s: false, w: true },
    });
  });

  // A state naming a choice the page does not offer presses nothing in
  // that row, rather than pretending one is current.
  it("presses nothing for an unknown choice", () => {
    const p = pressedStates({ place: "paris", facing: "n" }, CHOICES);
    assert.deepEqual(Object.values(p.place), [false, false]);
  });
});

/** A fake page with the panel's buttons and slider. */
function fakeDoc() {
  const listeners = [];
  const el = (data) => ({
    dataset: data,
    attrs: {},
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ type, fn, data }); },
  });
  const buttons = {
    "[data-place]": CHOICES.place.map((place) => el({ place })),
    "[data-facing]": CHOICES.facing.map((facing) => el({ facing })),
  };
  return { doc: { querySelectorAll: (q) => buttons[q] ?? [] }, buttons, listeners, el };
}

describe("syncControls", () => {
  // Each button's aria-pressed shows whether it is current, so screen
  // readers and the pressed styling agree.
  it("sets aria-pressed on every button", () => {
    const { doc, buttons } = fakeDoc();
    syncControls(doc, pressedStates({ place: "london", facing: "s" }, CHOICES));
    assert.deepEqual(buttons["[data-place]"].map((b) => b.attrs["aria-pressed"]), ["true", "false"]);
    assert.deepEqual(buttons["[data-facing]"].map((b) => b.attrs["aria-pressed"]), ["false", "false", "true", "false"]);
  });
});

describe("bindControls", () => {
  // Clicking a button asks for exactly the state change it names, so
  // clicking "E" turns the window to face east and nothing else.
  it("asks for the clicked choice", () => {
    const { doc, listeners } = fakeDoc();
    const asked = [];
    bindControls(doc, Object.keys(CHOICES), (c) => asked.push(c));
    assert.equal(listeners.length, 6);
    assert.ok(listeners.every((l) => l.type === "click"));
    listeners.find((l) => l.data.facing === "e").fn();
    listeners.find((l) => l.data.place === "quito").fn();
    assert.deepEqual(asked, [{ facing: "e" }, { place: "quito" }]);
  });
});

describe("syncHour", () => {
  // The slider sits at the state's hour and the clock beside it reads it
  // as a time of day: 17.25 hours is 17:15.
  it("shows the hour on the slider and as a clock time", () => {
    const slider = { value: "0" };
    const time = { textContent: "" };
    syncHour(slider, time, 17.25);
    assert.equal(slider.value, "17.25");
    assert.equal(time.textContent, "17:15");
  });
});

describe("bindHour", () => {
  // Dragging the slider asks for its value as a number of hours, not as
  // the string the input element holds.
  it("asks for the slider's hour as a number", () => {
    const { el, listeners } = fakeDoc();
    const slider = el({});
    const asked = [];
    bindHour(slider, (c) => asked.push(c));
    slider.value = "9.5";
    listeners[0].fn();
    assert.equal(listeners[0].type, "input");
    assert.deepEqual(asked, [{ hour: 9.5 }]);
  });
});
