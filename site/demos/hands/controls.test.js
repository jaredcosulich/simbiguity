import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { TILT_STEP, WHEEL_STEP, bindControls, keyAction, showReadouts, syncPause, syncSound, wheelPush } from "./controls.js";

/** A fake element that records attributes and listeners. */
function el(dataset = {}) {
  const e = { dataset, attrs: {}, listeners: {}, textContent: "" };
  e.setAttribute = (k, v) => { e.attrs[k] = v; };
  e.addEventListener = (type, f) => { e.listeners[type] = f; };
  e.fire = (type, event = {}) => e.listeners[type]?.(event);
  return e;
}

/** A fake page: two preset buttons, pause and sound switches, and two readouts. */
function fakePage({ pause = true, sound = true } = {}) {
  const presets = [el({ preset: "book-lifted" }), el({ preset: "drawer-out" })];
  const readouts = [el({ readout: "held" }), el({ readout: "missing" })];
  const pauseButton = pause ? el() : null;
  const soundButton = sound ? el() : null;
  const root = el();
  root.querySelectorAll = (sel) => (sel === "[data-preset]" ? presets : sel === "[data-readout]" ? readouts : []);
  root.querySelector = (sel) => (sel === "#pause" ? pauseButton : sel === "#sound" ? soundButton : null);
  return { root, presets, readouts, pause: pauseButton, sound: soundButton };
}

/** A fake room recording every call. */
function fakeRoom() {
  const calls = [];
  const rec = (name) => (...args) => calls.push([name, ...args]);
  return {
    calls,
    down: rec("down"), move: rec("move"), up: rec("up"),
    push: rec("push"), tilt: rec("tilt"), precision: rec("precision"),
    preset: rec("preset"),
  };
}

describe("keyAction", () => {
  // Q and E tilt the hand 5° either way, in either case, on key down only.
  it("tilts on Q and E", () => {
    assert.deepEqual(keyAction("q", true), { tilt: TILT_STEP });
    assert.deepEqual(keyAction("E", true), { tilt: -TILT_STEP });
    assert.equal(keyAction("q", false), null);
  });

  // Shift is held for precision: on when pressed, off when released.
  it("switches precision with Shift", () => {
    assert.deepEqual(keyAction("Shift", true), { precision: true });
    assert.deepEqual(keyAction("Shift", false), { precision: false });
  });

  // Other keys do nothing.
  it("ignores other keys", () => {
    assert.equal(keyAction("x", true), null);
  });
});

describe("wheelPush", () => {
  // One notch is one step whatever the device's delta; down pushes away.
  it("pushes one step per notch", () => {
    assert.equal(wheelPush(120), WHEEL_STEP);
    assert.equal(wheelPush(-3), -WHEEL_STEP);
    assert.equal(wheelPush(0), 0);
  });
});

describe("bindControls", () => {
  // The pointer, wheel and keys reach the room as plain calls, and the
  // wheel does not scroll the page.
  it("forwards pointer, wheel and keys to the room", () => {
    const { root } = fakePage();
    const canvas = el();
    const room = fakeRoom();
    bindControls(root, canvas, room, () => [1, 2, 3, 4], { onPreset: () => {}, onPause: () => {} });
    canvas.fire("pointerdown", { pointerId: 1 });
    canvas.fire("pointermove", {});
    let prevented = false;
    canvas.fire("wheel", { deltaY: 50, preventDefault: () => { prevented = true; } });
    root.fire("keydown", { key: "q" });
    root.fire("keydown", { key: "Shift" });
    root.fire("keyup", { key: "Shift" });
    root.fire("keydown", { key: "z" });
    canvas.fire("pointerup", {});
    canvas.fire("pointercancel", {});
    assert.ok(prevented);
    assert.deepEqual(room.calls, [
      ["down", 1, 2, 3, 4], ["move", 1, 2, 3, 4], ["push", WHEEL_STEP], ["tilt", TILT_STEP],
      ["precision", true], ["precision", false], ["up"], ["up"],
    ]);
  });

  // Preset buttons report their name; pause and sound switches report themselves.
  it("reports presets, pause and sound", () => {
    const { root, presets, pause, sound } = fakePage();
    const room = fakeRoom();
    bindControls(root, el(), room, () => [], {
      onPreset: (n) => room.preset(n),
      onPause: () => syncPause(root, true),
      onSound: () => syncSound(root, true),
    });
    presets[1].fire("click");
    pause.fire("click");
    sound.fire("click");
    assert.deepEqual(room.calls, [["preset", "drawer-out"]]);
    assert.equal(pause.attrs["aria-pressed"], "true");
    assert.equal(sound.attrs["aria-pressed"], "true");
  });

  // A page without pause or sound switches still binds.
  it("tolerates missing pause and sound switches", () => {
    const { root, presets } = fakePage({ pause: false, sound: false });
    const room = fakeRoom();
    bindControls(root, el(), room, () => [], { onPreset: (n) => room.preset(n), onPause: () => {} });
    presets[0].fire("click");
    assert.deepEqual(room.calls, [["preset", "book-lifted"]]);
  });
});

describe("syncSound", () => {
  // The sound switch shows its state as aria-pressed and tolerates a missing button.
  it("shows whether sound is on", () => {
    const { root, sound } = fakePage();
    syncSound(root, true);
    assert.equal(sound.attrs["aria-pressed"], "true");
    syncSound(root, false);
    assert.equal(sound.attrs["aria-pressed"], "false");
    syncSound(fakePage({ sound: false }).root, true);
  });
});

describe("syncPause and showReadouts", () => {
  // The switch shows its state as aria-pressed.
  it("shows whether time is paused", () => {
    const { root, pause } = fakePage();
    syncPause(root, true);
    assert.equal(pause.attrs["aria-pressed"], "true");
    syncPause(root, 0);
    assert.equal(pause.attrs["aria-pressed"], "false");
    syncPause(fakePage({ pause: false }).root, true);
  });

  // Each readout element gets its text; one the panel does not know shows a dash.
  it("fills the panel", () => {
    const { root, readouts } = fakePage();
    const r = { time: 0, held: -1, strain: 0, sag: 0, book: 0, marble: 0, wardrobeLift: 0, wardrobeMoved: 0, door: 0, drawer: 0, pin: 0, precision: 0 };
    showReadouts(root, r);
    assert.equal(readouts[0].textContent, "nothing");
    assert.equal(readouts[1].textContent, "–");
  });
});
