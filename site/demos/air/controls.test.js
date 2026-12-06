import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, pressedStates, syncControls } from "./controls.js";

const ROOMS = ["sunbeam", "study", "hallway"];

describe("pressedStates", () => {
  // Exactly one room button and one air button read as pressed: the ones
  // the state names.
  it("presses the current room and air setting only", () => {
    assert.deepEqual(pressedStates({ room: "study", air: false }, ROOMS), {
      room: { sunbeam: false, study: true, hallway: false },
      air: { on: false, off: true },
    });
  });

  // A state naming no known room presses no room button, rather than
  // pretending one is current.
  it("presses no room for an unknown one", () => {
    const p = pressedStates({ room: "attic", air: true }, ROOMS);
    assert.deepEqual(Object.values(p.room), [false, false, false]);
    assert.deepEqual(p.air, { on: true, off: false });
  });
});

/** A fake page with the panel's buttons. */
function fakeDoc() {
  const listeners = [];
  const el = (data) => ({
    dataset: data,
    attrs: {},
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ type, fn }); },
  });
  const buttons = {
    "[data-room]": ROOMS.map((room) => el({ room })),
    "[data-air]": ["on", "off"].map((air) => el({ air })),
  };
  return { doc: { querySelectorAll: (q) => buttons[q] }, buttons, listeners };
}

describe("syncControls", () => {
  // Each button's aria-pressed shows whether it is current, so screen
  // readers and the pressed styling agree.
  it("sets aria-pressed on every air demo button", () => {
    const { doc, buttons } = fakeDoc();
    syncControls(doc, pressedStates({ room: "hallway", air: true }, ROOMS));
    assert.deepEqual(buttons["[data-room]"].map((b) => b.attrs["aria-pressed"]), ["false", "false", "true"]);
    assert.deepEqual(buttons["[data-air]"].map((b) => b.attrs["aria-pressed"]), ["true", "false"]);
  });
});

describe("bindControls", () => {
  // Each button asks for its own change on click: a room by name, the air
  // as on or off.
  it("turns each air demo click into a state change", () => {
    const { doc, listeners } = fakeDoc();
    const changes = [];
    bindControls(doc, (c) => changes.push(c));
    assert.ok(listeners.every((l) => l.type === "click"));
    for (const l of listeners) l.fn();
    assert.deepEqual(changes, [
      { room: "sunbeam" }, { room: "study" }, { room: "hallway" },
      { air: true }, { air: false },
    ]);
  });
});
