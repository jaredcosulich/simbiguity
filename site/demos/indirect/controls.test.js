import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { applyChandelierToggle, bindControls, pressedStates, syncControls } from "./controls.js";

const SHOTS = ["foyer", "floor"];
const ALL_ON = { probes: true, ao: true, reflections: true };

describe("pressedStates", () => {
  // Exactly one shot and one switch button read as pressed, and each
  // effect button shows whether its effect is on.
  it("presses the current shot, switch and effects", () => {
    assert.deepEqual(
      pressedStates({ shot: "floor", light: false, effects: { probes: true, ao: false, reflections: true } }, SHOTS),
      {
        light: { on: false, off: true },
        shot: { foyer: false, floor: true },
        effect: { probes: true, ao: false, reflections: true },
      },
    );
  });

  // A state naming no known shot presses no shot button, and an effect
  // missing from the state reads as off rather than as undefined.
  it("presses no shot for an unknown one and treats a missing effect as off", () => {
    const p = pressedStates({ shot: "attic", light: true, effects: { probes: true } }, SHOTS);
    assert.deepEqual(p.shot, { foyer: false, floor: false });
    assert.deepEqual(p.effect, { probes: true, ao: false, reflections: false });
    assert.deepEqual(p.light, { on: true, off: false });
  });
});

/** A fake page with the panel's buttons. */
function fakeDoc() {
  const listeners = [];
  const el = (data) => ({
    dataset: data,
    attrs: {},
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ type, fn, data }); },
  });
  const buttons = {
    "[data-light]": ["on", "off"].map((light) => el({ light })),
    "[data-shot]": SHOTS.map((shot) => el({ shot })),
    "[data-effect]": ["probes", "ao", "reflections"].map((effect) => el({ effect })),
  };
  return { doc: { querySelectorAll: (q) => buttons[q] ?? [] }, buttons, listeners };
}

describe("syncControls", () => {
  // Each button's aria-pressed shows whether it is current, so screen
  // readers and the pressed styling agree.
  it("sets aria-pressed on every indirect demo button", () => {
    const { doc, buttons } = fakeDoc();
    syncControls(doc, pressedStates({ shot: "foyer", light: true, effects: { probes: false, ao: true, reflections: true } }, SHOTS));
    assert.deepEqual(buttons["[data-light]"].map((b) => b.attrs["aria-pressed"]), ["true", "false"]);
    assert.deepEqual(buttons["[data-shot]"].map((b) => b.attrs["aria-pressed"]), ["true", "false"]);
    assert.deepEqual(buttons["[data-effect]"].map((b) => b.attrs["aria-pressed"]), ["false", "true", "true"]);
  });
});

describe("bindControls", () => {
  // The switch and shot buttons ask for their own value; an effect button
  // flips its effect against the current state and keeps the others.
  it("turns each indirect demo click into a state change", () => {
    const { doc, listeners } = fakeDoc();
    const changes = [];
    bindControls(doc, (c) => changes.push(c), () => ({ effects: ALL_ON }));
    assert.ok(listeners.every((l) => l.type === "click"));
    for (const l of listeners) l.fn();
    assert.deepEqual(changes, [
      { light: true }, { light: false },
      { shot: "foyer" }, { shot: "floor" },
      { effects: { probes: false, ao: true, reflections: true } },
      { effects: { probes: true, ao: false, reflections: true } },
      { effects: { probes: true, ao: true, reflections: false } },
    ]);
  });

  // The flip reads the state at click time, so an effect already off is
  // switched back on.
  it("switches an effect that is off back on", () => {
    const { doc, listeners } = fakeDoc();
    const changes = [];
    let state = { effects: { probes: true, ao: false, reflections: true } };
    bindControls(doc, (c) => changes.push(c), () => state);
    listeners.find((l) => l.data.effect === "ao").fn();
    assert.deepEqual(changes, [{ effects: { probes: true, ao: true, reflections: true } }]);
  });
});

describe("applyChandelierToggle", () => {
  // Toggling the chandelier shortens GI history and triggers an in-place refit without resetting history.
  it("shortens GI history and refits trace scene without calling resetHistory", () => {
    const view = { light: true, setLight(on) { this.light = on; } };
    const exec = {
      invalidatedFrames: 0,
      resetCalled: false,
      invalidateGiLighting(frames) { this.invalidatedFrames = frames; },
      resetHistory() { this.resetCalled = true; },
    };
    const trace = { mode: null };
    const syncTrace = (mode) => { trace.mode = mode; };

    const res = applyChandelierToggle(view, exec, false, syncTrace, 4);
    assert.deepEqual(res, { on: false, refitted: true, historyReset: false });
    assert.equal(view.light, false);
    assert.equal(exec.invalidatedFrames, 4);
    assert.equal(exec.resetCalled, false);
    assert.equal(trace.mode, "refit");
  });

  // Tolerates executors without invalidateGiLighting and omitted syncTrace callbacks.
  it("handles WebGL2 executors and missing syncTrace cleanly", () => {
    const view = { light: false, setLight(on) { this.light = on; } };
    const res = applyChandelierToggle(view, null, true);
    assert.deepEqual(res, { on: true, refitted: false, historyReset: false });
    assert.equal(view.light, true);
  });
});
